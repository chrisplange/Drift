//! A sheet's own annotations in the file (#432, format 45; linework on the paper from 52):
//! they save and reload exactly,
//! older files open as they were, a file an older build edited is repaired on reading
//! (`docs/file-format.md` rule 3), and a bad record is refused rather than half-read.

use drift_core::TagHost;
use drift_core::{
    Anchor, ArrowStyle, Bounds, Constraint, DVec2, DimNote, Document, EntityId, Leader, LeaderEnd,
    LeaderShape, NoteFrame, NoteStyle, PortId, Sheet, SheetAnnotation, SheetAnnotationId, SheetId,
    SheetLeader, StyleOverride, TextAlign, Tolerance, View, Viewport,
};
use drift_core::{Block, BlockId, FillKind, FillStyle, Hatch, PaperSymbol};
use drift_core::{CloudShow, Issue, IssueId, RevisionCloud};
use drift_core::{LineType, LineWeight, PaperPen, PaperShape, Rgb};
use drift_core::{PaperTable, TableColumn, TableSource};
use drift_io::{FORMAT_VERSION, Metadata, READER_VERSION, load, load_with_notes, save};
use proptest::prelude::*;

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// A rectangle with a circle and an arc, two views of it placed on a sheet (the first
/// twice), and a second sheet.
struct Drawing {
    doc: Document,
    points: Vec<EntityId>,
    lines: Vec<EntityId>,
    circle: EntityId,
    arc: EntityId,
    /// A circle round the first one's centre (a gap is measured across the two).
    ring: EntityId,
    sheet: SheetId,
    /// The ids of the first sheet's three viewports.
    ports: [PortId; 3],
    /// A block, once a test has made one.
    block: BlockId,
}

fn drawing() -> Drawing {
    let mut doc = Document::new();
    let points: Vec<EntityId> = [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)]
        .into_iter()
        .map(|(x, y)| doc.add_point(V(x, y)))
        .collect();
    let lines: Vec<EntityId> = (0..4)
        .map(|i| doc.add_line(points[i], points[(i + 1) % 4]).unwrap())
        .collect();
    let c = doc.add_point(V(2000.0, 1500.0));
    let circle = doc.add_circle(c, 400.0).unwrap();
    let (s, e) = (
        doc.add_point(V(1000.0, 500.0)),
        doc.add_point(V(500.0, 1000.0)),
    );
    let centre = doc.add_point(V(500.0, 500.0));
    let arc = doc.add_arc(centre, s, e).unwrap();
    let ring = doc.add_circle(c, 500.0).unwrap();
    let crop = Bounds {
        min: V(-500.0, -500.0),
        max: V(4500.0, 3500.0),
    };
    let plan = doc.add_view(View::new("Plan", crop, 50.0));
    let detail = doc.add_view(View::new("Detail", crop, 20.0));
    let mut s = Sheet::new("A-101");
    s.viewports.push(Viewport::new(plan, V(120.0, 200.0)));
    s.viewports.push(Viewport::new(detail, V(300.0, 150.0)));
    s.viewports.push(Viewport::new(plan, V(120.0, 80.0)));
    let sheet = doc.add_sheet(s);
    doc.add_sheet(Sheet::new("A-102"));
    let ports = [0, 1, 2].map(|i| doc.tie_viewport(sheet, i).unwrap());
    Drawing {
        doc,
        points,
        lines,
        circle,
        arc,
        ring,
        sheet,
        ports,
        block: BlockId::default(),
    }
}

impl Drawing {
    fn add(&mut self, a: SheetAnnotation) -> SheetAnnotationId {
        self.doc.add_sheet_annotation(self.sheet, a).unwrap()
    }

    /// Every kind of dimension a sheet can hold.
    fn measures(&self) -> Vec<Constraint> {
        let (a, b) = (self.points[0], self.points[2]);
        vec![
            Constraint::Distance { a, b, value: 0.0 },
            Constraint::HorizontalDistance { a, b, value: 0.0 },
            Constraint::VerticalDistance { a, b, value: 0.0 },
            Constraint::PointLineDistance {
                point: self.points[3],
                line: self.lines[0],
                value: 0.0,
            },
            Constraint::Radius {
                curve: self.arc,
                value: 0.0,
            },
            Constraint::Diameter {
                curve: self.circle,
                value: 0.0,
            },
            Constraint::RadialGap {
                a: self.ring,
                b: self.circle,
                value: 0.0,
            },
            Constraint::Angle {
                a: self.lines[0],
                b: self.lines[1],
                degrees: 0.0,
            },
        ]
    }
}

/// Saved and read back: the same drawing, and it saves the same again.
fn round_trip(doc: &Document) -> String {
    let text = save(doc, &Metadata::default());
    let (back, meta, notes) = load_with_notes(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert!(notes.is_empty(), "{notes:?}");
    for ((id, a), (_, b)) in back.sheets().zip(doc.sheets()) {
        for (aid, x) in &a.annotations {
            assert_eq!(Some(x), b.annotations.get(aid), "{id} {aid}");
        }
        assert_eq!(a, b, "{id}");
    }
    for ((id, a), (_, b)) in back.iter().zip(doc.iter()) {
        assert_eq!(a, b, "{id}");
    }
    assert_eq!(&back, doc, "{text}");
    assert_eq!(save(&back, &meta), text);
    text
}

#[test]
fn every_kind_of_sheet_annotation_round_trips() {
    let mut d = drawing();
    // Each kind of dimension, through each viewport in turn, placed and not, with every
    // tolerance and a style of its own.
    let tolerances = [
        Tolerance::None,
        Tolerance::Symmetric(0.5),
        Tolerance::Deviation {
            upper: 0.2,
            lower: 0.1,
        },
        Tolerance::Limits {
            upper: 0.3,
            lower: 0.0,
        },
        Tolerance::Fit("H7".into()),
    ];
    for (i, measure) in d.measures().into_iter().enumerate() {
        let note = DimNote {
            prefix: if i % 2 == 0 {
                "4×".into()
            } else {
                String::new()
            },
            suffix: if i % 3 == 0 {
                "TYP".into()
            } else {
                String::new()
            },
            tolerance: tolerances[i % tolerances.len()].clone(),
            above: if i == 2 {
                "CLEAR".into()
            } else {
                String::new()
            },
            below: if i == 1 {
                "TO FACE".into()
            } else {
                String::new()
            },
            text: if i == 2 { "EQ".into() } else { String::new() },
        };
        let look = StyleOverride {
            text_height: (i % 2 == 0).then_some(2.5),
            arrow: (i % 3 == 0).then_some(ArrowStyle::Tick),
            text_at: (i == 4).then_some(drift_core::DimTextAt::Horizontal),
            line_weight: (i == 2).then_some(drift_core::LineWeight(35)),
            color: (i == 5).then_some(Some(drift_core::Rgb([200, 0, 0]))),
            ..StyleOverride::default()
        };
        d.add(SheetAnnotation::Dimension {
            port: d.ports[i % 3],
            measure,
            label: (i != 3).then(|| V(1.5 * i as f64, -8.25)),
            // (One off its line without a leader, one with: #780.)
            spot: match i {
                1 => Some(drift_core::LabelSpot {
                    at: V(4.0, 7.5),
                    leader: false,
                }),
                2 => Some(drift_core::LabelSpot {
                    at: V(-2.0, -9.0),
                    leader: true,
                }),
                _ => None,
            },
            note,
            look,
        });
    }
    // Notes: on the paper alone; with every kind of leader, shape and end; styled.
    d.add(SheetAnnotation::note(
        "GENERAL NOTES\n1. All dimensions in mm",
        V(350.0, 40.0),
    ));
    let mut bent = SheetLeader::through(
        d.ports[1],
        Anchor::Curve {
            curve: d.lines[2],
            t: 0.375,
        },
    );
    bent.leader.shape = LeaderShape::Bent(V(4.0, 6.0));
    bent.leader.end = LeaderEnd::Dot;
    let mut curved = SheetLeader::through(d.ports[0], Anchor::Point(d.points[1]));
    curved.leader.shape = LeaderShape::Curved(-0.25);
    curved.leader.end = LeaderEnd::OpenArrow;
    curved.leader.shoulder = false;
    let model_point = SheetLeader::through(d.ports[2], Anchor::Free(V(1234.5, 678.25)));
    let mut paper = SheetLeader::on_paper(V(20.0, 30.0));
    paper.leader.end = LeaderEnd::None;
    paper.leader.shoulder_len = 5.0;
    d.add(SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: "SEE DETAIL 3 \"A\"".into(),
        at: V(200.0, 250.0),
        leaders: vec![bent, curved, model_point, paper],
        style: NoteStyle {
            align: TextAlign::Right,
            wrap: Some(40.0),
            frame: NoteFrame::Rounded,
            mask: true,
            bold: true,
            italic: true,
            height: Some(5.0),
            font: Some(drift_core::TextFont::System("Arial".into())),
            underline: true,
            spacing: Some(1.5),
            list: drift_core::NoteList::Bullets,
            angle: 30.0,
            runs: vec![drift_core::NoteRun {
                at: 0,
                len: 1,
                bold: Some(false),
                ..Default::default()
            }],
        },
        look: StyleOverride {
            arrow_size: Some(3.0),
            ..StyleOverride::default()
        },
    });
    // Linework on the paper (52): a line with a head at each end, a closed polyline, a
    // rectangle, a circle and an arc, in every line type and a colour of its own.
    let shapes = [
        PaperShape::line(V(20.0, 20.0), V(80.5, 35.25)),
        PaperShape::Polyline {
            points: vec![V(100.0, 20.0), V(140.0, 20.0), V(120.0, 55.0)],
            closed: true,
        },
        PaperShape::rectangle(V(150.0, 20.0), V(190.0, 45.0)),
        PaperShape::Circle {
            center: V(220.0, 40.0),
            radius: 12.5,
        },
        PaperShape::Arc {
            center: V(260.0, 40.0),
            radius: 15.0,
            from: -0.5,
            to: 2.25,
        },
    ];
    for (i, shape) in shapes.into_iter().enumerate() {
        d.add(SheetAnnotation::Line {
            shape,
            pen: PaperPen {
                weight: LineWeight::ISO[2 * i],
                line_type: LineType::ALL[i],
                color: (i == 3).then_some(Rgb([200, 0, 0])),
            },
            ends: [LeaderEnd::ALL[i % 4], LeaderEnd::ALL[(i + 1) % 4]],
        });
    }
    let text = round_trip(&d.doc);
    // A line says only what isn't the usual: no colour or line type it doesn't have, and no
    // heads on a shape with no ends.
    assert!(
        text.contains(
            r#"{"type":"line","id":"a20","points":[[150.0,20.0],[190.0,20.0],[190.0,45.0],[150.0,45.0]],"closed":true,"weight":0.35,"linetype":"hidden"}"#
        ),
        "{text}"
    );
    assert!(text.contains(&format!("\"version\": {FORMAT_VERSION},")));
    assert!(text.contains(&format!("\"reader\": {READER_VERSION},")));
    // A dimension is written without a value: there is none to keep.
    let line = text
        .lines()
        .find(|l| l.contains("\"annotations\""))
        .unwrap();
    for measure in line.split("\"measure\":{").skip(1) {
        let measure = &measure[..measure.find('}').unwrap()];
        assert!(
            !measure.contains("\"value\"") && !measure.contains("\"degrees\""),
            "{measure}"
        );
    }
    // None of it is in the model's tables.
    let (back, _) = load(&text).unwrap();
    assert_eq!(back.annotations().count(), 0);
    assert_eq!(back.constraints().count(), 0);
    assert_eq!(back.sheet(d.sheet).unwrap().annotations.len(), 15);
    // New ids after loading never collide with the file's.
    let mut back = back;
    let fresh = back
        .add_sheet_annotation(d.sheet, SheetAnnotation::note("x", V(1.0, 1.0)))
        .unwrap();
    let taken: Vec<u32> = d
        .doc
        .sheet(d.sheet)
        .unwrap()
        .annotations
        .keys()
        .map(|a| a.0)
        .chain(d.ports.iter().map(|p| p.0))
        .collect();
    assert!(!taken.contains(&fresh.0), "{fresh} {taken:?}");
    assert!(back.tie_viewport(d.sheet, 0).is_some());
}

/// A hatch of `pattern` on the paper.
fn hatch(pattern: &str) -> FillStyle {
    FillStyle {
        kind: FillKind::Hatch(Hatch::new(pattern)),
        ..FillStyle::default()
    }
}

fn paper() -> FillStyle {
    FillStyle {
        kind: FillKind::Paper,
        ..FillStyle::default()
    }
}

/// A triangle on the paper.
fn triangle() -> PaperShape {
    PaperShape::Polyline {
        points: vec![V(40.0, 40.0), V(90.0, 40.0), V(90.0, 70.0)],
        closed: true,
    }
}

#[test]
fn every_kind_of_region_and_the_drawing_order_round_trip() {
    let mut d = drawing();
    let circle = PaperShape::Circle {
        center: V(150.0, 60.0),
        radius: 12.5,
    };
    let mut set = hatch("ANSI31");
    set.color = Some(Rgb([10, 20, 30]));
    set.weight = Some(LineWeight(35));
    if let FillKind::Hatch(h) = &mut set.kind {
        h.scale = 1.5;
        h.angle = 30.0;
        h.origin = V(5.0, -7.5);
        h.background = Some(Rgb([255, 244, 214]));
        // (Kept without it: paper is full size.)
        h.model = true;
    }
    let pen = PaperPen {
        weight: LineWeight(50),
        line_type: LineType::Dashed,
        color: Some(Rgb([200, 0, 0])),
    };
    let tint = FillStyle {
        color: Some(Rgb([0, 120, 200])),
        opacity: 0.25,
        ..FillStyle::solid()
    };
    let mut ids = Vec::new();
    for shape in [triangle(), circle] {
        for fill in [paper(), FillStyle::solid(), tint.clone(), set.clone()] {
            for outline in [None, Some(PaperPen::default()), Some(pen)] {
                ids.push(d.add(SheetAnnotation::Region {
                    shape: shape.clone(),
                    fill: fill.clone(),
                    outline,
                }));
            }
        }
    }
    let note = d.add(SheetAnnotation::note("NOTE", V(20.0, 20.0)));
    let text = round_trip(&d.doc);
    // The plainest says only its shape and what it is.
    let plain = format!(
        r#"{{"type":"region","id":"{}","points":[[40.0,40.0],[90.0,40.0],[90.0,70.0]],"fill":{{"type":"paper"}}}}"#,
        ids[0]
    );
    assert!(text.contains(&plain), "{text}");
    assert!(!text.contains("\"model\""), "{text}");
    assert!(!text.contains("\"order\""), "the usual order isn't written");
    // An order of their own is, the undermost first.
    let mut s = d.doc.sheet(d.sheet).unwrap().clone();
    let mut order = s.drawing_order();
    assert_eq!(order.last(), Some(&note));
    order.rotate_right(1);
    s.set_drawing_order(order.clone());
    d.doc.set_sheet(d.sheet, s);
    let text = round_trip(&d.doc);
    assert!(
        text.contains(&format!(r#""order":["{note}","{}","#, ids[0])),
        "{text}"
    );
    assert_eq!(
        load(&text)
            .unwrap()
            .0
            .sheet(d.sheet)
            .unwrap()
            .drawing_order(),
        order
    );
}

/// A drawing with one symbol of each kind on its sheet, as saved: the arrow turned, and the
/// block (`b…`) drawn at a twentieth.
fn symbols() -> (Drawing, String, BlockId) {
    let mut d = drawing();
    let block = d.doc.add_block(Block {
        name: "Seat".into(),
        ..Block::default()
    });
    let port = d.ports[1];
    for (k, what) in [
        PaperSymbol::NorthArrow { size: 15.0 },
        PaperSymbol::ScaleBar { port, length: 60.0 },
        PaperSymbol::BreakLine { length: 40.0 },
        PaperSymbol::Block { block, scale: 0.05 },
    ]
    .into_iter()
    .enumerate()
    {
        d.add(SheetAnnotation::Symbol {
            what,
            at: V(20.0 * k as f64, 33.0),
            angle: if k == 0 { 30.0 } else { 0.0 },
        });
    }
    let text = save(&d.doc, &Metadata::default());
    (d, text, block)
}

#[test]
fn every_kind_of_symbol_round_trips() {
    let (d, _, block) = symbols();
    let text = round_trip(&d.doc);
    let port = d.ports[1];
    for want in [
        r#""kind":"north_arrow","at":[0.0,33.0],"angle":30.0,"size":15.0}"#.to_owned(),
        format!(r#""kind":"scale_bar","at":[20.0,33.0],"port":"{port}","length":60.0}}"#),
        r#""kind":"break_line","at":[40.0,33.0],"length":40.0}"#.to_owned(),
        format!(r#""kind":"block","at":[60.0,33.0],"block":"{block}","scale":0.05}}"#),
    ] {
        assert!(text.contains(&want), "{want} in {text}");
    }
}

#[test]
fn a_symbol_of_a_deleted_block_is_dropped() {
    let (d, text, block) = symbols();
    let gone = text.replacen(
        &format!("\"block\":\"{block}\",\"scale\""),
        "\"block\":\"b9999\",\"scale\"",
        1,
    );
    assert_ne!(gone, text);
    let (doc, _, notes) = load_with_notes(&gone).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("block"), "{notes:?}");
    assert_eq!(doc.sheet(d.sheet).unwrap().annotations.len(), 3);
    round_trip(&doc);
}

#[test]
fn a_bad_symbol_is_refused() {
    let (d, text, block) = symbols();
    let port = d.ports[1];
    for (from, to) in [
        // A kind this build doesn't know, one without what it has, one with another's.
        ("\"north_arrow\"".to_owned(), "\"south_arrow\""),
        (",\"size\":15.0".to_owned(), ""),
        (
            format!(",\"port\":\"{port}\",\"length\":60.0"),
            ",\"length\":60.0",
        ),
        (",\"length\":60.0".to_owned(), ""),
        (",\"length\":40.0".to_owned(), ""),
        (format!(",\"block\":\"{block}\",\"scale\""), ",\"scale\""),
        (",\"scale\":0.05".to_owned(), ""),
        ("\"size\":15.0".to_owned(), "\"size\":15.0,\"length\":3.0"),
        // Numbers that can't be drawn.
        ("\"size\":15.0".to_owned(), "\"size\":0.0"),
        ("\"length\":40.0".to_owned(), "\"length\":1e9"),
        ("\"scale\":0.05".to_owned(), "\"scale\":-1.0"),
        ("\"at\":[40.0,33.0]".to_owned(), "\"at\":[40.0,2.5e5]"),
    ] {
        assert_eq!(text.matches(&from).count(), 1, "{from} in {text}");
        assert!(load(&text.replacen(&from, to, 1)).is_err(), "{from} → {to}");
    }
}

/// A drawing with a cloud through a view, with a tag and a revision, and one on the paper with
/// neither, as saved.
fn clouds() -> (Drawing, IssueId, String) {
    let mut d = drawing();
    let issue = d.doc.add_issue(Issue {
        rev: "A".into(),
        ..Issue::default()
    });
    let ring = vec![V(100.0, 200.0), V(900.0, 200.0), V(500.0, 700.0)];
    d.add(SheetAnnotation::Cloud(RevisionCloud {
        ring: ring.clone(),
        port: Some(d.ports[1]),
        issue: Some(issue),
        tag: Some(V(40.0, 25.0)),
        arc: 6.5,
    }));
    d.add(SheetAnnotation::Cloud(RevisionCloud {
        ring: ring.iter().map(|p| *p * 0.25).collect(),
        port: None,
        issue: None,
        tag: None,
        arc: 8.0,
    }));
    let text = save(&d.doc, &Metadata::default());
    (d, issue, text)
}

#[test]
fn every_kind_of_cloud_round_trips() {
    let (mut d, issue, _) = clouds();
    let text = round_trip(&d.doc);
    let port = d.ports[1];
    for want in [
        format!(
            r#""port":"{port}","points":[[100.0,200.0],[900.0,200.0],[500.0,700.0]],"issue":"{issue}","tag":[40.0,25.0],"arc":6.5}}"#
        ),
        r#""points":[[25.0,50.0],[225.0,50.0],[125.0,175.0]],"arc":8.0}"#.to_owned(),
    ] {
        assert!(text.contains(&want), "{want} in {text}");
    }
    assert!(!text.contains("\"clouds\""), "shown isn't written");
    for show in [CloudShow::TagOnly, CloudShow::Hidden] {
        let was = d.doc.issue(issue).unwrap().clone();
        let to = Issue {
            clouds: show,
            ..was
        };
        d.doc.set_issue(issue, to);
        let text = round_trip(&d.doc);
        assert!(text.contains(&format!("\"clouds\":\"{}\"", show.key())));
    }
    let text = text.replacen(r#""rev":"A""#, r#""rev":"A","clouds":"some""#, 1);
    assert!(load(&text).is_err());
}

#[test]
fn a_bad_cloud_is_refused() {
    let (_, _, text) = clouds();
    let paper = r#""points":[[25.0,50.0],[225.0,50.0],[125.0,175.0]]"#;
    let many = format!(
        "\"points\":[{}]",
        vec!["[1.0,2.0],[3.0,4.0]"; 501].join(",")
    );
    for (from, to) in [
        (paper, r#""points":[[25.0,50.0],[225.0,50.0]]"#),
        (paper, r#""points":[[5.0,5.0],[5.0,5.0],[5.0,5.0]]"#),
        (
            paper,
            r#""points":[[25.0,50.0],[1e300,50.0],[125.0,175.0]]"#,
        ),
        (paper, many.as_str()),
        (r#""arc":8.0"#, r#""arc":0.0"#),
        (r#""arc":8.0"#, r#""arc":100.5"#),
        (r#","arc":8.0"#, ""),
        (r#""tag":[40.0,25.0]"#, r#""tag":[40.0,2.5e5]"#),
        (r#""issue":"j"#, r#""issue":"e"#),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from} in {text}");
        assert!(load(&text.replacen(from, to, 1)).is_err(), "{from} → {to}");
    }
}

#[test]
fn a_clouds_missing_view_or_revision_is_repaired_and_said() {
    let (d, issue, text) = clouds();
    let port = d.ports[1];
    let gone = text.replacen(&format!(r#""issue":"{issue}""#), r#""issue":"j9999""#, 1);
    let (doc, _, notes) = load_with_notes(&gone).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("revision"), "{notes:?}");
    let all: Vec<_> = doc.sheet(d.sheet).unwrap().annotations.values().collect();
    assert!(matches!(all[0], SheetAnnotation::Cloud(c) if c.issue.is_none() && c.tag.is_some()));
    let gone = text.replacen(
        &format!(r#""port":"{port}","points""#),
        r#""port":"r9999","points""#,
        1,
    );
    let (doc, _, notes) = load_with_notes(&gone).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(doc.sheet(d.sheet).unwrap().annotations.len(), 1);
}

/// A drawing with a sheet index and a typed table on its sheet, as saved.
fn tables() -> (Drawing, String) {
    let mut d = drawing();
    let mut index = PaperTable::new(TableSource::Sheets, V(20.0, 280.0));
    index.set_heading(1, "Drawing");
    index.text_height = Some(2.5);
    index.insert_row(0);
    index.set_cell(0, 0, "S-101");
    index.set_cell(0, 1, "Foundations");
    d.add(SheetAnnotation::Table(index));
    let mut typed = PaperTable::new(TableSource::Typed, V(200.0, 280.0));
    typed.header = false;
    typed.set_cell(3, 2, "{number}");
    d.add(SheetAnnotation::Table(typed));
    let text = save(&d.doc, &Metadata::default());
    (d, text)
}

#[test]
fn every_kind_of_table_round_trips() {
    let (d, _) = tables();
    let text = round_trip(&d.doc);
    for want in [
        r#""at":[20.0,280.0],"source":"sheets","columns":[{"key":"number","width":20.0},{"key":"name","title":"Drawing","#,
        r#""rows":[["S-101","Foundations","",""]],"title":"Sheet index","height":2.5}"#,
        r#""source":"typed","columns":[{"width":40.0},{"width":40.0},{"width":40.0}],"rows":"#,
        r#"["","","{number}"]],"header":false}"#,
    ] {
        assert!(text.contains(want), "{want} in {text}");
    }
    assert_eq!(text.matches("\"header\"").count(), 1, "only when it is off");
}

fn keynote(key: &str, text: &str, group: &str) -> drift_core::Keynote {
    drift_core::Keynote {
        key: key.into(),
        text: text.into(),
        group: group.into(),
    }
}

/// A drawing with two keynotes, a note that writes the first, and a list of all of them.
fn keynoted() -> (Drawing, String) {
    let mut d = drawing();
    let id = d
        .doc
        .add_keynote(&keynote("A3", "5/8\" board", "Walls"))
        .unwrap();
    d.doc.add_keynote(&keynote("A4", "", "")).unwrap();
    let mut note = SheetAnnotation::note("{keynote}", V(50.0, 50.0));
    if let SheetAnnotation::Note { keynote, .. } = &mut note {
        *keynote = Some(id);
    }
    d.add(note);
    let mut list = PaperTable::new(TableSource::Keynotes, V(20.0, 280.0));
    list.shows = drift_core::Shows::All;
    d.add(SheetAnnotation::Table(list));
    let text = save(&d.doc, &Metadata::default());
    (d, text)
}

#[test]
fn keynotes_round_trip() {
    let (d, _) = keynoted();
    let text = round_trip(&d.doc);
    let id = d.doc.keynote_by_key("A3").unwrap();
    for want in [
        format!(r#"{{"id":"{id}","key":"A3","text":"5/8\" board","group":"Walls"}}"#),
        format!(r#""keynote":"{id}""#),
        r#""key":"A4"}"#.to_owned(),
        r#""shows":"all""#.to_owned(),
    ] {
        assert!(text.contains(&want), "{want} in {text}");
    }
    // A drawing without any writes none of it.
    let plain = save(&drawing().doc, &Metadata::default());
    assert!(!plain.contains("keynote") && !plain.contains("\"shows\""));
}

#[test]
fn a_note_whose_keynote_is_gone_reads_none() {
    let (d, text) = keynoted();
    let id = d.doc.keynote_by_key("A3").unwrap();
    let lost = text.replace(&format!(r#""keynote":"{id}""#), r#""keynote":"h9999""#);
    let (doc, meta, notes) = load_with_notes(&lost).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    let sheet = doc.sheet(d.sheet).unwrap();
    assert!(
        sheet
            .annotations
            .values()
            .all(|a| a.writes_keynote().is_none())
    );
    // It isn't a newer Drift's data, to be put back and let go of on every opening.
    let again = save(&doc, &meta);
    assert!(!again.contains("h9999"), "{again}");
    // A list's choice left on another table is let go of too.
    let other = text.replace(r#""source":"keynotes""#, r#""source":"sheets""#);
    let (doc, meta, _) = load_with_notes(&other).unwrap();
    assert!(!save(&doc, &meta).contains("\"shows\""));
    // One this build doesn't know lists its own sheet's, and is kept.
    let newer = text.replace(r#""shows":"all""#, r#""shows":"level""#);
    let (doc, meta, notes) = load_with_notes(&newer).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(save(&doc, &meta), newer);
}

#[test]
fn keynotes_that_cant_be_kept_as_they_are_dont_refuse_the_file() {
    let (_, text) = keynoted();
    let (doc, meta, notes) =
        load_with_notes(&text.replace(r#""key":"A4""#, r#""key":"a3""#)).unwrap();
    assert_eq!(notes, ["Two keynotes were called a3: one is a3 (2) now"]);
    let again = save(&doc, &meta);
    assert!(again.contains(r#""key":"a3 (2)""#), "{again}");
    assert!(load_with_notes(&again).unwrap().2.is_empty());
    let long = "K".repeat(60);
    let cut = text.replace(r#""key":"A4""#, &format!(r#""key":"{long}""#));
    let (doc, meta, notes) = load_with_notes(&cut).unwrap();
    assert_eq!(notes, ["1 keynote was too long and was cut"]);
    assert!(doc.keynote_by_key(&"k".repeat(40)).is_some());
    assert!(!save(&doc, &meta).contains(&long));
    let none = text.replace(r#""key":"A4""#, r#""key":" ""#);
    let (doc, meta, notes) = load_with_notes(&none).unwrap();
    assert_eq!(notes, ["1 keynote without a key left out"]);
    assert_eq!(doc.keynotes().len(), 1);
    assert_eq!(save(&doc, &meta).matches(r#""key":" ""#).count(), 0);
    // An id twice does.
    let (a, b) = (doc.keynotes().next().unwrap().0, text.clone());
    let ids: Vec<String> = keynoted()
        .0
        .doc
        .keynotes()
        .map(|(id, _)| id.to_string())
        .collect();
    let twice = b.replace(
        &format!(r#""id":"{}","key""#, ids[1]),
        &format!(r#""id":"{a}","key""#),
    );
    assert!(load_with_notes(&twice).is_err());
}

#[test]
fn a_column_of_a_newer_drifts_is_kept() {
    let (d, text) = tables();
    for source in TableSource::ALL.into_iter().filter(|s| s.is_live()) {
        let newer = text
            .replacen(
                r#""source":"sheets""#,
                &format!(r#""source":"{}""#, source.key()),
                1,
            )
            .replacen(r#""key":"rev""#, r#""key":"fire_rating""#, 1);
        let (doc, meta, notes) = load_with_notes(&newer).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(save(&doc, &meta), newer);
        let sheet = doc.sheet(d.sheet).unwrap();
        assert!(
            sheet
                .annotations
                .values()
                .any(|a| matches!(a, SheetAnnotation::Table(t) if t.source == source))
        );
    }
}

/// A drawing whose legends say something of one of each kind of thing, and the words.
fn legends() -> (Drawing, Vec<drift_core::LegendKey>) {
    use drift_core::{LegendInk, LegendKey};
    let mut d = drawing();
    let layer = d.doc.add_layer(drift_core::Layer::new("Demolished"));
    let set = drift_core::ValueSet {
        name: "Queen".into(),
        ..Default::default()
    };
    let block = d.doc.add_block(drift_core::Block {
        name: "Bed".into(),
        sketch: Some(Document::new().into()),
        sets: [(3, set)].into_iter().collect(),
        ..Default::default()
    });
    let keys = vec![
        LegendKey::Hatch {
            pattern: "ansi31".into(),
            background: None,
            ink: LegendInk::Layer(layer),
        },
        LegendKey::Hatch {
            pattern: "earth".into(),
            background: Some(Rgb([0xf2, 0xea, 0xd8])),
            ink: LegendInk::Own(Rgb([0x7a, 0x5c, 0x3a])),
        },
        LegendKey::Solid {
            opacity: 35,
            ink: LegendInk::Layer(layer),
        },
        LegendKey::LineType(LineType::Dashed),
        LegendKey::Layer(layer),
        LegendKey::Block { block, of: None },
        LegendKey::Block { block, of: Some(3) },
    ];
    for (k, key) in keys.iter().enumerate() {
        let text = format!("Words {k}");
        d.doc.set_legend_words(std::slice::from_ref(key), &text);
    }
    (d, keys)
}

fn legend_of(doc: &Document, source: TableSource) -> PaperTable {
    let mut all = doc.sheets().flat_map(|(_, s)| s.annotations.values());
    all.find_map(|a| match a {
        SheetAnnotation::Table(t) if t.source == source => Some(t.clone()),
        _ => None,
    })
    .expect("the legend")
}

#[test]
fn a_legend_and_its_words_round_trip() {
    let (mut d, keys) = legends();
    for source in TableSource::ALL.into_iter().filter(|s| s.is_legend()) {
        let mut t = PaperTable::new(source, V(20.0, 280.0));
        let its = keys.iter().filter(|k| k.source() == source);
        t.legend.order = its.clone().cloned().collect();
        t.legend.hidden = its.take(1).cloned().collect();
        t.shows = drift_core::Shows::Sheets;
        d.add(SheetAnnotation::Table(t));
    }
    let text = round_trip(&d.doc);
    for want in [
        r##"{"hatch":"earth","color":"#7a5c3a","background":"#f2ead8","text":"Words 1"}"##,
        r#""solid":35.0"#,
        r#"{"line_type":"dashed","text":"Words 3"}"#,
        r#""type":3,"text":"Words 6""#,
        r#""shows":"sheets","legend":{"order":[{"line_type":"dashed"}],"hidden":[{"line_type":"dashed"}]}"#,
    ] {
        assert!(text.contains(want), "{want} in {text}");
    }
    // Nothing is written of a legend that sets nothing.
    let mut d = drawing();
    let t = PaperTable::new(TableSource::Layers, V(20.0, 280.0));
    d.add(SheetAnnotation::Table(t));
    assert!(!round_trip(&d.doc).contains(r#""legend"#));
}

#[test]
fn what_a_legend_says_of_what_is_gone_or_unknown_is_dropped() {
    let (mut d, keys) = legends();
    let mut t = PaperTable::new(TableSource::Layers, V(20.0, 280.0));
    t.legend.hidden = vec![keys[4].clone()];
    d.add(SheetAnnotation::Table(t));
    let mut t = PaperTable::new(TableSource::LineTypes, V(20.0, 180.0));
    t.legend.order = vec![keys[3].clone()];
    t.shows = drift_core::Shows::Sheets;
    d.add(SheetAnnotation::Table(t));
    let text = save(&d.doc, &Metadata::default());
    // Its layer deleted: the words stay for Undo, and go with the save.
    let drift_core::LegendKey::Layer(layer) = keys[4] else {
        unreachable!()
    };
    d.doc.remove_layer(layer).unwrap();
    assert_eq!(d.doc.all_legend_words().len(), 7);
    let (back, ..) = load_with_notes(&save(&d.doc, &Metadata::default())).unwrap();
    assert_eq!(back.all_legend_words().len(), 4);
    assert!(legend_of(&back, TableSource::Layers).legend.is_empty());
    // Of a kind this build doesn't know, said twice, not whole, or blank.
    let newer = text
        .replace(
            r#"{"line_type":"dashed","text""#,
            r#"{"finish":"oak","text""#,
        )
        .replace(r#""solid":35.0"#, r#""solid":350.0"#)
        .replace(r##""color":"#7a5c3a""##, r#""color":"brown""#)
        .replace(r#""text":"Words 4""#, r#""text":"  ""#);
    let (back, _, notes) = load_with_notes(&newer).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back.all_legend_words().len(), 3);
    assert_eq!(
        legend_of(&back, TableSource::LineTypes).legend.order.len(),
        1
    );
    // On a table of another source: 2.0.7 keeps them where the source is changed.
    let other = text.replace(r#""source":"line_types""#, r#""source":"revisions""#);
    let (back, _, notes) = load_with_notes(&other).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert!(legend_of(&back, TableSource::Revisions).legend.is_empty());
}

/// A type deleted in 2.0.7, which keeps what this build's legends say of it: that isn't put on the
/// next type made here, which has its number, now or once it is saved.
#[test]
fn what_legends_said_of_a_type_deleted_elsewhere_is_not_the_next_ones() {
    use drift_core::LegendKey;
    let (mut d, keys) = legends();
    let queen = keys[6].clone();
    let LegendKey::Block { block, .. } = queen else {
        unreachable!()
    };
    for k in &keys[..6] {
        d.doc.set_legend_words(std::slice::from_ref(k), "");
    }
    let mut t = PaperTable::new(TableSource::BlockTypes, V(20.0, 280.0));
    t.legend.hidden = vec![queen.clone()];
    d.add(SheetAnnotation::Table(t));
    let text = save(&d.doc, &Metadata::default());
    let without = text.replace(r#""type":3"#, r#""type":4"#);
    assert_ne!(text, without);
    let (mut doc, meta, notes) = load_with_notes(&without).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert!(doc.all_legend_words().is_empty());
    assert!(legend_of(&doc, TableSource::BlockTypes).legend.is_empty());
    let mut b = doc.block(block).unwrap().clone();
    let set = drift_core::ValueSet {
        name: "King".into(),
        ..Default::default()
    };
    b.sets.insert(4, set);
    doc.set_block(block, b);
    let (doc, ..) = load_with_notes(&save(&doc, &meta)).unwrap();
    assert!(doc.all_legend_words().is_empty());
    assert!(legend_of(&doc, TableSource::BlockTypes).legend.is_empty());
}

/// So many that looking through them all for each would take minutes.
#[test]
fn very_many_legend_words_open() {
    let mut d = drawing();
    let key = |k| drift_core::LegendKey::Hatch {
        pattern: format!("p{k}"),
        background: None,
        ink: drift_core::LegendInk::Own(Rgb([0; 3])),
    };
    let many = (0..60_000).map(|k| (key(k), "x".to_owned())).collect();
    d.doc.put_legend_words(many);
    let (back, ..) = load_with_notes(&save(&d.doc, &Metadata::default())).unwrap();
    assert_eq!(back.all_legend_words().len(), 60_000);
}

#[test]
fn a_sheet_left_out_of_the_index_round_trips() {
    let mut d = drawing();
    assert!(!round_trip(&d.doc).contains("\"listed\""));
    let mut s = d.doc.sheet(d.sheet).unwrap().clone();
    s.listed = false;
    d.doc.set_sheet(d.sheet, s);
    let text = round_trip(&d.doc);
    assert_eq!(text.matches("\"listed\":false").count(), 1);
    assert!(!load(&text).unwrap().0.sheet(d.sheet).unwrap().listed);
}

#[test]
fn a_bad_table_is_refused() {
    let (_, text) = tables();
    let long = format!("\"title\":\"{}\"", "x".repeat(2_001));
    let columns = r#""columns":[{"width":40.0},{"width":40.0},{"width":40.0}]"#;
    let many = format!("\"columns\":[{}]", vec!["{\"width\":3.0}"; 41].join(","));
    for (from, to) in [
        (r#""source":"sheets""#, r#""source":"moon""#),
        (r#""source":"sheets","#, ""),
        (r#"["S-101","Foundations","",""]"#, r#"["S-101"]"#),
        (columns, r#""columns":[]"#),
        (columns, many.as_str()),
        (
            r#""key":"number","width":20.0"#,
            r#""key":"number","width":0.0"#,
        ),
        (
            r#""key":"number","width":20.0"#,
            r#""key":"number","width":1e999"#,
        ),
        (r#""key":"number","width":20.0"#, r#""width":20.0"#),
        (r#""key":"number""#, r#""key":"name""#),
        (r#""at":[20.0,280.0]"#, r#""at":[20.0,2.5e5]"#),
        (r#""height":2.5"#, r#""height":0.1"#),
        (r#""title":"Sheet index""#, long.as_str()),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from} in {text}");
        assert!(load(&text.replacen(from, to, 1)).is_err(), "{from} → {to}");
    }
}

/// A drawing with a paper triangle, a hatched circle with an outline, and a note arranged
/// under them, as saved.
fn regions() -> (Drawing, String, [SheetAnnotationId; 3]) {
    let mut d = drawing();
    let mut fill = hatch("ANSI31");
    fill.color = Some(Rgb([10, 20, 30]));
    fill.weight = Some(LineWeight(35));
    if let FillKind::Hatch(h) = &mut fill.kind {
        h.scale = 1.5;
        h.origin = V(5.0, 7.5);
    }
    let a = d.add(SheetAnnotation::Region {
        shape: triangle(),
        fill: paper(),
        outline: None,
    });
    let b = d.add(SheetAnnotation::Region {
        shape: PaperShape::Circle {
            center: V(150.0, 60.0),
            radius: 12.5,
        },
        fill,
        outline: Some(PaperPen {
            line_type: LineType::Dashed,
            ..PaperPen::default()
        }),
    });
    let note = d.add(SheetAnnotation::note("NOTE", V(20.0, 20.0)));
    let mut s = d.doc.sheet(d.sheet).unwrap().clone();
    s.set_drawing_order(vec![note, a, b]);
    d.doc.set_sheet(d.sheet, s);
    let text = save(&d.doc, &Metadata::default());
    (d, text, [note, a, b])
}

#[test]
fn a_region_far_off_the_paper_is_refused() {
    let (_, text, _) = regions();
    for (from, to) in [
        ("[90.0,70.0]]", "[90.0,2.5e5]]"),
        ("\"center\":[150.0,60.0]", "\"center\":[-1e300,60.0]"),
        ("\"radius\":12.5", "\"radius\":1e9"),
        ("\"origin\":[5.0,7.5]", "\"origin\":[5.0,2.5e5]"),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from} in {text}");
        assert!(load(&text.replacen(from, to, 1)).is_err(), "{to}");
    }
    // Within reach it opens.
    assert!(load(&text.replacen("[90.0,70.0]]", "[90.0,99999.0]]", 1)).is_ok());
}

#[test]
fn a_bad_region_or_order_is_refused() {
    let (_, text, [note, ..]) = regions();
    assert!(load(&text).is_ok());
    let fill = r#""fill":{"type":"paper"}"#;
    for (from, to) in [
        // Two corners, corners on one line, both shapes at once, or half of one.
        (",[90.0,70.0]]", "]"),
        ("[90.0,70.0]]", "[140.0,40.0]]"),
        (fill, &format!(r#""radius":3.0,{fill}"#)),
        ("\"radius\":12.5,", ""),
        ("\"radius\":12.5", "\"radius\":0.0"),
        // No fill, one this build doesn't know, a hatch of nothing, or numbers that can't be.
        (&format!(",{fill}"), ""),
        (fill, r#""fill":{"type":"gradient"}"#),
        ("\"pattern\":\"ANSI31\",", ""),
        ("\"scale\":1.5", "\"scale\":0.0"),
        ("\"weight\":0.35", "\"weight\":-0.35"),
        ("\"color\":\"#0a141e\"", "\"color\":\"navy\""),
        ("\"linetype\":\"dashed\"", "\"linetype\":\"none\""),
        (
            "\"outline\":{\"weight\":0.25",
            "\"outline\":{\"weight\":-1.0",
        ),
        // An order that names something else.
        (&format!("\"order\":[\"{note}\""), "\"order\":[\"e1\""),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from} in {text}");
        assert!(load(&text.replacen(from, to, 1)).is_err(), "{from} → {to}");
    }
    // An opacity out of range is brought into it, and a `model` left on a hatch passed over.
    let odd = text
        .replacen(fill, r#""fill":{"type":"solid","opacity":7.0}"#, 1)
        .replacen("\"scale\":1.5", "\"scale\":1.5,\"model\":true", 1);
    let (doc, _) = load(&odd).unwrap();
    for (_, s) in doc.sheets() {
        for a in s.annotations.values() {
            if let SheetAnnotation::Region { fill, .. } = a {
                assert_eq!(fill.opacity, 1.0);
                assert!(!matches!(&fill.kind, FillKind::Hatch(h) if h.model));
            }
        }
    }
}

#[test]
fn an_order_naming_what_is_not_there_is_repaired() {
    let (d, text, [note, a, b]) = regions();
    let odd = text.replacen(
        &format!("\"order\":[\"{note}\",\"{a}\",\"{b}\"]"),
        &format!("\"order\":[\"a9999\",\"{note}\",\"{a}\",\"{note}\",\"{b}\"]"),
        1,
    );
    assert_ne!(odd, text);
    let (doc, _, notes) = load_with_notes(&odd).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(doc, d.doc);
    // One it doesn't list (made by a build that knows nothing of it) has its usual place.
    let short = text.replacen(
        &format!("\"order\":[\"{note}\",\"{a}\",\"{b}\"]"),
        &format!("\"order\":[\"{note}\",\"{b}\"]"),
        1,
    );
    let (doc, _, notes) = load_with_notes(&short).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        doc.sheet(d.sheet).unwrap().drawing_order(),
        [a, note, b],
        "under what is drawn over fills"
    );
}

#[test]
fn a_drawing_without_sheet_annotations_writes_what_it_always_wrote() {
    // A sheet as a file from before sheets had annotations has it: its viewport has no id
    // and keeps no number (51.2) until the sheet's views change, so nothing new is written.
    let mut doc = Document::new();
    let view = doc.add_view(View::new(
        "Plan",
        Bounds {
            min: V(0.0, 0.0),
            max: V(100.0, 100.0),
        },
        1.0,
    ));
    let mut s = Sheet::new("A-101");
    s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
    doc.insert_sheet(SheetId(2), s.clone());
    let text = round_trip(&doc);
    let line = text.lines().find(|l| l.contains("\"viewports\"")).unwrap();
    assert!(!line.contains("\"annotations\""), "{line}");
    assert!(!line.contains("\"id\":\"r"), "{line}");
    assert!(!line.contains("\"number\""), "{line}");
    // A view placed now has both from the start.
    doc.add_sheet(s);
    let text = round_trip(&doc);
    let line = text.lines().filter(|l| l.contains("\"viewports\"")).nth(1);
    let line = line.unwrap();
    assert!(!line.contains("\"annotations\""), "{line}");
    assert!(
        line.contains("\"id\":\"r") && line.contains("\"number\":\"1\""),
        "{line}"
    );
}

/// A viewport's number (51.2) round-trips, typed or kept from its place, with its id. What an
/// older build can leave (rule 3) is repaired on reading: a number on two views of a sheet is
/// the first one's and the other is numbered by its place again, as is one that is blank; a
/// view placed there without a number takes the lowest that is free.
#[test]
fn a_viewport_number_round_trips_and_a_duplicate_is_let_go() {
    let mut d = drawing();
    // (A dimension through the second view and one through the third.)
    for port in [d.ports[1], d.ports[2]] {
        let measure = Constraint::Distance {
            a: d.points[0],
            b: d.points[1],
            value: 0.0,
        };
        d.add(SheetAnnotation::dimension(port, measure, None));
    }
    let mut s = d.doc.sheet(d.sheet).unwrap().clone();
    assert_eq!(s.view_numbers(), ["1", "2", "3"]);
    s.set_view_number(1, "A2").unwrap();
    s.reorder_views(&[2, 0, 1]);
    d.doc.set_sheet(d.sheet, s);
    let text = round_trip(&d.doc);
    let line = text.lines().find(|l| l.contains("\"viewports\"")).unwrap();
    for n in ["\"number\":\"3\"", "\"number\":\"1\"", "\"number\":\"A2\""] {
        assert!(line.contains(n), "{n} in {line}");
    }
    let (back, _) = load(&text).unwrap();
    let read = back.sheet(d.sheet).unwrap();
    assert_eq!(read.view_numbers(), ["3", "1", "A2"]);
    assert_eq!(read.viewports, d.doc.sheet(d.sheet).unwrap().viewports);

    // An older build's edits: the second view given the first one's number, the third's
    // blanked, and a fourth placed with none.
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let ports = json["sheets"][0]["viewports"].as_array_mut().unwrap();
    ports[1]["number"] = "3".into();
    ports[2]["number"] = "  ".into();
    let mut fourth = ports[0].clone();
    let fourth_fields = fourth.as_object_mut().unwrap();
    fourth_fields.remove("id");
    fourth_fields.remove("number");
    ports.push(fourth);
    let (repaired, _, notes) = load_with_notes(&json.to_string()).unwrap();
    assert!(notes.is_empty(), "nothing is lost: {notes:?}");
    let read = repaired.sheet(d.sheet).unwrap();
    let kept: Vec<Option<&str>> = read.viewports.iter().map(|p| p.number.as_deref()).collect();
    assert_eq!(kept, [Some("3"), None, None, None]);
    assert_eq!(read.view_numbers(), ["3", "1", "2", "4"], "no two alike");
    // It saves and opens again the same, and the annotations through the views are all
    // still there.
    let again = round_trip(&repaired);
    assert_eq!(load(&again).unwrap().0, repaired);
    assert_eq!(read.annotations.len(), 2);
    assert_eq!(read.annotations, d.doc.sheet(d.sheet).unwrap().annotations);
}

/// A viewport's number no build writes (rule 3: a file made elsewhere, or edited by hand) is
/// let go on reading, with nothing refused: one longer than a ring holds, or with a control
/// character in it. That view is numbered by its place again, and the file saves and opens
/// the same from then.
#[test]
fn a_viewport_number_too_long_or_not_text_is_let_go() {
    let d = drawing();
    let text = round_trip(&d.doc);
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let ports = json["sheets"][0]["viewports"].as_array_mut().unwrap();
    ports[0]["number"] = "SECTION-THROUGH-STAIR".into();
    ports[1]["number"] = "A\n2".into();
    ports[2]["number"] = " C-3 ".into();
    let (repaired, _, notes) = load_with_notes(&json.to_string()).unwrap();
    assert!(notes.is_empty(), "nothing is lost: {notes:?}");
    let read = repaired.sheet(d.sheet).unwrap();
    let kept: Vec<Option<&str>> = read.viewports.iter().map(|p| p.number.as_deref()).collect();
    assert_eq!(kept, [None, None, Some("C-3")]);
    assert_eq!(read.view_numbers(), ["1", "2", "C-3"]);
    let again = round_trip(&repaired);
    assert_eq!(load(&again).unwrap().0, repaired);
}

/// A number typed on a sheet read from a file older than 51.2 (no ids, no numbers) is
/// written with every other view's number, and every viewport of the sheet with an id.
#[test]
fn a_number_typed_on_an_older_files_sheet_writes_every_id() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v44.2.drift");
    let old = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let (mut doc, _) = load(&old).unwrap();
    let (id, mut sheet) = doc
        .sheets()
        .find(|(_, s)| !s.viewports.is_empty())
        .map(|(id, s)| (id, s.clone()))
        .expect("a sheet with a view");
    assert!(
        sheet
            .viewports
            .iter()
            .all(|p| p.id.is_none() && p.number.is_none())
    );
    sheet.set_view_number(0, "7").unwrap();
    doc.set_sheet(id, sheet);
    let kept = doc.sheet(id).unwrap();
    assert!(
        kept.viewports
            .iter()
            .all(|p| p.id.is_some() && p.number.is_some()),
        "{:?}",
        kept.viewports
    );
    let text = round_trip(&doc);
    let (back, _) = load(&text).unwrap();
    assert_eq!(back.sheet(id).unwrap().viewports, kept.viewports);
}

#[test]
fn an_older_file_opens_unchanged() {
    // The last fixture written before sheets had annotations of their own.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v44.2.drift");
    let old = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let (doc, meta, notes) = load_with_notes(&old).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    for (_, s) in doc.sheets() {
        assert!(s.annotations.is_empty());
        assert!(s.viewports.iter().all(|p| p.id.is_none()));
    }
    // Saved by this build it is the same file but for the version and reader lines.
    let saved = save(&doc, &meta);
    // (The fixture's whole-sketch option is a file of its own, with its own version.)
    let bumped = old
        .replace(
            "\"version\": 44,\n  \"reader\": 44,",
            &format!("\"version\": {FORMAT_VERSION},\n  \"reader\": {READER_VERSION},"),
        )
        .replace("\"reader\":44,", &format!("\"reader\":{READER_VERSION},"))
        .replace("\"version\":44,", &format!("\"version\":{FORMAT_VERSION},"));
    for (now, was) in saved.lines().zip(bumped.lines()) {
        assert_eq!(now, was);
    }
    assert_eq!(saved, bumped);
}

/// A file from before linework on sheets (51) opens as it was and saves as this build's:
/// nothing in it needed converting, and what it had on its sheet is still there.
#[test]
fn a_51_file_opens_and_saves_as_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v51.1.drift");
    let old = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert!(old.contains("\"version\": 51,\n  \"reader\": 50,"));
    let (doc, meta, notes) = load_with_notes(&old).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let own: Vec<&SheetAnnotation> = doc
        .sheets()
        .flat_map(|(_, s)| s.annotations.values())
        .collect();
    assert_eq!(own.len(), 2);
    assert!(
        !own.iter()
            .any(|a| matches!(a, SheetAnnotation::Line { .. }))
    );
    // Saved by this build it is the same file but for the version and reader lines.
    let saved = save(&doc, &meta);
    let bumped = as_current(&old, 51, 50);
    for (now, was) in saved.lines().zip(bumped.lines()) {
        assert_eq!(now, was);
    }
    assert_eq!(saved, bumped);
    // A line drawn on its sheet then makes it a file a 51 build refuses, and it opens again.
    let (mut doc, meta) = (doc, meta);
    let sheet = doc.sheets().next().unwrap().0;
    doc.add_sheet_annotation(
        sheet,
        SheetAnnotation::line(
            PaperShape::line(V(10.0, 10.0), V(60.0, 10.0)),
            PaperPen::default(),
        ),
    )
    .unwrap();
    let saved = save(&doc, &meta);
    assert!(saved.contains(r#"{"type":"line","id":"#), "{saved}");
    assert_eq!(load(&saved).unwrap().0, doc);
}

/// `old`, written at `version` with `reader`, as this build writes the same drawing: the
/// version and reader lines are this build's, a whole-sketch option's (a file of its own)
/// among them.
fn as_current(old: &str, version: u32, reader: u32) -> String {
    let now = old
        .replace(
            &format!("\"version\": {version},\n  \"reader\": {reader},"),
            &format!("\"version\": {FORMAT_VERSION},\n  \"reader\": {READER_VERSION},"),
        )
        .replace(
            &format!("\"reader\":{reader},"),
            &format!("\"reader\":{READER_VERSION},"),
        )
        .replace(
            &format!("\"version\":{version},"),
            &format!("\"version\":{FORMAT_VERSION},"),
        )
        .replace(
            &format!("\"version\":{version}}}"),
            &format!("\"version\":{FORMAT_VERSION}}}"),
        );
    assert_ne!(now, old);
    now
}

/// A file from before the heads, frames and leader settings of 53 opens as it was and saves
/// as this build's: nothing in it needed converting, and it says nothing of what is new.
#[test]
fn a_52_file_opens_and_saves_as_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v52.drift");
    let old = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert!(old.contains("\"version\": 52,\n  \"reader\": 52,"));
    let (mut doc, meta, notes) = load_with_notes(&old).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let saved = save(&doc, &meta);
    let bumped = as_current(&old, 52, 52);
    for (now, was) in saved.lines().zip(bumped.lines()) {
        assert_eq!(now, was);
    }
    assert_eq!(saved, bumped);
    // A leader given a box end then makes it a file a 52 build refuses, and it opens again.
    let (sheet, id, mut note) = doc
        .sheets()
        .find_map(|(s, sheet)| {
            sheet.annotations.iter().find_map(|(id, a)| match a {
                SheetAnnotation::Note { .. } => Some((s, *id, a.clone())),
                _ => None,
            })
        })
        .unwrap();
    if let SheetAnnotation::Note { leaders, .. } = &mut note {
        leaders[0].leader.end = LeaderEnd::Box;
    }
    doc.set_sheet_annotation(sheet, id, note).unwrap();
    // And a symbol, a table and a revision cloud.
    let arrow = SheetAnnotation::Symbol {
        what: PaperSymbol::NorthArrow { size: 15.0 },
        at: V(30.0, 30.0),
        angle: 0.0,
    };
    doc.add_sheet_annotation(sheet, arrow).unwrap();
    let table = PaperTable::new(TableSource::Sheets, V(30.0, 200.0));
    doc.add_sheet_annotation(sheet, SheetAnnotation::Table(table))
        .unwrap();
    let cloud = RevisionCloud {
        ring: vec![V(10.0, 10.0), V(60.0, 10.0), V(60.0, 40.0)],
        port: None,
        issue: None,
        tag: None,
        arc: 8.0,
    };
    doc.add_sheet_annotation(sheet, SheetAnnotation::Cloud(cloud))
        .unwrap();
    let saved = save(&doc, &meta);
    assert!(saved.contains(r#""type":"table""#), "{saved}");
    assert!(saved.contains(r#""end":"box""#), "{saved}");
    assert!(saved.contains(r#""kind":"north_arrow""#), "{saved}");
    assert!(saved.contains(&format!("\n  \"reader\": {READER_VERSION},")));
    assert_eq!(load(&saved).unwrap().0, doc);
}

/// Every head, frame and place a leader lands, in the model and on a sheet, and a leader's
/// own size.
#[test]
fn every_head_frame_and_attachment_round_trips() {
    use drift_core::{Annotation, AnnotationRef};
    let mut d = drawing();
    let dim = d
        .doc
        .add_constraint(Constraint::Distance {
            a: d.points[0],
            b: d.points[1],
            value: 4000.0,
        })
        .unwrap();
    // The heads of dimensions: the drawing's, a dimension's own, and at its other end.
    for (k, head) in ArrowStyle::ALL.into_iter().enumerate() {
        let far = ArrowStyle::ALL[(k + 1) % ArrowStyle::ALL.len()];
        let mut style = d.doc.draft_style();
        style.arrow = head;
        d.doc.set_draft_style(style);
        let look = StyleOverride {
            arrow: Some(head),
            arrow_far: Some(far),
            ..StyleOverride::default()
        };
        d.doc
            .set_style_override(AnnotationRef::Dimension(dim), look);
        let on_sheet = d.add(SheetAnnotation::Dimension {
            port: d.ports[0],
            measure: d.measures()[0],
            label: None,
            spot: None,
            note: DimNote::default(),
            look,
        });
        let text = round_trip(&d.doc);
        // (The drawing's own style is written in full unless it is the usual one, and never
        // has a second head.)
        let drafting = text.lines().find(|l| l.contains("\"drafting\""));
        assert!(drafting.is_none_or(|l| !l.contains("arrow_far")), "{text}");
        assert!(text.contains(&format!(r#""arrow_far":"{}""#, far.key())));
        let (back, _) = load(&text).unwrap();
        assert_eq!(back.draft_style().arrow, head);
        assert_eq!(back.style_override(AnnotationRef::Dimension(dim)), look);
        assert_eq!(
            back.sheet_annotation(d.sheet, on_sheet).unwrap().look(),
            look
        );
    }
    // Notes: a leader for every end, landing everywhere, in every frame.
    for (k, frame) in NoteFrame::ALL.into_iter().enumerate() {
        let leaders: Vec<Leader> = LeaderEnd::ALL
            .into_iter()
            .enumerate()
            .map(|(i, end)| Leader {
                end,
                size: (i % 2 == 0).then_some(1.25 + i as f64),
                attach: drift_core::Attach::ALL[(i + k) % drift_core::Attach::ALL.len()],
                ..Leader::to(Anchor::Free(V(i as f64, -4.0)))
            })
            .collect();
        let style = NoteStyle {
            frame,
            ..NoteStyle::default()
        };
        d.doc
            .add_annotation(Annotation::Note {
                text: "N".into(),
                at: V(5.0, 5.0),
                leaders: leaders.clone(),
                style: style.clone(),
            })
            .unwrap();
        d.add(SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "S".into(),
            at: V(50.0, 50.0),
            leaders: leaders
                .into_iter()
                .map(|leader| SheetLeader {
                    leader,
                    port: None,
                    host: None,
                    spot: None,
                })
                .collect(),
            style,
            look: StyleOverride::default(),
        });
    }
    // A line's two ends.
    for (k, end) in LeaderEnd::ALL.into_iter().enumerate() {
        d.add(SheetAnnotation::Line {
            shape: PaperShape::line(V(10.0, 10.0), V(60.0, 10.0)),
            pen: PaperPen::default(),
            ends: [end, LeaderEnd::ALL[(k + 1) % LeaderEnd::ALL.len()]],
        });
    }
    let text = round_trip(&d.doc);
    for key in ["heavy_tick", "open_dot", "box", "triangle", "loop", "tick"] {
        assert!(text.contains(&format!(r#""end":"{key}""#)), "{key}");
    }
    for key in ["middle", "bottom", "underline"] {
        assert!(text.contains(&format!(r#""attach":"{key}""#)), "{key}");
    }
    assert!(
        !text.contains(r#""attach":"top""#),
        "the usual isn't written"
    );
    assert_eq!(load(&text).unwrap().0, d.doc);
}

/// A size no end can have, or a word this build doesn't know, is refused with whose it is, in
/// the model and on a sheet.
#[test]
fn a_bad_leader_size_or_attach_is_refused() {
    use drift_core::{Annotation, AnnotationRef};
    let mut d = drawing();
    let leader = Leader {
        size: Some(4.0),
        attach: drift_core::Attach::Middle,
        ..Leader::to(Anchor::Free(V(1.0, 1.0)))
    };
    let look = StyleOverride {
        arrow_far: Some(ArrowStyle::Box),
        ..StyleOverride::default()
    };
    let model = d
        .doc
        .add_annotation(Annotation::Note {
            text: "N".into(),
            at: V(5.0, 5.0),
            leaders: vec![leader],
            style: NoteStyle::default(),
        })
        .unwrap();
    d.doc
        .set_style_override(AnnotationRef::Annotation(model), look);
    let model = save(&d.doc, &Metadata::default());
    let mut d = drawing();
    d.add(SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: "S".into(),
        at: V(50.0, 50.0),
        leaders: vec![SheetLeader {
            leader,
            port: None,
            host: None,
            spot: None,
        }],
        style: NoteStyle::default(),
        look,
    });
    let sheet = save(&d.doc, &Metadata::default());
    for text in [&model, &sheet] {
        assert!(load(text).is_ok());
        for (was, now, field) in [
            (r#""size":4.0"#, r#""size":0.0"#, "invalid \"size\""),
            (r#""size":4.0"#, r#""size":-1.0"#, "invalid \"size\""),
            (
                r#""attach":"middle""#,
                r#""attach":"sideways""#,
                "invalid \"attach\"",
            ),
            (r#""arrow_far":"box""#, r#""arrow_far":"star""#, "arrow_far"),
        ] {
            assert_eq!(text.matches(was).count(), 1, "{was} in {text}");
            let err = load(&text.replacen(was, now, 1)).unwrap_err().to_string();
            assert!(err.contains(field), "{now}: {err}");
        }
    }
    // And one can't be put on a sheet.
    let bad = SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: "S".into(),
        at: V(50.0, 50.0),
        leaders: vec![SheetLeader {
            leader: Leader {
                size: Some(0.0),
                ..leader
            },
            port: None,
            host: None,
            spot: None,
        }],
        style: NoteStyle::default(),
        look: StyleOverride::default(),
    };
    assert!(d.doc.add_sheet_annotation(d.sheet, bad).is_err());
}

#[test]
fn a_drawing_without_the_new_settings_writes_none_of_them() {
    let (_, text) = tied();
    // (A sheet has a paper size of its own: the annotations are what is looked in.)
    let line = text.lines().find(|l| l.contains("\"annotations\""));
    let own = line
        .and_then(|l| l.split_once("\"annotations\""))
        .unwrap()
        .1;
    assert!(own.contains("\"leaders\""), "{own}");
    for word in ["arrow_far", "attach", "\"size\""] {
        assert!(!own.contains(word), "{word} in {own}");
    }
}

/// A saved drawing with a dimension through the first viewport and a note with a leader
/// through it to a line and one to the paper.
fn tied() -> (Drawing, String) {
    let mut d = drawing();
    d.add(SheetAnnotation::dimension(
        d.ports[0],
        Constraint::Distance {
            a: d.points[0],
            b: d.points[1],
            value: 0.0,
        },
        Some(V(0.0, -8.0)),
    ));
    d.add(SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: "WALL".into(),
        at: V(60.0, 260.0),
        leaders: vec![
            SheetLeader::through(
                d.ports[0],
                Anchor::Curve {
                    curve: d.lines[1],
                    t: 0.5,
                },
            ),
            SheetLeader::on_paper(V(70.0, 240.0)),
        ],
        style: NoteStyle::default(),
        look: StyleOverride::default(),
    });
    let text = save(&d.doc, &Metadata::default());
    (d, text)
}

fn sheet_notes(doc: &Document, sheet: SheetId) -> Vec<SheetAnnotation> {
    doc.sheet(sheet)
        .unwrap()
        .annotations
        .values()
        .cloned()
        .collect()
}

#[test]
fn what_an_older_build_left_dangling_is_repaired_and_said() {
    let (d, text) = tied();
    let port = d.ports[0].to_string();
    // An older build passes the annotations over and keeps them. It took the view off the
    // sheet (here: the viewport's id is gone with it): the dimension goes, the note keeps
    // its text and its paper leader, and the file says so when it opens.
    let without_port = text.replacen(&format!(",\"id\":\"{port}\""), "", 1);
    assert_ne!(without_port, text);
    let (doc, _, notes) = load_with_notes(&without_port).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("A-101") && notes[0].contains("2 annotations"),
        "{notes:?}"
    );
    let left = sheet_notes(&doc, d.sheet);
    assert_eq!(left.len(), 1);
    assert!(matches!(
        &left[0],
        SheetAnnotation::Note { text, at, leaders, .. }
            if text == "WALL" && *at == V(60.0, 260.0)
                && leaders[..] == [SheetLeader::on_paper(V(70.0, 240.0))]
    ));
    // Repaired, it saves and opens clean: the repair is written, not carried along as
    // something of the file's this build doesn't know.
    let (doc, meta, _) = load_with_notes(&without_port).unwrap();
    assert!(!meta.carried.any());
    let saved = save(&doc, &meta);
    assert!(!saved.contains("\"type\":\"dimension\""), "{saved}");
    let (again, _, notes) = load_with_notes(&saved).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(again, doc);

    // Every annotation of a sheet gone at once (the sheet then writes no `annotations` at
    // all): written as repaired too.
    let only_dimension = {
        let mut d = drawing();
        d.add(SheetAnnotation::dimension(
            d.ports[0],
            Constraint::Distance {
                a: d.points[0],
                b: d.points[1],
                value: 0.0,
            },
            None,
        ));
        save(&d.doc, &Metadata::default())
    };
    let dangling = only_dimension.replacen(&format!(",\"id\":\"{port}\""), "", 1);
    assert_ne!(dangling, only_dimension);
    let (doc, meta, notes) = load_with_notes(&dangling).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(!meta.carried.any());
    let saved = save(&doc, &meta);
    assert!(!saved.contains("\"annotations\""), "{saved}");
    let (again, _, notes) = load_with_notes(&saved).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(again, doc);

    // It deleted the line the leader was on: the same, for that leader alone.
    let line = d.lines[1].to_string();
    let gone = format!("\"curve\":\"{line}\"");
    assert!(text.contains(&gone));
    let dangling = text.replace(&gone, "\"curve\":\"e9999\"");
    let (doc, _, notes) = load_with_notes(&dangling).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("1 annotation "), "{notes:?}");
    let left = sheet_notes(&doc, d.sheet);
    assert_eq!(left.len(), 2, "the dimension is on other geometry");
    assert!(left.iter().any(|a| matches!(
        a,
        SheetAnnotation::Note { leaders, .. } if leaders.len() == 1 && leaders[0].port.is_none()
    )));
}

#[test]
fn a_dimension_its_geometry_no_longer_fits_is_dropped_not_refused() {
    // In the app: an angle between two edges, one of which then becomes an arc in place
    // (it keeps its id). The dimension goes in that step, so what is saved opens again.
    let mut d = drawing();
    let angle = d.add(SheetAnnotation::dimension(
        d.ports[0],
        Constraint::Angle {
            a: d.lines[0],
            b: d.lines[3],
            degrees: 0.0,
        },
        None,
    ));
    let c = d.doc.add_point(V(2000.0, -5000.0));
    let arc = drift_core::EntityKind::Arc {
        center: c,
        start: d.points[0],
        end: d.points[1],
    };
    let before = save(&d.doc, &Metadata::default());
    d.doc.set_entity_kind(d.lines[0], arc).unwrap();
    assert!(d.doc.sheet_annotation(d.sheet, angle).is_none());
    round_trip(&d.doc);

    // A file that has one all the same (written before the kind check, or by hand): the
    // angle dimension as it was, with its line now an arc. It opens; the dimension is
    // dropped and the file says so; saved, it opens clean.
    let after = save(&d.doc, &Metadata::default());
    let sheet_line = |t: &str| {
        t.lines()
            .find(|l| l.contains("\"name\":\"A-101\""))
            .unwrap()
            .to_owned()
    };
    let stale = after.replacen(&sheet_line(&after), &sheet_line(&before), 1);
    assert!(stale.contains("\"type\":\"angle\""), "{stale}");
    let (doc, meta, notes) =
        load_with_notes(&stale).expect("a wrong-kind dimension is no reason to refuse the file");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("A-101") && notes[0].contains("1 annotation "),
        "{notes:?}"
    );
    assert!(doc.sheet(d.sheet).unwrap().annotations.is_empty());
    let (again, _, notes) = load_with_notes(&save(&doc, &meta)).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(again, doc);

    // A radius of a point (not a curve at all): dropped the same way.
    let (t, text) = tied();
    let a = t.points[0].to_string();
    let from = format!("\"measure\":{{\"type\":\"distance\",\"a\":\"{a}\"");
    assert!(text.contains(&from), "{text}");
    let radius = text.replacen(
        &from,
        &format!("\"measure\":{{\"type\":\"radius\",\"curve\":\"{a}\",\"a\":\"{a}\""),
        1,
    );
    let (doc, _, notes) = load_with_notes(&radius).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        sheet_notes(&doc, t.sheet)
            .iter()
            .all(|a| matches!(a, SheetAnnotation::Note { .. }))
    );

    // A leader "on a curve" that names a point is at that point: it has a place, so it
    // is kept and drawn there, with nothing to say.
    let line = t.lines[1].to_string();
    let on_point = text.replace(
        &format!("\"curve\":\"{line}\""),
        &format!("\"curve\":\"{a}\""),
    );
    assert_ne!(on_point, text);
    let (doc, _, notes) = load_with_notes(&on_point).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let sheet = doc.sheet(t.sheet).unwrap();
    let tips: Vec<DVec2> = sheet
        .annotations
        .values()
        .filter_map(|a| match a {
            SheetAnnotation::Note { leaders, .. } => leaders.iter().find(|l| l.port.is_some()),
            SheetAnnotation::Dimension { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => None,
        })
        .filter_map(|l| doc.sheet_leader_tip(sheet, l))
        .collect();
    let view = doc.port_view(sheet, t.ports[0]).unwrap();
    assert_eq!(tips, [view.to_paper(V(0.0, 0.0))]);
}

#[test]
fn paper_numbers_far_off_the_paper_are_refused() {
    // Finite, but so large that drawn through 32-bit screen points they would reach the PDF
    // and SVG as `inf` or `NaN`: refused on reading, like any number that isn't one.
    let (_, text) = tied();
    for (from, to) in [
        ("\"at\":[60.0,260.0]", "\"at\":[1e300,-1e300]"),
        ("\"label\":[0.0,-8.0]", "\"label\":[1e308,1e308]"),
        ("\"at\":[70.0,240.0]", "\"at\":[0.0,2.5e5]"),
    ] {
        assert!(text.contains(from), "{from}");
        let bad = text.replacen(from, to, 1);
        assert!(load(&bad).is_err(), "{to}");
    }
    // A line's corners, a circle's centre and a radius are paper numbers too.
    let (mut d, _) = tied();
    d.add(SheetAnnotation::line(
        PaperShape::line(V(10.0, 10.0), V(60.0, 10.0)),
        PaperPen::default(),
    ));
    d.add(SheetAnnotation::line(
        PaperShape::Circle {
            center: V(30.0, 30.0),
            radius: 5.0,
        },
        PaperPen::default(),
    ));
    let lines = save(&d.doc, &Metadata::default());
    for (from, to) in [
        ("[60.0,10.0]]", "[60.0,2.5e5]]"),
        ("\"center\":[30.0,30.0]", "\"center\":[-1e300,30.0]"),
        ("\"radius\":5.0", "\"radius\":1e9"),
    ] {
        assert!(lines.contains(from), "{from}");
        assert!(load(&lines.replacen(from, to, 1)).is_err(), "{to}");
    }
    assert!(load(&lines.replacen("[60.0,10.0]]", "[60.0,99999.0]]", 1)).is_ok());
    // Within reach (100 m of paper) it opens.
    let ok = text.replacen("\"at\":[60.0,260.0]", "\"at\":[99999.0,-99999.0]", 1);
    assert!(load(&ok).is_ok());
}

#[test]
fn a_bad_sheet_annotation_is_refused() {
    let (mut d, _) = tied();
    d.add(SheetAnnotation::Line {
        shape: PaperShape::line(V(10.0, 10.0), V(60.0, 10.0)),
        pen: PaperPen {
            line_type: LineType::Dashed,
            color: Some(Rgb([200, 0, 0])),
            ..PaperPen::default()
        },
        ends: [LeaderEnd::Arrow, LeaderEnd::None],
    });
    d.add(SheetAnnotation::line(
        PaperShape::Arc {
            center: V(30.0, 30.0),
            radius: 5.0,
            from: 0.0,
            to: 1.0,
        },
        PaperPen::default(),
    ));
    let text = save(&d.doc, &Metadata::default());
    let edit = |from: &str, to: &str| {
        assert!(text.contains(from), "{from} in {text}");
        text.replacen(from, to, 1)
    };
    let (a, line) = (d.points[0].to_string(), d.lines[0].to_string());
    let bad = [
        // Not a kind of dimension, or a relation rather than one.
        edit(
            "\"measure\":{\"type\":\"distance\"",
            "\"measure\":{\"type\":\"sideways\"",
        ),
        edit(
            "\"measure\":{\"type\":\"distance\"",
            "\"measure\":{\"type\":\"coincident\"",
        ),
        // Missing what it measures; ids that aren't ids; numbers that aren't numbers.
        edit(&format!("\"a\":\"{a}\",\"b\""), "\"b\""),
        edit(
            "\"type\":\"dimension\",\"id\":\"a",
            "\"type\":\"dimension\",\"id\":\"n",
        ),
        edit("\"port\":\"r", "\"port\":\"w"),
        edit("\"label\":[0.0,-8.0]", "\"label\":[0.0,1e999]"),
        edit("\"at\":[60.0,260.0]", "\"at\":[60.0,null]"),
        edit("\"type\":\"note\"", "\"type\":\"balloon\""),
        // A leader to geometry with no viewport to see it through.
        edit(
            "{\"leader\":{\"to\":{\"at\":[70.0,240.0]}}}",
            &format!("{{\"leader\":{{\"to\":{{\"point\":\"{a}\"}}}}}}"),
        ),
        // A line far off the paper, of one point, of points that are all one place, or
        // closed with two; one that is two shapes at once, or none.
        edit("[60.0,10.0]]", "[60.0,1e300]]"),
        edit(
            "\"points\":[[10.0,10.0],[60.0,10.0]]",
            "\"points\":[[10.0,10.0]]",
        ),
        edit("[60.0,10.0]]", "[10.0,10.0]]"),
        edit("[60.0,10.0]]", "[60.0,10.0]],\"closed\":true"),
        edit("[60.0,10.0]]", "[60.0,10.0]],\"radius\":4.0"),
        edit("\"points\":[[10.0,10.0],[60.0,10.0]],", ""),
        // A pen that isn't one: a weight below nothing, no stroke, a colour or a head that
        // isn't a colour or a head.
        edit("\"weight\":0.25,\"linetype\":\"dashed\"", "\"weight\":-1.0"),
        edit("\"linetype\":\"dashed\"", "\"linetype\":\"none\""),
        edit("\"linetype\":\"dashed\"", "\"linetype\":\"wavy\""),
        edit("\"color\":\"#c80000\"", "\"color\":\"red\""),
        edit("\"start\":\"arrow\"", "\"start\":\"feather\""),
        // An arc with one angle, no radius, a radius of nothing, or an angle that isn't one.
        edit("\"from\":0.0,", ""),
        edit("\"radius\":5.0,", ""),
        edit("\"radius\":5.0", "\"radius\":0.0"),
        edit("\"to\":1.0", "\"to\":1e999"),
    ];
    for file in bad {
        assert!(load(&file).is_err(), "{file}");
    }
    let _ = line;
    // The same id twice, on one sheet or across two, is refused too.
    let line = text
        .lines()
        .find(|l| l.contains("\"annotations\""))
        .unwrap();
    let start = line.find("{\"type\":\"dimension\"").unwrap();
    let end = line[start..].find("},{\"type\":\"note\"").unwrap() + start + 1;
    let record = &line[start..end];
    let twice = text.replacen(record, &format!("{record},{record}"), 1);
    assert!(load(&twice).is_err());
    let other = text.replacen(
        "\"name\":\"A-102\"",
        &format!("\"name\":\"A-102\",\"annotations\":[{{\"type\":\"note\",\"id\":\"{}\",\"text\":\"x\",\"at\":[1.0,1.0]}}]",
            d.doc.sheet(d.sheet).unwrap().annotations.keys().next().unwrap()),
        1,
    );
    assert_ne!(other, text);
    assert!(load(&other).is_err());
}

// ----- Properties ------------------------------------------------------------------------

fn coordinate() -> impl Strategy<Value = f64> {
    prop_oneof![
        -500.0..500.0f64,
        Just(0.0),
        Just(-0.0),
        Just(1e-9),
        Just(12_345.678),
    ]
}

fn point() -> impl Strategy<Value = DVec2> {
    (coordinate(), coordinate()).prop_map(|(x, y)| V(x, y))
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[ -~]{0,24}",
        Just("Ø25 ±0.1\n“quoted” \\ / \u{1F600}".to_owned()),
    ]
}

/// What a generated leader is made from: its viewport (or the paper), what it points at
/// (a model point, a sketch point or a spot on a line) and which, a point and a number for
/// those, its shape and end, whether it has a shoulder, and its own size and where it lands.
type LeaderSeed = (
    Option<usize>,
    u8,
    usize,
    DVec2,
    f64,
    u8,
    usize,
    bool,
    (Option<f64>, usize),
);

/// A leader: to the paper, or through viewport `port` (0–2) to a model point, a sketch
/// point (0–3) or a spot on a line (0–3).
fn leader() -> impl Strategy<Value = LeaderSeed> {
    (
        prop::option::of(0..3usize),
        0..3u8,
        0..4usize,
        point(),
        -2.0..2.0f64,
        0..3u8,
        0..LeaderEnd::ALL.len(),
        any::<bool>(),
        (
            prop::option::of(0.1..50.0f64),
            0..drift_core::Attach::ALL.len(),
        ),
    )
}

#[derive(Clone, Debug)]
enum Made {
    Note {
        text: String,
        at: DVec2,
        leaders: Vec<LeaderSeed>,
        bold: bool,
        frame: usize,
        height: Option<f64>,
    },
    Dimension {
        port: usize,
        measure: usize,
        label: Option<DVec2>,
        prefix: String,
        height: Option<f64>,
        heads: (Option<usize>, Option<usize>),
    },
    Line {
        /// 0 a polyline, 1 a closed one, 2 a circle, 3 an arc.
        kind: u8,
        points: Vec<DVec2>,
        radius: f64,
        angles: (f64, f64),
        weight: usize,
        line_type: usize,
        color: Option<[u8; 3]>,
        ends: (usize, usize),
    },
    Region {
        /// A circle, not a polygon.
        round: bool,
        points: Vec<DVec2>,
        radius: f64,
        /// 0 solid, 1 paper, 2 a hatch.
        kind: u8,
        scale: f64,
        color: Option<[u8; 3]>,
        opacity: f64,
        weight: Option<usize>,
        outline: Option<usize>,
    },
    Cloud {
        ring: Vec<DVec2>,
        port: Option<usize>,
        tag: Option<DVec2>,
        arc: f64,
    },
    Table {
        source: usize,
        at: DVec2,
        /// Each column's width and heading.
        columns: Vec<(f64, String)>,
        rows: Vec<String>,
        header: bool,
        title: String,
        height: Option<f64>,
    },
    Symbol {
        /// 0 an arrow, 1 a scale bar, 2 a break line, 3 the block.
        kind: u8,
        at: DVec2,
        angle: f64,
        /// Its size or length; a block's scale.
        size: f64,
        port: usize,
    },
}

fn made() -> impl Strategy<Value = Made> {
    prop_oneof![
        (
            text(),
            point(),
            prop::collection::vec(leader(), 0..4),
            any::<bool>(),
            0..NoteFrame::ALL.len(),
            prop::option::of(0.5..20.0f64),
        )
            .prop_map(|(text, at, leaders, bold, frame, height)| Made::Note {
                text,
                at,
                leaders,
                bold,
                frame,
                height,
            }),
        (
            0..3usize,
            0..7usize,
            prop::option::of(point()),
            text(),
            prop::option::of(0.5..20.0f64),
            (
                prop::option::of(0..ArrowStyle::ALL.len()),
                prop::option::of(0..ArrowStyle::ALL.len()),
            ),
        )
            .prop_map(
                |(port, measure, label, prefix, height, heads)| Made::Dimension {
                    heads,
                    port,
                    measure,
                    label,
                    prefix,
                    height,
                }
            ),
        (
            0..4u8,
            prop::collection::vec(point(), 3..8),
            0.001..5_000.0f64,
            (-7.0..7.0f64, -7.0..7.0f64),
            0..LineWeight::CAD.len(),
            0..LineType::ALL.len(),
            prop::option::of(any::<[u8; 3]>()),
            (0..LeaderEnd::ALL.len(), 0..LeaderEnd::ALL.len()),
        )
            .prop_map(
                |(kind, points, radius, angles, weight, line_type, color, ends)| Made::Line {
                    kind,
                    points,
                    radius,
                    angles,
                    weight,
                    line_type,
                    color,
                    ends,
                }
            ),
        (
            any::<bool>(),
            prop::collection::vec(point(), 3..8),
            0.001..5_000.0f64,
            0..3u8,
            0.001..100.0f64,
            prop::option::of(any::<[u8; 3]>()),
            0.0..=1.0f64,
            prop::option::of(0..LineWeight::CAD.len()),
            prop::option::of(0..LineWeight::CAD.len()),
        )
            .prop_map(
                |(round, points, radius, kind, scale, color, opacity, weight, outline)| {
                    Made::Region {
                        round,
                        points,
                        radius,
                        kind,
                        scale,
                        color,
                        opacity,
                        weight,
                        outline,
                    }
                }
            ),
        (
            0..4u8,
            point(),
            -720.0..720.0f64,
            0.001..500.0f64,
            0..3usize
        )
            .prop_map(|(kind, at, angle, size, port)| Made::Symbol {
                kind,
                at,
                angle,
                size,
                port,
            }),
        (
            prop::collection::vec(point(), 3..9),
            prop::option::of(0..3usize),
            prop::option::of(point()),
            1.0..100.0f64,
        )
            .prop_map(|(ring, port, tag, arc)| Made::Cloud {
                ring,
                port,
                tag,
                arc,
            }),
        (
            0..TableSource::ALL.len(),
            point(),
            prop::collection::vec((2.0..200.0f64, text()), 1..5),
            prop::collection::vec(text(), 0..4),
            any::<bool>(),
            text(),
            prop::option::of(0.5..20.0f64),
        )
            .prop_map(
                |(source, at, columns, rows, header, title, height)| Made::Table {
                    source,
                    at,
                    columns,
                    rows,
                    header,
                    title,
                    height,
                }
            ),
    ]
}

fn build(d: &Drawing, m: &Made) -> SheetAnnotation {
    match m {
        Made::Note {
            text,
            at,
            leaders,
            bold,
            frame,
            height,
        } => SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: text.clone(),
            at: *at,
            leaders: leaders
                .iter()
                .map(
                    |(port, kind, which, p, t, shape, end, shoulder, (size, attach))| {
                        let to = match (port, kind) {
                            (None, _) | (Some(_), 0) => Anchor::Free(*p),
                            (Some(_), 1) => Anchor::Point(d.points[*which]),
                            (Some(_), _) => Anchor::Curve {
                                curve: d.lines[*which],
                                t: *t,
                            },
                        };
                        SheetLeader {
                            leader: Leader {
                                to,
                                end: LeaderEnd::ALL[*end],
                                shape: match shape {
                                    0 => LeaderShape::Straight,
                                    1 => LeaderShape::Bent(*p),
                                    _ => LeaderShape::Curved(t.clamp(-1.0, 1.0)),
                                },
                                shoulder: *shoulder,
                                shoulder_len: if *shoulder { Leader::SHOULDER } else { 4.0 },
                                size: *size,
                                attach: drift_core::Attach::ALL[*attach],
                            },
                            port: port.map(|i| d.ports[i]),
                            host: None,
                            spot: None,
                        }
                    },
                )
                .collect(),
            style: NoteStyle {
                bold: *bold,
                frame: NoteFrame::ALL[*frame],
                height: *height,
                ..NoteStyle::default()
            },
            look: StyleOverride::default(),
        },
        Made::Dimension {
            port,
            measure,
            label,
            prefix,
            height,
            heads,
        } => SheetAnnotation::Dimension {
            port: d.ports[*port],
            measure: d.measures()[*measure],
            label: *label,
            spot: None,
            note: DimNote {
                prefix: prefix.clone(),
                ..DimNote::default()
            },
            look: StyleOverride {
                text_height: *height,
                arrow: heads.0.map(|k| ArrowStyle::ALL[k]),
                arrow_far: heads.1.map(|k| ArrowStyle::ALL[k]),
                ..StyleOverride::default()
            },
        },
        Made::Line {
            kind,
            points,
            radius,
            angles,
            weight,
            line_type,
            color,
            ends,
        } => {
            // (Corners that are all one place make no line: the last is put elsewhere.)
            let mut points = points.clone();
            if points.iter().all(|p| *p == points[0]) {
                *points.last_mut().unwrap() += V(1.0, 0.0);
            }
            SheetAnnotation::Line {
                shape: match kind {
                    0 | 1 => PaperShape::Polyline {
                        points,
                        closed: *kind == 1,
                    },
                    2 => PaperShape::Circle {
                        center: points[0],
                        radius: *radius,
                    },
                    _ => PaperShape::Arc {
                        center: points[0],
                        radius: *radius,
                        from: angles.0,
                        to: angles.1,
                    },
                },
                pen: PaperPen {
                    weight: LineWeight::CAD[*weight],
                    line_type: LineType::ALL[*line_type],
                    color: color.map(Rgb),
                },
                ends: [LeaderEnd::ALL[ends.0], LeaderEnd::ALL[ends.1]],
            }
        }
        Made::Cloud {
            ring,
            port,
            tag,
            arc,
        } => {
            let mut ring = ring.clone();
            // (Never all in one place.)
            ring[0] = ring[1] + V(1.0, 0.0);
            SheetAnnotation::Cloud(RevisionCloud {
                ring,
                port: port.map(|p| d.ports[p]),
                issue: None,
                tag: *tag,
                arc: *arc,
            })
        }
        Made::Table {
            source,
            at,
            columns,
            rows,
            header,
            title,
            height,
        } => {
            let source = TableSource::ALL[*source];
            let live = source.is_live();
            let columns: Vec<TableColumn> = columns
                .iter()
                .enumerate()
                .map(|(k, (width, title))| TableColumn {
                    key: if live {
                        format!("column {k}")
                    } else {
                        String::new()
                    },
                    title: title.clone(),
                    width: *width,
                })
                .collect();
            let n = columns.len();
            SheetAnnotation::Table(PaperTable {
                shows: drift_core::Shows::Sheet,
                at: *at,
                source,
                rows: rows.iter().map(|t| vec![t.clone(); n]).collect(),
                columns,
                header: *header,
                title: title.clone(),
                text_height: *height,
                openings: drift_core::OpeningsShown::All,
                each: false,
                legend: if source == TableSource::LineTypes {
                    let key = drift_core::LegendKey::LineType;
                    drift_core::LegendSet {
                        order: vec![key(LineType::Hidden), key(LineType::Center)],
                        hidden: vec![key(LineType::ALL[rows.len() % 5])],
                    }
                } else {
                    drift_core::LegendSet::default()
                },
            })
        }
        Made::Symbol {
            kind,
            at,
            angle,
            size,
            port,
        } => SheetAnnotation::Symbol {
            what: match kind {
                0 => PaperSymbol::NorthArrow { size: *size },
                1 => PaperSymbol::ScaleBar {
                    port: d.ports[*port],
                    length: *size,
                },
                2 => PaperSymbol::BreakLine { length: *size },
                _ => PaperSymbol::Block {
                    block: d.block,
                    scale: *size,
                },
            },
            at: *at,
            angle: *angle,
        },
        Made::Region {
            round,
            points,
            radius,
            kind,
            scale,
            color,
            opacity,
            weight,
            outline,
        } => {
            let shape = PaperShape::Polyline {
                points: points.clone(),
                closed: true,
            };
            // (Corners on one line shut nothing in: a circle instead.)
            let shape = if *round || !shape.has_area() {
                PaperShape::Circle {
                    center: points[0],
                    radius: *radius,
                }
            } else {
                shape
            };
            SheetAnnotation::Region {
                shape,
                fill: FillStyle {
                    kind: match kind {
                        0 => FillKind::Solid,
                        1 => FillKind::Paper,
                        _ => FillKind::Hatch(Hatch {
                            scale: *scale,
                            origin: points[1],
                            ..Hatch::new("ANSI37")
                        }),
                    },
                    color: color.map(Rgb),
                    opacity: *opacity,
                    weight: weight.map(|k| LineWeight::CAD[k]),
                },
                outline: outline.map(|k| PaperPen {
                    weight: LineWeight::CAD[k],
                    ..PaperPen::default()
                }),
            }
        }
    }
}

/// What every sheet of a loaded drawing must be: nothing on it names a viewport it doesn't
/// have, a view or an entity that isn't there.
fn settled(doc: &Document) {
    for (_, s) in doc.sheets() {
        for a in s.annotations.values() {
            for p in a.ports() {
                assert!(
                    doc.port_view(s, p).is_some(),
                    "{a:?} names a missing viewport"
                );
            }
            for e in a.entities() {
                assert!(doc.get(e).is_some(), "{a:?} names a missing entity");
            }
            assert!(a.is_valid(), "{a:?}");
        }
    }
}

proptest! {
        /// Any annotations the document accepts save and reload exactly.
    #[test]
    fn whatever_is_put_on_a_sheet_round_trips(
        all in prop::collection::vec(made(), 0..12),
        turned in 0..12usize,
    ) {
        let mut d = drawing();
        d.block = d.doc.add_block(Block {
            name: "Seat".into(),
            ..Block::default()
        });
        for m in &all {
            let a = build(&d, m);
            d.add(a);
        }
        // (In an order of their own, as often as not.)
        let mut s = d.doc.sheet(d.sheet).unwrap().clone();
        let mut order = s.drawing_order();
        let by = turned.min(order.len());
        order.rotate_left(by);
        s.set_drawing_order(order.clone());
        d.doc.set_sheet(d.sheet, s);
        prop_assert_eq!(d.doc.sheet(d.sheet).unwrap().drawing_order(), order);
        round_trip(&d.doc);
        settled(&d.doc);
    }

    /// Whatever numbers a sheet's views are given (some alike, some blank, some none) and
    /// whatever order they are put in, the sheet a document keeps shows no number twice,
    /// and saves and reloads exactly.
    #[test]
    fn whatever_numbers_views_have_round_trip(
        numbers in prop::collection::vec(prop::option::of("[A-C1-3 ]{0,3}"), 3),
        order in Just(vec![0usize, 1, 2]).prop_shuffle(),
        reorder in any::<bool>(),
    ) {
        let mut d = drawing();
        let mut s = d.doc.sheet(d.sheet).unwrap().clone();
        for (p, n) in s.viewports.iter_mut().zip(&numbers) {
            p.number.clone_from(n);
        }
        if reorder {
            s.reorder_views(&order);
        }
        d.doc.set_sheet(d.sheet, s);
        let kept = d.doc.sheet(d.sheet).unwrap();
        let shown = kept.view_numbers();
        let alike: std::collections::BTreeSet<&String> = shown.iter().collect();
        prop_assert_eq!(alike.len(), 3, "{:?} from {:?}", shown, numbers);
        prop_assert!(shown.iter().all(|n| !n.trim().is_empty()));
        round_trip(&d.doc);
        let (back, _) = load(&save(&d.doc, &Metadata::default())).unwrap();
        prop_assert_eq!(back.sheet(d.sheet).unwrap().view_numbers(), shown);
    }

    /// A file with its sheets' records damaged never panics the reader: it is refused, or
    /// it opens as a drawing with nothing dangling that saves and opens again the same.
    #[test]
    fn a_damaged_file_is_refused_or_opens_sound(
        all in prop::collection::vec(made(), 1..6),
        edits in prop::collection::vec((any::<prop::sample::Index>(), 0..6u8, any::<u8>()), 1..6),
    ) {
        let mut d = drawing();
        d.block = d.doc.add_block(Block {
            name: "Seat".into(),
            ..Block::default()
        });
        for m in &all {
            let a = build(&d, m);
            d.add(a);
        }
        let text = save(&d.doc, &Metadata::default());
        // The sheets' lines, damaged a few characters at a time: a digit changed, an id
        // renamed, a character dropped or doubled, a quote or bracket turned.
        let (from, to) = {
            let from = text.find("\"sheets\": [").unwrap();
            (from, from + text[from..].find("\n  ]").unwrap())
        };
        let mut bytes = text.clone().into_bytes();
        for (at, how, with) in edits {
            let i = from + at.index(to - from);
            if !bytes[i].is_ascii() {
                continue;
            }
            match how {
                0 => bytes[i] = b'0' + with % 10,
                1 => bytes[i] = b"era\"[]{},:.-"[usize::from(with) % 12],
                2 => {
                    bytes.remove(i);
                }
                3 => bytes.insert(i, bytes[i]),
                4 if bytes[i].is_ascii_digit() => bytes[i] = b'9',
                _ => bytes[i] = with % 0x60 + 0x20,
            }
        }
        let Ok(damaged) = String::from_utf8(bytes) else {
            return Ok(());
        };
        if let Ok((doc, meta, _)) = load_with_notes(&damaged) {
            settled(&doc);
            let saved = save(&doc, &meta);
            let (again, _, notes) = load_with_notes(&saved)
                .map_err(|e| TestCaseError::fail(format!("saved file doesn't open: {e}")))?;
            // What was repaired on reading is written repaired: it opens clean after.
            prop_assert!(notes.is_empty(), "{:?}", notes);
            prop_assert_eq!(again, doc);
        }
    }
}

/// Opening a drawing leaves its views' Dimensions and Notes switches and its labels as they
/// were saved: reading its annotation scale is not a change of it (#426).
#[test]
fn opening_a_drawing_keeps_its_views_switches_and_labels() {
    let mut doc = Document::new();
    let a = doc.add_point(V(0.0, 0.0));
    let b = doc.add_point(V(1000.0, 0.0));
    let dim = doc
        .add_constraint(Constraint::HorizontalDistance {
            a,
            b,
            value: 1000.0,
        })
        .unwrap();
    doc.set_placement(dim, V(0.0, -8.0)).unwrap();
    let mut style = doc.draft_style();
    style.scale = 50.0;
    doc.set_draft_style(style);
    doc.set_placement(dim, V(0.0, -8.0)).unwrap();
    let crop = Bounds {
        min: V(-100.0, -100.0),
        max: V(1100.0, 100.0),
    };
    // At the annotation scale, switched off by hand; at 1:1, left on (as views made before
    // the switches followed the scale are).
    let mut off = View::new("Plan", crop, 50.0);
    off.dimensions = false;
    off.notes = false;
    let off = doc.add_view(off);
    let on = doc.add_view(View::new("Full size", crop, 1.0));
    let switches = |d: &Document, v| {
        let x = d.view(v).unwrap();
        (x.dimensions, x.notes)
    };
    let (back, _) = load(&save(&doc, &Metadata::default())).unwrap();
    assert_eq!(switches(&back, off), (false, false));
    assert_eq!(switches(&back, on), (true, true));
    assert_eq!(back.placement(dim), Some(V(0.0, -8.0)));
}

/// A placed view's title setup (#805) is kept, nothing of it is written while it is as it
/// always was, and an offset or a rule no title can have is refused.
#[test]
fn a_views_title_setup_round_trips() {
    let mut doc = Document::new();
    let crop = drift_core::Bounds {
        min: V(0.0, 0.0),
        max: V(1000.0, 1000.0),
    };
    let view = doc.add_view(drift_core::View::new("Plan", crop, 10.0));
    let mut sheet = drift_core::Sheet::new("A-101");
    let mut port = drift_core::Viewport::new(view, V(200.0, 150.0));
    port.title = true;
    sheet.viewports = vec![port.clone(), port];
    sheet.viewports[1].caption = drift_core::Caption {
        offset: V(12.5, -4.0),
        text: "Level 0".into(),
        rule: Some(80.0),
        bar: true,
        references: true,
    };
    doc.add_sheet(sheet);
    let text = save(&doc, &Metadata::default());
    let set = r#""title_offset":[12.5,-4.0],"title_text":"Level 0","title_rule":80.0,"title_bar":true,"title_references":true"#;
    assert_eq!(text.matches(set).count(), 1, "{text}");
    assert_eq!(
        text.matches("title_").count() - text.matches("title_block").count(),
        5
    );
    let (back, _) = load(&text).unwrap();
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), text);
    for (from, to) in [
        ("[12.5,-4.0]", "[1e999,0.0]"),
        ("[12.5,-4.0]", "[1e9,0.0]"),
        ("\"title_rule\":80.0", "\"title_rule\":0.0"),
        ("\"title_rule\":80.0", "\"title_rule\":5000.0"),
    ] {
        assert_eq!(text.matches(from).count(), 1);
        assert!(load(&text.replace(from, to)).is_err(), "{to}");
    }
}

/// The drawing's named styles and what follows them (#805) are kept; a style that isn't in the
/// file is let go of, and what followed it looks as it did.
#[test]
fn a_named_style_round_trips_and_a_dangling_name_is_dropped() {
    use drift_core::{AnnotationRef, NamedStyle};
    let mut doc = Document::new();
    let [a, b] = [V(0.0, 0.0), V(1000.0, 0.0)].map(|p| doc.add_point(p));
    doc.add_line(a, b).unwrap();
    let c = Constraint::Distance {
        a,
        b,
        value: 1000.0,
    };
    let dim = AnnotationRef::Dimension(doc.add_constraint(c).unwrap());
    let crop = drift_core::Bounds {
        min: V(-100.0, -500.0),
        max: V(1100.0, 500.0),
    };
    let view = doc.add_view(drift_core::View::new("Plan", crop, 10.0));
    let mut sheet = drift_core::Sheet::new("A-101");
    sheet.viewports = vec![drift_core::Viewport::new(view, V(200.0, 150.0))];
    let sheet = doc.add_sheet(sheet);
    let port = doc.tie_viewport(sheet, 0).unwrap();
    let look = StyleOverride {
        arrow: Some(drift_core::ArrowStyle::Tick),
        color: Some(None),
        ..Default::default()
    };
    let dims = NamedStyle {
        name: "Door sizes".into(),
        look,
        note: None,
    };
    let notes = NamedStyle {
        name: "Door sizes".into(),
        look: StyleOverride::default(),
        note: Some(NoteStyle {
            align: drift_core::TextAlign::Right,
            frame: NoteFrame::Box,
            italic: true,
            height: Some(3.5),
            ..Default::default()
        }),
    };
    let dims = doc.add_named_style(dims).unwrap();
    let notes = doc.add_named_style(notes).unwrap();
    let followed = StyleOverride {
        named: Some(dims),
        ..look
    };
    doc.set_style_override(dim, followed);
    let mut on = SheetAnnotation::dimension(port, c, None);
    on.set_look(followed);
    let on = doc.add_sheet_annotation(sheet, on).unwrap();
    let mut text = SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: "Oak".into(),
        at: V(50.0, 50.0),
        leaders: Vec::new(),
        style: doc.named_style(notes).unwrap().note.clone().unwrap(),
        look: StyleOverride::default(),
    };
    // (With no other setting over the drafting style: the name alone is kept.)
    text.set_look(StyleOverride {
        named: Some(notes),
        ..Default::default()
    });
    let text = doc.add_sheet_annotation(sheet, text).unwrap();
    let saved = save(&doc, &Metadata::default());
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), saved);
    assert_eq!(back.named_style_uses(dims), 2);
    assert_eq!(back.named_style_uses(notes), 1);
    // Its ids aren't handed out again.
    let mut more = back.clone();
    let new = more.add_sheet(drift_core::Sheet::new("A-102"));
    assert!(new.0 > dims.0.max(notes.0));
    // Without the list: every item as it looked, following nothing.
    let list = saved
        .lines()
        .position(|l| l.contains("\"named_styles\""))
        .expect("the list");
    let without: String = saved
        .lines()
        .enumerate()
        // (The list's own line, its two records and its end.)
        .filter(|(k, _)| !(list..list + 4).contains(k))
        .map(|(_, l)| format!("{l}\n"))
        .collect();
    let (bare, _) = load(&without).expect("a file whose styles are gone");
    assert!(bare.named_styles().is_empty());
    assert_eq!(bare.style_override(dim), look);
    let kept = |id| bare.sheet_annotation(sheet, id).unwrap().clone();
    assert_eq!(kept(on).look(), look);
    assert!(kept(text).look().is_empty());
    assert!(!save(&bare, &Metadata::default()).contains("named"));
    // One of the wrong kind, or spelled as no style is, likewise.
    for to in [format!("\"named\":\"{notes}\""), "\"named\":\"zz\"".into()] {
        let text = saved.replace(&format!("\"named\":\"{dims}\""), &to);
        let (odd, _) = load(&text).unwrap();
        assert_eq!(odd.style_override(dim), look, "{to}");
    }
    // Two of one name, for the same things: the second gets one of its own.
    let twice = saved.replacen("\"note\":{", "\"notes\":{", 1);
    let (twice, _) = load(&twice).unwrap();
    let names: Vec<_> = twice
        .named_styles()
        .values()
        .map(|s| s.name.clone())
        .collect();
    assert_eq!(names, ["Door sizes", "Door sizes 2"]);
}

/// How a dimension writes its value (#805) is kept, on its own and in a named style; what no
/// value can be written in is passed over.
#[test]
fn a_dimensions_units_round_trip() {
    use drift_core::{AngleFormat, AnnotationRef, LengthFormat, NamedStyle};
    let mut doc = Document::new();
    let [a, b] = [V(0.0, 0.0), V(1000.0, 0.0)].map(|p| doc.add_point(p));
    doc.add_line(a, b).unwrap();
    let c = Constraint::Distance {
        a,
        b,
        value: 1000.0,
    };
    let dim = AnnotationRef::Dimension(doc.add_constraint(c).unwrap());
    let look = StyleOverride {
        unit: Some(LengthFormat::Metre),
        decimals: Some(3),
        round: Some(12.7),
        angles: Some(AngleFormat::Dms),
        ..Default::default()
    };
    let style = NamedStyle {
        name: "Levels".into(),
        look,
        note: None,
    };
    doc.add_named_style(style).unwrap();
    doc.set_style_override(dim, look);
    let saved = save(&doc, &Metadata::default());
    let set = r#""unit":"m","decimals":3,"round":12.7,"angles":"dms""#;
    assert_eq!(saved.matches(set).count(), 2, "{saved}");
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), saved);
    let odd = saved.replace(
        set,
        r#""unit":"cubit","decimals":300,"round":-1.0,"angles":"grad""#,
    );
    let (odd, _) = load(&odd).unwrap();
    let want = StyleOverride {
        decimals: Some(drift_core::MOST_DECIMALS),
        ..Default::default()
    };
    assert_eq!(odd.style_override(dim), want);
    assert!(load(&save(&odd, &Metadata::default())).is_ok());
}

/// How a view has layers look, and what it leaves out (#805), are kept; nothing is written of
/// them as they always were, and a look for a layer that isn't there is let go of.
#[test]
fn a_views_layer_looks_round_trip() {
    use drift_core::{LayerLook, LineType, LineWeight, Rgb};
    let mut doc = Document::new();
    let layer = doc.add_layer(drift_core::Layer::new("Walls"));
    let crop = drift_core::Bounds {
        min: V(0.0, 0.0),
        max: V(1000.0, 1000.0),
    };
    let plain = doc.add_view(drift_core::View::new("Plan", crop, 10.0));
    let bare = save(&doc, &Metadata::default());
    for field in ["layer_looks", "fills", "texts"] {
        assert!(!bare.contains(&format!("\"{field}\":")), "{field}");
    }
    let mut view = doc.view(plain).unwrap().clone();
    let look = LayerLook {
        color: Some(Rgb([0, 150, 0])),
        weight: Some(LineWeight(70)),
        line_type: Some(LineType::Dashed),
        halftone: true,
    };
    view.layer_looks.insert(layer, look);
    (view.fills, view.texts) = (false, false);
    doc.set_view(plain, view);
    let saved = save(&doc, &Metadata::default());
    let set = format!(
        r##""layer_looks":[{{"layer":"{layer}","color":"#009600","weight":0.7,"linetype":"dashed","halftone":true}}],"fills":false,"texts":false"##
    );
    assert_eq!(saved.matches(&set).count(), 1, "{saved}");
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), saved);
    // Of a layer that isn't there, or that sets nothing: none.
    let record = format!(
        r##"{{"layer":"{layer}","color":"#009600","weight":0.7,"linetype":"dashed","halftone":true}}"##
    );
    for to in [
        r##"{"layer":"l999","halftone":true}"##.to_owned(),
        format!(r##"{{"layer":"{layer}"}}"##),
        format!(r##"{{"layer":"{layer}","linetype":"none"}}"##),
    ] {
        let (odd, _) = load(&saved.replace(&record, &to)).unwrap();
        assert!(odd.view(plain).unwrap().layer_looks.is_empty(), "{to}");
    }
    // A colour or a weight no layer has is refused, as a layer's is.
    for (from, to) in [
        ("#009600", "green"),
        (
            "\"weight\":0.7,\"linetype\"",
            "\"weight\":-1.0,\"linetype\"",
        ),
    ] {
        assert_eq!(saved.matches(from).count(), 1);
        assert!(load(&saved.replace(from, to)).is_err(), "{to}");
    }
}

/// A placement's own crop and scale (#805) is kept, nothing is written for one without, and
/// one made for another view (an older Drift having put this one there) is let go of.
#[test]
fn a_placements_own_crop_round_trips() {
    use drift_core::{Framing, View, Viewport};
    let mut doc = Document::new();
    let crop = drift_core::Bounds {
        min: V(0.0, 0.0),
        max: V(1000.0, 1000.0),
    };
    let plan = doc.add_view(View::new("Plan", crop, 10.0));
    let other = doc.add_view(View::new("Other", crop, 10.0));
    let mut sheet = drift_core::Sheet::new("A-101");
    for x in [100.0, 250.0] {
        sheet.viewports.push(Viewport::new(plan, V(x, 150.0)));
    }
    let id = doc.add_sheet(sheet);
    assert!(!save(&doc, &Metadata::default()).contains("framing"));
    let framing = Framing {
        scale: 5.0,
        center: V(250.0, 300.0),
        size: V(400.0, 200.0),
        dimensions: true,
        notes: false,
    };
    let mut sheet = doc.sheet(id).unwrap().clone();
    sheet.viewports[1].framing = Some(framing);
    doc.set_sheet(id, sheet);
    let saved = save(&doc, &Metadata::default());
    let record = format!(
        r#""framing":{{"view":"{plan}","scale":5.0,"center":[250.0,300.0],"size":[400.0,200.0],"dimensions":true,"notes":false}}"#
    );
    assert_eq!(saved.matches(&record).count(), 1, "{saved}");
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), saved);
    let framings = |text: &str| -> Vec<Option<Framing>> {
        let (doc, _) = load(text).unwrap();
        let (_, sheet) = doc.sheets().next().unwrap();
        sheet.viewports.iter().map(|p| p.framing).collect()
    };
    assert_eq!(framings(&saved), [None, Some(framing)]);
    let theirs = record.replace(&plan.to_string(), &other.to_string());
    assert_eq!(framings(&saved.replace(&record, &theirs)), [None, None]);
    for (from, to) in [
        (r#""scale":5.0"#, r#""scale":0.0"#),
        ("[400.0,200.0]", "[400.0,-1.0]"),
    ] {
        let odd = record.replace(from, to);
        assert_ne!(odd, record);
        assert!(load(&saved.replace(&record, &odd)).is_err(), "{to}");
    }
}

/// What is locked and grouped on a sheet (#805) is kept, nothing is written where nothing is,
/// and what names nothing on the sheet is let go of without a word.
#[test]
fn locks_and_groups_round_trip_and_forget_what_is_gone() {
    use drift_core::{Sheet, SheetItem, View, Viewport};
    let mut doc = Document::new();
    let crop = drift_core::Bounds {
        min: V(0.0, 0.0),
        max: V(1000.0, 1000.0),
    };
    let plan = doc.add_view(View::new("Plan", crop, 10.0));
    let mut sheet = Sheet::new("A-101");
    sheet.viewports.push(Viewport::new(plan, V(200.0, 150.0)));
    let id = doc.add_sheet(sheet);
    let port = doc.tie_viewport(id, 0).unwrap();
    let notes = [30.0, 60.0].map(|x| {
        let note = SheetAnnotation::note("NOTE", V(x, 40.0));
        doc.add_sheet_annotation(id, note).unwrap()
    });
    let bare = save(&doc, &Metadata::default());
    assert!(!bare.contains("\"locked\"") && !bare.contains("\"groups\":[["));
    let (view, one, two) = (
        SheetItem::View(port),
        SheetItem::Annotation(notes[0]),
        SheetItem::Annotation(notes[1]),
    );
    let mut sheet = doc.sheet(id).unwrap().clone();
    sheet.locked.insert(two);
    sheet.group([view, one].into());
    doc.set_sheet(id, sheet);
    let saved = save(&doc, &Metadata::default());
    let locked = format!(r#""locked":["{}"]"#, notes[1]);
    let groups = format!(r#""groups":[["{port}","{}"]]"#, notes[0]);
    assert_eq!(
        saved.matches(&format!("{locked},{groups}")).count(),
        1,
        "{saved}"
    );
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), saved);
    let read = |locked_as: &str, groups_as: &str| {
        let text = saved
            .replace(&locked, locked_as)
            .replace(&groups, groups_as);
        let (doc, _) = load(&text).unwrap();
        let sheet = doc.sheet(id).unwrap();
        (sheet.locked.clone(), sheet.groups.clone())
    };
    // Gone from the sheet, of another kind, not an id at all, or named twice.
    let (l, g) = read(r#""locked":["a999","r998","e1","","a"]"#, &groups);
    assert!(l.is_empty());
    assert_eq!(g, [[view, one].into()]);
    let odd = format!(
        r#""groups":[["{port}","a999"],["{port}","{0}","{0}"],["{0}","{1}"],[]]"#,
        notes[0], notes[1]
    );
    let (l, g) = read(&locked, &odd);
    assert_eq!(l, [two].into());
    assert_eq!(g, [[view, one].into()]);
}

/// Openings' marks, a view that shows them and a schedule of doors one by one (#805) are
/// kept, and nothing is written where they are as they start; a mark no opening can have is
/// let go of, and one two of them have is kept.
#[test]
fn opening_marks_and_schedules_round_trip() {
    use drift_core::{LayerId, Opening, OpeningsShown, Path, View, Viewport, Wall};
    let mut doc = Document::new();
    let (a, b) = (doc.add_point(V(0.0, 0.0)), doc.add_point(V(9000.0, 0.0)));
    let line = doc.add_line(a, b).unwrap();
    let path = Path {
        curves: vec![line],
        closed: false,
    };
    let path = doc.add_path(path).unwrap();
    let wall = doc
        .add_wall(Wall::new(path, 150.0, LayerId::DEFAULT))
        .unwrap();
    let ids = [0, 1].map(|_| doc.add_opening(Opening::new(wall, 0, 900.0)).unwrap());
    let crop = drift_core::Bounds {
        min: V(0.0, -1000.0),
        max: V(9000.0, 1000.0),
    };
    let plan = doc.add_view(View::new("Plan", crop, 50.0));
    let mut sheet = drift_core::Sheet::new("A-101");
    sheet.viewports.push(Viewport::new(plan, V(200.0, 150.0)));
    let sheet = doc.add_sheet(sheet);
    let mut t = PaperTable::new(TableSource::Openings, V(30.0, 280.0));
    let id = doc
        .add_sheet_annotation(sheet, SheetAnnotation::Table(t.clone()))
        .unwrap();
    let plain = save(&doc, &Metadata::default());
    for field in ["\"opening_marks\"", "\"only\"", "\"each\""] {
        assert!(!plain.contains(field), "{field}");
    }
    assert!(plain.contains(r#""mark":"O01""#) && plain.contains(r#""mark":"O02""#));
    let mut view = doc.view(plan).unwrap().clone();
    view.opening_marks = true;
    doc.set_view(plan, view);
    t.show_openings(OpeningsShown::Doors);
    t.each = true;
    doc.set_sheet_annotation(sheet, id, SheetAnnotation::Table(t))
        .unwrap();
    let saved = save(&doc, &Metadata::default());
    assert!(saved.contains(r#""opening_marks":true"#));
    assert!(saved.contains(r#""only":"doors","each":true"#), "{saved}");
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), saved);
    let marks = |text: &str| {
        let (doc, _, notes) = load_with_notes(text).unwrap();
        let marks = ids.map(|o| doc.opening(o).unwrap().mark.clone());
        (marks, notes.len())
    };
    let first = r#""mark":"O01""#;
    let twice = saved.replace(first, r#""mark":"O02""#);
    let o2 = Some("O02".to_owned());
    assert_eq!(marks(&twice), ([o2.clone(), o2.clone()], 0));
    for bad in ["  ", "a mark that is far too long"] {
        let odd = saved.replace(first, &format!(r#""mark":"{bad}""#));
        assert_eq!(marks(&odd), ([None, o2.clone()], 1));
    }
    // Of a newer Drift's: it lists them all.
    let newer = saved.replace(r#""only":"doors""#, r#""only":"skylights""#);
    let (doc, _) = load(&newer).unwrap();
    let Some(SheetAnnotation::Table(t)) = doc.sheet_annotation(sheet, id) else {
        panic!("the table");
    };
    assert_eq!((t.openings, t.each), (OpeningsShown::All, true));
}

/// How a placement prints (#805) is kept, nothing is written for one that prints as its sheet,
/// and colours no sheet has are refused.
#[test]
fn a_placements_plot_style_round_trips() {
    use drift_core::{SheetColours, View, Viewport};
    let mut doc = Document::new();
    let crop = drift_core::Bounds {
        min: V(0.0, 0.0),
        max: V(1000.0, 1000.0),
    };
    let plan = doc.add_view(View::new("Plan", crop, 10.0));
    let mut sheet = drift_core::Sheet::new("A-101");
    for x in [100.0, 250.0] {
        sheet.viewports.push(Viewport::new(plan, V(x, 150.0)));
    }
    let id = doc.add_sheet(sheet);
    let plain = save(&doc, &Metadata::default());
    for field in ["colours", "halftone", "clear"] {
        assert!(!plain.contains(&format!("\"{field}\":")), "{field}");
    }
    for (colours, key) in SheetColours::ALL
        .into_iter()
        .zip(["colour", "greyscale", "mono"])
    {
        let mut placed = doc.placed_views(doc.sheet(id).unwrap()).remove(1);
        (placed.colours, placed.halftone, placed.clear) = (Some(colours), true, true);
        doc.set_placed_view(id, 1, &placed);
        assert_eq!(doc.sheet(id).unwrap().viewports[0].colours, None);
        let saved = save(&doc, &Metadata::default());
        let record = format!(r#""colours":"{key}","halftone":true,"clear":true"#);
        assert_eq!(saved.matches(&record).count(), 1, "{saved}");
        let (back, _) = load(&saved).unwrap();
        assert_eq!(back, doc);
        assert_eq!(save(&back, &Metadata::default()), saved);
        let odd = saved.replace(&record, r#""colours":"sepia""#);
        assert!(load(&odd).is_err());
    }
}

/// A sheet left out of what is exported, and what sheets' files are called (#805), are kept,
/// and nothing is written for a drawing that says neither.
#[test]
fn a_sheet_left_out_of_export_round_trips() {
    let mut doc = Document::new();
    let ids = ["Plan", "Draft"].map(|n| doc.add_sheet(drift_core::Sheet::new(n)));
    let plain = save(&doc, &Metadata::default());
    assert!(!plain.contains("exported") && !plain.contains("file_names"));
    let mut sheet = doc.sheet(ids[1]).unwrap().clone();
    sheet.exported = false;
    doc.set_sheet(ids[1], sheet);
    let mut project = doc.project().clone();
    project.file_names = "{project_number}-{number}".into();
    doc.set_project(project);
    let saved = save(&doc, &Metadata::default());
    assert_eq!(saved.matches(r#""exported":false"#).count(), 1, "{saved}");
    assert!(saved.contains(r#""file_names":"{project_number}-{number}""#));
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back, doc);
    // (Drawings are compared without their projects.)
    assert_eq!(back.project(), doc.project());
    let out: Vec<bool> = back.sheets().map(|(_, s)| s.exported).collect();
    assert_eq!(out, [true, false]);
    assert_eq!(save(&back, &Metadata::default()), saved);
}

/// [`drawing`] with a wall that has a door in it, a copy of a block and a fill, and what
/// there is to point at of each: the host, and where the leader goes.
fn hosted() -> (Drawing, Vec<(TagHost, Anchor)>) {
    let mut d = drawing();
    let doc = &mut d.doc;
    let ends = [V(0.0, -300.0), V(4000.0, -300.0)].map(|p| doc.add_point(p));
    let line = doc.add_line(ends[0], ends[1]).unwrap();
    let path = drift_core::Path {
        curves: vec![line],
        closed: false,
    };
    let path = doc.add_path(path).unwrap();
    let layer = drift_core::LayerId::DEFAULT;
    let wall = doc.add_wall(drift_core::Wall::new(path, 100.0, layer));
    let wall = wall.unwrap();
    let door = drift_core::Opening::new(wall, 0, 900.0);
    let door = doc.add_opening(door).unwrap();
    drift_geom::walls::regenerate(doc);
    let block = doc.add_block(Block {
        name: "Chair".into(),
        ..Block::default()
    });
    let copy = drift_core::Instance::new(block, V(3000.0, 2000.0));
    let copy = doc.add_instance(copy).unwrap();
    let fill = drift_core::Fill::new(d.lines.clone(), V(3000.0, 200.0), FillKind::Solid);
    let fill = doc.add_fill(fill);
    let on = vec![
        (TagHost::Opening(door), Anchor::Free(V(2000.0, -300.0))),
        (
            TagHost::Wall(wall),
            Anchor::Curve {
                curve: line,
                t: 0.25,
            },
        ),
        (TagHost::Copy(copy), Anchor::Free(V(3010.0, 2000.0))),
        (TagHost::Fill(fill), Anchor::Free(V(3000.0, 200.0))),
    ];
    (d, on)
}

fn tag(d: &Drawing, text: &str, on: &[(TagHost, Anchor)]) -> SheetAnnotation {
    let mut a = SheetAnnotation::note(text, V(50.0, 50.0));
    if let SheetAnnotation::Note { leaders, .. } = &mut a {
        leaders.extend(on.iter().map(|(host, to)| SheetLeader {
            host: Some(*host),
            ..SheetLeader::through(d.ports[0], *to)
        }));
    }
    a
}

fn leaders_of(doc: &Document, sheet: SheetId, id: SheetAnnotationId) -> Option<Vec<SheetLeader>> {
    match doc.sheet_annotation(sheet, id)? {
        SheetAnnotation::Note { leaders, .. } => Some(leaders.clone()),
        _ => None,
    }
}

#[test]
fn a_leaders_host_round_trips() {
    let (mut d, on) = hosted();
    let plain = save(&d.doc, &Metadata::default());
    assert!(!plain.contains("\"host"));
    let a = tag(&d, "{mark} {thickness} {type} {area}", &on);
    d.doc.begin();
    let id = d.add(a);
    d.doc.commit("Note");
    let saved = save(&d.doc, &Metadata::default());
    let named = |h: TagHost| saved.matches(&format!("\"host\":\"{h}\"")).count();
    assert!(on.iter().all(|(h, _)| named(*h) == 1), "{saved}");
    // (The spot again, beside those on one.)
    assert_eq!(saved.matches("\"host_at\"").count(), 3);
    let (back, _, notes) = load_with_notes(&saved).unwrap();
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(back, d.doc);
    let read = leaders_of(&back, d.sheet, id).unwrap();
    let hosts: Vec<_> = read.iter().filter_map(|l| l.host).collect();
    assert_eq!(saved.matches("\"host_spot\"").count(), 2);
    assert_eq!(hosts, on.iter().map(|(h, _)| *h).collect::<Vec<_>>());
    assert_eq!(save(&back, &Metadata::default()), saved);
}

/// A build that doesn't know hosts carries both fields along: when it points the leader at
/// another spot or thing, or takes away what it was on, what they say no longer holds.
#[test]
fn a_leader_an_older_build_re_attached_lets_go_of_its_host() {
    let (mut d, on) = hosted();
    let a = tag(&d, "Oak {mark}", &on[..1]);
    d.doc.begin();
    let id = d.add(a);
    let lone = d.add(tag(&d, "{type}", &on[2..3]));
    d.doc.commit("Notes");
    let saved = save(&d.doc, &Metadata::default());
    let host = |text: &str, id| {
        let (doc, _) = load(text).unwrap();
        leaders_of(&doc, d.sheet, id).map(|l| l[0].host)
    };
    assert_eq!(host(&saved, id), Some(Some(on[0].0)));
    let spot = r#""to":{"at":[2000.0,-300.0]}"#;
    assert_eq!(saved.matches(spot).count(), 1, "{saved}");
    let moved = saved.replace(spot, r#""to":{"at":[900.0,900.0]}"#);
    assert_eq!(host(&moved, id), Some(None));
    // From geometry to a spot: there was no second field.
    let one = r#","host_at":[2000.0,-300.0]"#;
    assert_eq!(host(&saved.replace(one, ""), id), Some(None));
    // Onto other geometry: what that belongs to.
    let line = format!(r#""to":{{"curve":"{}","t":0.5}}"#, d.lines[0]);
    assert_eq!(host(&saved.replace(spot, &line), id), Some(None));
    let TagHost::Wall(wall) = on[1].0 else {
        panic!("the wall");
    };
    let centre = d.doc.path(d.doc.wall(wall).unwrap().centre).unwrap().curves[0];
    let line = format!(r#""to":{{"curve":"{centre}","t":0.5}}"#);
    assert_eq!(host(&saved.replace(spot, &line), id), Some(Some(on[1].0)));
    // The chair moved there: its tag follows it here, and nothing need be said.
    let was = r#""at":[3000.0,2000.0]"#;
    assert_eq!(saved.matches(was).count(), 1, "{saved}");
    let (doc, _, notes) = load_with_notes(&saved.replace(was, r#""at":[1000.0,2000.0]"#)).unwrap();
    let l = leaders_of(&doc, d.sheet, lone).unwrap()[0];
    assert_eq!(l.leader.to, Anchor::Free(V(1010.0, 2000.0)));
    assert_eq!(notes, Vec::<String>::new());
    // The door deleted there: a note with words of its own stays, and that is said too.
    let (doc, _, notes) =
        load_with_notes(&saved.replace(r#""host":"o"#, r#""host":"o99"#)).unwrap();
    assert_eq!(leaders_of(&doc, d.sheet, id), Some(vec![]));
    assert_eq!(notes.len(), 1, "{notes:?}");
    // The chair deleted there: its tag goes, and that is said.
    let TagHost::Copy(copy) = on[2].0 else {
        panic!("the copy");
    };
    let gone = saved.replace(&format!(r#""host":"{copy}""#), r#""host":"i999""#);
    let (doc, _, notes) = load_with_notes(&gone).unwrap();
    assert!(leaders_of(&doc, d.sheet, lone).is_none());
    assert_eq!(notes.len(), 1, "{notes:?}");
}

#[test]
fn a_host_of_a_newer_kind_is_kept() {
    let (mut d, on) = hosted();
    let a = tag(&d, "Oak {mark}", &on[2..3]);
    let id = d.add(a);
    let saved = save(&d.doc, &Metadata::default());
    let newer = saved.replace(&format!("\"host\":\"{}\"", on[2].0), "\"host\":\"m3\"");
    assert_ne!(newer, saved);
    let (doc, meta) = load(&newer).unwrap();
    assert_eq!(leaders_of(&doc, d.sheet, id).unwrap()[0].host, None);
    assert!(save(&doc, &meta).contains("\"host\":\"m3\""));
}

fn custom(name: &str, value: &str) -> drift_core::CustomField {
    drift_core::CustomField {
        name: name.into(),
        value: value.into(),
    }
}

/// Sheets A-1 to A-3 in groups with values of their own, and the drawing's fields.
fn sheet_set() -> Document {
    let mut doc = Document::new();
    let mut project = doc.project().clone();
    project.custom = vec![custom("Phase", "2"), custom("Fire rating", "")];
    doc.set_project(project);
    for (number, name, group, phase) in [
        ("A-1", "Ground floor", "Plans", "3"),
        ("A-2", "First floor", "Plans", ""),
        ("A-3", "Stair", "Details", "4"),
        ("A-4", "Notes", "", ""),
    ] {
        let mut s = Sheet::new(name);
        s.fields.number = number.into();
        s.set_group = group.into();
        if !phase.is_empty() {
            s.custom.insert("Phase".into(), phase.into());
        }
        doc.add_sheet(s);
    }
    doc
}

/// Each sheet's number, group and phase.
fn sets(doc: &Document) -> Vec<(String, String, Option<String>)> {
    let of = |s: &Sheet| {
        let phase = s.custom.get("Phase").cloned();
        (s.fields.number.clone(), s.set_group.clone(), phase)
    };
    doc.sheets().map(|(_, s)| of(s)).collect()
}

#[test]
fn custom_fields_and_groups_round_trip() {
    let (_, plain) = tied();
    assert!(!plain.contains("\"sheet_fields\"") && !plain.contains("\"set\""));
    let doc = sheet_set();
    let saved = save(&doc, &Metadata::default());
    // (Its fields are no part of the project: there is none here.)
    assert!(!saved.contains("\"project\""), "{saved}");
    let set = r#""set":{"sheet":["A-1","Ground floor"],"group":"Plans","custom":{"Phase":"3"}}"#;
    assert_eq!(saved.matches(set).count(), 1, "{saved}");
    let (back, _, notes) = load_with_notes(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(back.project(), doc.project());
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(save(&back, &Metadata::default()), saved);
    // A build that doesn't know them gave the drawing a project: they are there still.
    let project = r#""project":{"name":"House"},"sheet_fields""#;
    let named = saved.replacen("\"sheet_fields\"", project, 1);
    let (back, _) = load(&named).unwrap();
    assert_eq!(back.project().name, "House");
    assert_eq!(back.project().custom, doc.project().custom);
}

/// 2.0.7 moves what sheets hold between their ids and leaves what it doesn't know with the id:
/// each group and value goes back to its sheet, and the next save is right.
#[test]
fn a_reorder_by_an_older_build_keeps_each_sheets_group_and_values() {
    let doc = sheet_set();
    let want = sets(&doc);
    let saved = save(&doc, &Metadata::default());
    // The third moved to the front there: 1 2 3 4 are 3 1 2 4.
    let head = |number: &str, name: &str| {
        let f = format!(r#""fields":{{"number":"{number}"}}"#);
        (format!(r#""name":"{name}","paper""#), f)
    };
    let was = [
        head("A-1", "Ground floor"),
        head("A-2", "First floor"),
        head("A-3", "Stair"),
    ];
    let mut text = saved.clone();
    for (k, (name, number)) in was.iter().enumerate() {
        assert_eq!(
            (text.matches(name).count(), text.matches(number).count()),
            (1, 1),
            "{text}"
        );
        text = text
            .replace(name, &format!("<name{k}>"))
            .replace(number, &format!("<number{k}>"));
    }
    for (k, from) in [2, 0, 1].into_iter().enumerate() {
        let (name, number) = &was[from];
        text = text
            .replace(&format!("<name{k}>"), name)
            .replace(&format!("<number{k}>"), number);
    }
    let (back, meta, notes) = load_with_notes(&text).unwrap();
    let at = [2, 0, 1, 3].map(|k: usize| want[k].clone());
    assert_eq!(sets(&back), at);
    assert_eq!(notes, Vec::<String>::new());
    assert!(!meta.carried.any(), "nothing of a newer Drift's");
    let again = save(&back, &meta);
    let (back, meta) = load(&again).unwrap();
    assert_eq!(sets(&back), at);
    assert_eq!(save(&back, &meta), again);
}

/// The same of the title block masters they follow, which are looked for by it.
#[test]
fn a_reorder_by_an_older_build_keeps_each_sheets_master() {
    let mut doc = sheet_set();
    let ids: Vec<_> = doc.sheets().map(|(id, _)| id).collect();
    for (k, block) in [drift_core::TitleBlock::Iso, drift_core::TitleBlock::Ansi]
        .into_iter()
        .enumerate()
    {
        let mut from = Sheet::new("");
        from.set_title_block(block);
        let master = drift_core::SheetMaster::of(format!("Master {k}"), &from);
        let master = doc.add_sheet_master(master).unwrap();
        let mut s = doc.sheet(ids[k]).unwrap().clone();
        s.master = Some(master);
        doc.set_sheet(ids[k], s);
    }
    let saved = save(&doc, &Metadata::default());
    // All two sheets hold changes places there, but for what 2.0.7 doesn't know.
    let mut file: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let sheets = file["sheets"].as_array_mut().unwrap();
    sheets.swap(0, 1);
    let kept = [0, 1].map(|k: usize| (sheets[k]["id"].take(), sheets[k]["set"].take()));
    for (k, (id, set)) in kept.into_iter().rev().enumerate() {
        (sheets[k]["id"], sheets[k]["set"]) = (id, set);
    }
    let (back, meta, notes) = load_with_notes(&file.to_string()).unwrap();
    assert_eq!(notes, Vec::<String>::new());
    for (id, from) in [(ids[0], ids[1]), (ids[1], ids[0])] {
        let (now, was) = (back.sheet(id).unwrap(), doc.sheet(from).unwrap());
        assert_eq!((&now.name, now.master), (&was.name, was.master));
        assert_eq!(now.title_block, was.title_block);
    }
    let again = save(&back, &meta);
    let (twice, meta) = load(&again).unwrap();
    assert!(twice == back && save(&twice, &meta) == again);
}

#[test]
fn a_sheet_renamed_by_an_older_build_keeps_its_group_and_values() {
    let doc = sheet_set();
    let saved = save(&doc, &Metadata::default());
    let name = r#""name":"Ground floor","paper""#;
    let text = saved.replace(name, r#""name":"Level 0","paper""#);
    assert_ne!(text, saved);
    let (back, _) = load(&text).unwrap();
    assert_eq!(sets(&back), sets(&doc));
    // (And one given the name another had, where that one is still.)
    let text = saved.replace(name, r#""name":"First floor","paper""#);
    assert_eq!(sets(&load(&text).unwrap().0), sets(&doc));
}

/// What a 2.0.7 build leaves: sheets of these numbers and names, in the places of
/// [`sheet_set`]'s, each place with the `set` it had. Read here as (number, group, phase).
fn read_after(sheets: &[(&str, &str, usize)], from: &Document) -> Vec<(String, String, String)> {
    let saved = save(from, &Metadata::default());
    let mut file: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let was = file["sheets"].as_array().unwrap().clone();
    let now = sheets.iter().map(|(number, name, place)| {
        let mut s = was[*place].clone();
        s["name"] = (*name).into();
        s["fields"]["number"] = (*number).into();
        s
    });
    file["sheets"] = now.collect();
    let (doc, _) = load(&file.to_string()).unwrap();
    sets(&doc)
        .into_iter()
        .map(|(n, g, p)| (n, g, p.unwrap_or_default()))
        .collect()
}

#[test]
fn sheets_moved_and_changed_by_an_older_build_find_their_groups_again() {
    let doc = sheet_set();
    let check = |doc: &Document, now: &[(&str, &str, usize)], want: &[(&str, &str, &str)]| {
        let want: Vec<_> = want
            .iter()
            .map(|(n, g, p)| ((*n).to_owned(), (*g).to_owned(), (*p).to_owned()))
            .collect();
        assert_eq!(read_after(now, doc), want, "{now:?}");
    };
    // The third moved to the front, and all renumbered to match.
    check(
        &doc,
        &[
            ("A-1", "Stair", 0),
            ("A-2", "Ground floor", 1),
            ("A-3", "First floor", 2),
            ("A-4", "Notes", 3),
        ],
        &[
            ("A-1", "Details", "4"),
            ("A-2", "Plans", "3"),
            ("A-3", "Plans", ""),
            ("A-4", "", ""),
        ],
    );
    // Moved to the front and then deleted (with what that place had, the ground floor\'s); and
    // moved there and given another name.
    check(
        &doc,
        &[
            ("A-1", "Ground floor", 1),
            ("A-2", "First floor", 2),
            ("A-4", "Notes", 3),
        ],
        &[("A-1", "", ""), ("A-2", "Plans", ""), ("A-4", "", "")],
    );
    check(
        &doc,
        &[
            ("A-3", "Stairs", 0),
            ("A-1", "Ground floor", 1),
            ("A-2", "First floor", 2),
        ],
        &[
            ("A-3", "Details", "4"),
            ("A-1", "Plans", "3"),
            ("A-2", "Plans", ""),
        ],
    );
    // Given another number and another name where it is.
    check(
        &doc,
        &[("B-1", "Level 0", 0), ("A-2", "First floor", 1)],
        &[("B-1", "Plans", "3"), ("A-2", "Plans", "")],
    );
    // Of one name: renumbered where they are to make room, and moved.
    let mut alike = Document::new();
    let mut project = alike.project().clone();
    project.custom = vec![custom("Phase", "")];
    alike.set_project(project);
    for number in ["1", "2", "3"] {
        let mut s = Sheet::new("Details");
        s.fields.number = number.into();
        s.custom.insert("Phase".into(), number.into());
        alike.add_sheet(s);
    }
    check(
        &alike,
        &[
            ("1", "Details", 0),
            ("3", "Details", 1),
            ("4", "Details", 2),
        ],
        &[("1", "", "1"), ("3", "", "2"), ("4", "", "3")],
    );
    check(
        &alike,
        &[
            ("3", "Details", 0),
            ("1", "Details", 1),
            ("2", "Details", 2),
        ],
        &[("3", "", "3"), ("1", "", "1"), ("2", "", "2")],
    );
}

/// Two views following one template that leaves out layer `Walls` and the fills, and has layer
/// `Notes` in halftone; a second one that sets that all layers show.
fn templated() -> (Document, [drift_core::ViewId; 2], [drift_core::LayerId; 2]) {
    use drift_core::{Layer, LayerLook, ViewTemplate};
    let mut doc = Document::new();
    let layers = ["Walls", "Notes"].map(|n| doc.add_layer(Layer::new(n)));
    let crop = Bounds {
        min: V(0.0, 0.0),
        max: V(1000.0, 500.0),
    };
    let look = LayerLook {
        halftone: true,
        ..Default::default()
    };
    let id = doc.add_view_template(ViewTemplate {
        name: "Bare".into(),
        fills: Some(false),
        texts: Some(true),
        hidden_layers: Some([layers[0]].into()),
        layer_looks: Some([(layers[1], look)].into()),
        ..Default::default()
    });
    let all = ViewTemplate {
        name: "All layers".into(),
        hidden_layers: Some(Default::default()),
        ..Default::default()
    };
    doc.add_view_template(all).unwrap();
    let views = ["Plan", "Section"].map(|n| {
        let mut v = View::new(n, crop, 10.0);
        v.template = id.ok();
        doc.add_view(v)
    });
    (doc, views, layers)
}

#[test]
fn a_view_template_round_trips_and_a_dangling_one_is_dropped() {
    let (_, plain) = tied();
    assert!(!plain.contains("\"view_templates\"") && !plain.contains("\"template\""));
    let (doc, [plan, _], _) = templated();
    let saved = save(&doc, &Metadata::default());
    assert_eq!(
        saved
            .matches(r#""name":"All layers","hidden_layers":[]"#)
            .count(),
        1,
        "{saved}"
    );
    let (back, _, notes) = load_with_notes(&saved).unwrap();
    assert_eq!(back, doc);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(save(&back, &Metadata::default()), saved);
    // The list gone, the views look as they did and follow nothing, for good.
    let mut file: serde_json::Value = serde_json::from_str(&saved).unwrap();
    file.as_object_mut().unwrap().remove("view_templates");
    let (back, meta, notes) = load_with_notes(&file.to_string()).unwrap();
    assert_eq!(notes, Vec::<String>::new());
    let (now, was) = (back.view(plan).unwrap(), doc.view(plan).unwrap());
    assert_eq!(now.template, None);
    assert_eq!((&now.hidden_layers, now.fills), (&was.hidden_layers, false));
    assert!(!save(&back, &meta).contains("\"template\""));
    // Ids of the wrong form, and two of one id, are refused.
    let id = was.template.unwrap().to_string();
    let one = format!("\"template\":\"{id}\"");
    assert_eq!(saved.matches(&one).count(), 2);
    assert!(load(&saved.replace(&one, "\"template\":\"x\"")).is_err());
    let mut file: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let list = file["view_templates"].as_array_mut().unwrap();
    let again = list[0].clone();
    list.push(again);
    assert!(load(&file.to_string()).is_err());
}

/// A style and a template can have one number between them: 2.0.7 can put back a style with an
/// option that this build has given to a template since.
#[test]
fn a_view_template_and_a_named_style_can_share_a_number() {
    let (doc, [plan, _], _) = templated();
    let id = doc.view(plan).unwrap().template.unwrap();
    let mut file: serde_json::Value =
        serde_json::from_str(&save(&doc, &Metadata::default())).unwrap();
    file["named_styles"] = serde_json::json!([{"id": id.to_string(), "name": "Sizes"}]);
    let (back, meta) = load(&file.to_string()).unwrap();
    let both = |doc: &Document| (doc.named_styles().len(), doc.view_templates().len());
    assert_eq!(both(&back), (1, 2));
    let (back, _) = load(&save(&back, &meta)).unwrap();
    assert_eq!(both(&back), (1, 2));
    assert_eq!(back.view(plan).unwrap().template, Some(id));
}

#[test]
fn a_view_an_older_build_changed_lets_go_of_its_template() {
    let (doc, [plan, section], [walls, _]) = templated();
    let saved = save(&doc, &Metadata::default());
    let id = doc.view(plan).unwrap().template;
    let changed = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut file: serde_json::Value = serde_json::from_str(&saved).unwrap();
        change(&mut file);
        load_with_notes(&file.to_string()).unwrap()
    };
    // The fills shown there again: as it was left, its own.
    let (back, meta, notes) = changed(&|f| {
        f["views"][0].as_object_mut().unwrap().remove("fills");
    });
    let now = back.view(plan).unwrap();
    assert!(now.fills && now.template.is_none());
    assert_eq!(back.view(section).unwrap().template, id);
    assert_eq!(
        notes,
        ["View Plan: its settings no longer matched view template Bare and are its own now"]
    );
    assert!(!meta.carried.any(), "nothing of a newer Drift's");
    let again = save(&back, &meta);
    let (back, _, notes) = load_with_notes(&again).unwrap();
    assert_eq!(back.view(plan).unwrap().template, None);
    assert_eq!(notes, Vec::<String>::new());
    // Something the template doesn't set: it follows it still.
    let (back, _, notes) = changed(&|f| f["views"][0]["construction"] = true.into());
    let now = back.view(plan).unwrap();
    assert!(now.construction && now.template == id && notes.is_empty());
    // A layer deleted there went from the views, and is in the template yet.
    let (back, _, notes) = changed(&|f| {
        let gone = walls.to_string();
        f["layers"]
            .as_array_mut()
            .unwrap()
            .retain(|l| l["id"] != gone.as_str());
        for k in 0..2 {
            f["views"][k]
                .as_object_mut()
                .unwrap()
                .remove("hidden_layers");
        }
    });
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(back.view(plan).unwrap().template, id);
    let t = back.view_template(id.unwrap()).unwrap();
    assert_eq!(t.hidden_layers, Some(Default::default()));
}

/// A plan that hides a line, a text and a dimension and has another line look its own way.
fn picky() -> (Document, drift_core::ViewId, [drift_core::ViewThing; 4]) {
    use drift_core::{AnnotationRef, LayerLook, LineType, LineWeight, Rgb, SketchText, ViewThing};
    let mut doc = Document::new();
    let p = [0.0, 100.0, 200.0].map(|x| doc.add_point(V(x, 0.0)));
    let l = [0, 1].map(|k| doc.add_line(p[k], p[k + 1]).unwrap());
    let text = doc.add_text(SketchText::new("HALL", V(0.0, 10.0), 5.0));
    let (a, b) = (p[0], p[1]);
    let dim = doc
        .add_constraint(Constraint::Distance { a, b, value: 100.0 })
        .unwrap();
    let things = [
        ViewThing::Curve(l[0]),
        ViewThing::Text(text),
        ViewThing::Mark(AnnotationRef::Dimension(dim)),
        ViewThing::Curve(l[1]),
    ];
    let crop = Bounds {
        min: V(0.0, -50.0),
        max: V(200.0, 50.0),
    };
    let mut view = View::new("Plan", crop, 10.0);
    view.hidden_things.extend(&things[..3]);
    let look = LayerLook {
        color: Some(Rgb([0, 150, 0])),
        weight: Some(LineWeight(70)),
        line_type: Some(LineType::Dashed),
        halftone: true,
    };
    view.thing_looks.insert(things[3], look);
    let view = doc.add_view(view);
    (doc, view, things)
}

#[test]
fn a_views_hidden_and_restyled_things_round_trip() {
    let (doc, _, things) = picky();
    let saved = save(&doc, &Metadata::default());
    let hidden = format!(
        r#""hidden_things":["{}","{}","{}"]"#,
        things[0], things[1], things[2]
    );
    assert!(saved.contains(&hidden), "{saved}");
    let look = format!(
        r##""thing_looks":[{{"of":"{}","color":"#009600","weight":0.7,"linetype":"dashed","halftone":true}}]"##,
        things[3]
    );
    assert!(saved.contains(&look), "{saved}");
    let (back, meta, notes) = load_with_notes(&saved).unwrap();
    assert!(notes.is_empty() && !meta.carried.any(), "{notes:?}");
    assert_eq!(back, doc);
    assert_eq!(save(&back, &meta), saved);
    let (_, plain) = tied();
    assert!(!plain.contains("hidden_things") && !plain.contains("thing_looks"));
    assert!(load(&saved.replace("#009600", "green")).is_err());
    assert!(load(&saved.replace(r#""weight":0.7"#, r#""weight":-1.0"#)).is_err());
}

#[test]
fn things_a_view_hides_that_are_gone_are_dropped() {
    let (mut doc, view, things) = picky();
    let saved = save(&doc, &Metadata::default());
    // Named in the file, and not there.
    let gone = saved
        .replace(&format!(r#"["{}","#, things[0]), r#"["e990","#)
        .replace(&format!(r#""of":"{}""#, things[3]), r#""of":"e991""#);
    assert_ne!(gone, saved);
    let (back, meta, notes) = load_with_notes(&gone).unwrap();
    assert!(notes.is_empty() && !meta.carried.any(), "{notes:?}");
    let v = back.view(view).unwrap();
    assert_eq!(v.hidden_things, [things[1], things[2]].into());
    assert!(v.thing_looks.is_empty());
    assert!(!save(&back, &meta).contains("e99"));
    // A kind this build lacks: let go of, and said.
    let strange = saved.replace(&format!(r#"["{}","#, things[0]), r#"["ab12","#);
    let (back, _, notes) = load_with_notes(&strange).unwrap();
    assert_eq!(back.view(view).unwrap().hidden_things.len(), 2);
    assert_eq!(
        notes,
        [
            "View Plan: 1 thing it hides or restyles that this version of Drift doesn't know was \
          let go of"
        ]
    );
    // Deleted since: it isn't written, though the view still names it for an undo.
    let drift_core::ViewThing::Curve(line) = things[0] else {
        panic!("a line")
    };
    doc.delete([line]);
    assert!(doc.view(view).unwrap().hidden_things.contains(&things[0]));
    let (back, _, _) = load_with_notes(&save(&doc, &Metadata::default())).unwrap();
    assert!(!back.view(view).unwrap().hidden_things.contains(&things[0]));
}

/// How a dimension is drawn (54.8): on it, in a named style and in the drawing's, and text over
/// its line. What an older build set, and what no dimension can have, win over it.
#[test]
fn a_dimensions_graphics_round_trip() {
    use drift_core::{AnnotationRef, DimTextAt, ExtensionLines, LineWeight, NamedStyle};
    let mut doc = Document::new();
    let [a, b] = [V(0.0, 0.0), V(1000.0, 0.0)].map(|p| doc.add_point(p));
    let c = Constraint::Distance {
        a,
        b,
        value: 1000.0,
    };
    let id = doc.add_constraint(c).unwrap();
    let dim = AnnotationRef::Dimension(id);
    let bare = save(&doc, &Metadata::default());
    for field in ["text_at", "line_weight", "extension", "text_mask", "above"] {
        assert!(!bare.contains(&format!("\"{field}")), "{field}");
    }
    let look = StyleOverride {
        text_at: Some(DimTextAt::Below),
        line_weight: Some(LineWeight(35)),
        extensions: Some(ExtensionLines::Start),
        extension_length: Some(8.0),
        text_mask: Some(false),
        ..Default::default()
    };
    doc.add_named_style(NamedStyle {
        name: "Site".into(),
        look,
        note: None,
    })
    .unwrap();
    doc.set_style_override(dim, look);
    let note = DimNote {
        above: "CLEAR OPENING".into(),
        ..Default::default()
    };
    doc.set_dim_note(id, Some(note));
    for at in DimTextAt::ALL {
        doc.set_draft_style(drift_core::DraftStyle {
            text_at: at,
            line_weight: LineWeight(50),
            extensions: ExtensionLines::None,
            extension_length: 6.0,
            text_mask: false,
            ..doc.draft_style()
        });
        let saved = save(&doc, &Metadata::default());
        let (back, _) = load(&saved).unwrap();
        assert_eq!(back, doc, "{at:?}");
        assert_eq!(save(&back, &Metadata::default()), saved);
    }
    let saved = save(&doc, &Metadata::default());
    let set = r#""aligned_text":true,"text_at":"below","line_weight":0.35,"extensions":"start","extension_length":8.0,"text_mask":false"#;
    assert_eq!(saved.matches(set).count(), 2, "{saved}");
    let own = |text: &str| {
        let odd = saved.replace(set, text);
        load(&odd).unwrap().0.style_override(dim)
    };
    // Set level by a build that knows no more than that; or a word this one doesn't know.
    let at = |text: &str| own(text).text_at;
    let level = Some(DimTextAt::Horizontal);
    assert_eq!(at(r#""aligned_text":false,"text_at":"below""#), level);
    assert_eq!(
        at(r#""aligned_text":true,"text_at":"in_line""#),
        Some(DimTextAt::Above)
    );
    assert_eq!(
        at(r#""aligned_text":true,"text_at":"beyond""#),
        Some(DimTextAt::Above)
    );
    assert_eq!(at(r#""text_at":"below""#), None);
    // Set here after that, it stays set: the word left over is not kept as a newer build's.
    let odd = saved.replace(set, r#""aligned_text":false,"text_at":"below""#);
    let (mut odd, meta) = load(&odd).unwrap();
    let above = StyleOverride {
        text_at: Some(DimTextAt::Above),
        ..Default::default()
    };
    odd.set_style_override(dim, above);
    let (again, _) = load(&save(&odd, &meta)).unwrap();
    assert_eq!(again.style_override(dim), above);
    let odd = own(r#""line_weight":-1.0,"extensions":"all","extension_length":1e9"#);
    assert_eq!(odd, StyleOverride::default());
}

/// Where the drawing's values go, changed by a build that doesn't know the word, and then here to
/// each place: that is where they are when it is opened again.
#[test]
fn no_word_left_over_moves_a_drawings_values() {
    use drift_core::{DimTextAt, DraftStyle, Standard};
    let of = |standard, text_at| DraftStyle {
        text_at,
        // (Not the default, to be written at all.)
        scale: 50.0,
        ..DraftStyle::preset(standard)
    };
    let standards = [Standard::Iso, Standard::Asme];
    let all = || {
        standards
            .into_iter()
            .flat_map(|s| DimTextAt::ALL.map(|t| of(s, t)))
    };
    for was in all() {
        let mut doc = Document::new();
        doc.set_draft_style(was);
        let saved = save(&doc, &Metadata::default());
        for theirs in all() {
            // The older build writes all it knows, and puts the word back.
            let aligned = theirs.text_at.along() && theirs.text_at.beside();
            let name = |s| if s == Standard::Iso { "iso" } else { "asme" };
            let had = was.text_at.beside();
            let there = saved
                .replace(
                    &format!(r#""standard":"{}""#, name(was.standard)),
                    &format!(r#""standard":"{}""#, name(theirs.standard)),
                )
                .replace(
                    &format!(r#""aligned_text":{had}"#),
                    &format!(r#""aligned_text":{aligned}"#),
                );
            let (opened, meta) = load(&there).unwrap();
            assert_eq!(opened.draft_style().text_at.beside(), aligned);
            for want in all() {
                let mut now = opened.clone();
                now.set_draft_style(want);
                let (back, _) = load(&save(&now, &meta)).unwrap();
                assert_eq!(
                    back.draft_style().text_at,
                    want.text_at,
                    "{was:?} {there} {want:?}"
                );
            }
        }
    }
}

/// `text` as a note of the model's and as one of a sheet's, set in `style`.
fn noted(text: &str, style: &NoteStyle) -> (Document, drift_core::AnnotationId, SheetId) {
    let mut doc = Document::new();
    let id = doc
        .add_annotation(drift_core::Annotation::Note {
            text: text.into(),
            at: V(5.0, 5.0),
            leaders: Vec::new(),
            style: style.clone(),
        })
        .unwrap();
    let sheet = doc.add_sheet(Sheet::new("A-101"));
    let note = SheetAnnotation::Note {
        reads: None,
        keynote: None,
        text: text.into(),
        at: V(50.0, 50.0),
        leaders: Vec::new(),
        style: style.clone(),
        look: StyleOverride::default(),
    };
    doc.add_sheet_annotation(sheet, note).unwrap();
    (doc, id, sheet)
}

/// How the notes of [`noted`] are set.
fn styles_of(doc: &Document) -> Vec<NoteStyle> {
    let model = doc.annotations().filter_map(|(_, a)| match a {
        drift_core::Annotation::Note { style, .. } => Some(style.clone()),
        _ => None,
    });
    let on_sheets = doc.sheets().flat_map(|(_, s)| s.annotations.values());
    let on_sheets = on_sheets.filter_map(|a| match a {
        SheetAnnotation::Note { style, .. } => Some(style.clone()),
        _ => None,
    });
    model.chain(on_sheets).collect()
}

fn run(at: usize, len: usize, bold: Option<bool>) -> drift_core::NoteRun {
    drift_core::NoteRun {
        at,
        len,
        bold,
        ..Default::default()
    }
}

/// How a note is set beyond the whole of it (54.9): its parts, whatever letters are before them,
/// and its font, line spacing, list and angle; and a style's, which has no parts or angle.
#[test]
fn runs_round_trip() {
    use drift_core::{NamedStyle, NoteList, NoteRun, TextFont};
    let style = NoteStyle {
        bold: true,
        font: Some(TextFont::System("Arial".into())),
        underline: true,
        spacing: Some(1.5),
        list: NoteList::Numbers,
        angle: 90.0,
        runs: vec![
            run(0, 2, Some(false)),
            NoteRun {
                italic: Some(true),
                underline: Some(false),
                ..run(8, 6, None)
            },
        ],
        ..Default::default()
    };
    let (mut doc, _, _) = noted("É\u{1F6AA} \nVOIR DÉTAIL e12", &style);
    let shared = NamedStyle {
        name: "Notes".into(),
        look: StyleOverride::default(),
        note: Some(style.clone()),
    };
    let id = doc.add_named_style(shared).unwrap();
    let kept = doc.named_style(id).unwrap().note.clone().unwrap();
    assert_eq!(kept, style.shared(), "a style has none of a note's own");
    let text = round_trip(&doc);
    assert_eq!(text.matches(r#""words":"="#).count(), 4, "{text}");
    assert_eq!(styles_of(&load(&text).unwrap().0), vec![style; 2]);
    // As they come, notes have none of it.
    let (plain, _, _) = noted("PLAIN", &NoteStyle::default());
    let text = round_trip(&plain);
    for field in [
        "runs",
        "spacing",
        "underline",
        "angle",
        "\"list",
        "\"font\"",
    ] {
        assert!(!text.contains(field), "{field}");
    }
    // What can't be read is refused, or passed over and kept.
    let (doc, _, _) = noted(
        "ONE",
        &NoteStyle {
            spacing: Some(2.0),
            ..Default::default()
        },
    );
    let text = round_trip(&doc);
    assert!(load(&text.replace(r#""spacing":2.0"#, r#""spacing":-2.0"#)).is_err());
    let odd = text.replace(r#""spacing":2.0"#, r#""list":"letters","font":"what""#);
    let (read, meta) = load(&odd).unwrap();
    assert_eq!(styles_of(&read), vec![NoteStyle::default(); 2]);
    assert_eq!(save(&read, &meta), odd);
}

/// Parts are of the words they were given to: where a build that doesn't know of them has changed
/// the text, those whose words aren't there any more go, and the others stay.
#[test]
fn runs_that_no_longer_fit_the_text_are_dropped() {
    let style = NoteStyle {
        runs: vec![run(0, 3, Some(true)), run(4, 6, Some(true))],
        ..Default::default()
    };
    let (doc, _, _) = noted("SEE DETAIL e12", &style);
    let text = save(&doc, &Metadata::default());
    let parts = |now: &str| {
        let changed = text.replace("SEE DETAIL e12", now);
        let (read, meta) = load(&changed).unwrap();
        // (And what is saved after that opens the same.)
        let (again, _) = load(&save(&read, &meta)).unwrap();
        assert_eq!(styles_of(&again), styles_of(&read), "{now}");
        let all = styles_of(&read);
        assert_eq!(all[0], all[1]);
        all[0]
            .runs
            .iter()
            .map(|r| (r.at, r.len))
            .collect::<Vec<_>>()
    };
    assert_eq!(parts("SEE DETAIL e12"), [(0, 3), (4, 6)]);
    assert_eq!(parts("SEE PLAN 12"), [(0, 3)]);
    assert_eq!(parts("THE DETAIL"), [(4, 6)]);
    assert_eq!(parts("PLEASE SEE DETAIL"), []);
    assert_eq!(parts("SE"), []);
    assert_eq!(parts(""), []);
}

#[test]
fn a_viewports_turn_round_trips() {
    let mut d = drawing();
    let mut s = d.doc.sheet(d.sheet).unwrap().clone();
    assert!(!round_trip(&d.doc).contains("turn"));
    let turns = drift_core::QuarterTurn::ALL;
    for (p, turn) in s.viewports.iter_mut().zip(&turns[1..]) {
        p.turn = *turn;
    }
    d.doc.set_sheet(d.sheet, s);
    let text = round_trip(&d.doc);
    for n in [90, 180, 270] {
        assert!(text.contains(&format!(r#""turn":{n}.0"#)), "{text}");
    }
    let bad = text.replacen(r#""turn":90.0"#, r#""turn":45.0"#, 1);
    let why = load_with_notes(&bad).unwrap_err().to_string();
    assert!(why.contains("turn"), "{why}");
}

/// A corner, two drawn points round it and the angle between them, `degrees` and drawn so.
fn about_a_point(degrees: f64) -> (Document, [EntityId; 3], drift_core::ConstraintId) {
    let mut doc = Document::new();
    let at = doc.add_point(DVec2::new(100.0, 50.0));
    let a = doc.add_point(DVec2::new(140.0, 50.0));
    let b = DVec2::from_angle(degrees.to_radians()) * 30.0;
    let b = doc.add_point(DVec2::new(100.0, 50.0) + b);
    let id = doc
        .add_constraint(Constraint::PointAngle { at, a, b, degrees })
        .unwrap();
    (doc, [at, a, b], id)
}

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

/// The file's records of a type.
fn of_type<'a>(file: &'a serde_json::Value, table: &str, kind: &str) -> Vec<&'a serde_json::Value> {
    let rows = file[table].as_array().unwrap().iter();
    rows.filter(|r| r["type"] == kind).collect()
}

#[test]
fn a_point_angle_round_trips() {
    for degrees in [0.0, 60.0, 180.0, 210.123_456_789_012_3, 359.5] {
        let (doc, [at, a, b], id) = about_a_point(degrees);
        let saved = save(&doc, &Metadata::default());
        let (back, meta, notes) = load_with_notes(&saved).unwrap();
        assert!(notes.is_empty() && back == doc, "{degrees}: {notes:?}");
        let want = Constraint::PointAngle { at, a, b, degrees };
        assert_eq!(back.constraint(id), Some(&want), "to the last digit");
        assert_eq!(save(&back, &meta), saved);
        // What a build before it reads: an angle under 180 between two construction lines.
        let file = json(&saved);
        let angle = of_type(&file, "constraints", "angle")[0].clone();
        assert!((0.0..180.0).contains(&angle["degrees"].as_f64().unwrap()));
        assert_eq!(angle.get("reads").is_some(), degrees >= 180.0);
        let arms = of_type(&file, "entities", "line");
        assert_eq!(arms.len(), 2);
        assert!(
            arms.iter()
                .all(|l| l["arm"] == true && l["style"] == "construction")
        );
        assert!(!saved.contains("point_angle"));
    }
    // Driven, and by a formula.
    let (mut doc, _, id) = about_a_point(60.0);
    doc.set_driven(id, true).unwrap();
    let (back, _) = load(&save(&doc, &Metadata::default())).unwrap();
    assert!(back == doc && back.is_driven(id));
    let (mut doc, _, id) = about_a_point(60.0);
    doc.set_expression(id, Some("30 * 2".into()));
    let (back, _) = load(&save(&doc, &Metadata::default())).unwrap();
    assert_eq!(back.expression(id), Some("30 * 2"));
    // A drawing without one has none of it.
    let none = save(&Document::new(), &Metadata::default());
    assert!(!none.contains("by_points") && !none.contains("arm"));
}

#[test]
fn a_point_angle_names_the_drawings_own_line_where_there_is_one() {
    let (mut doc, [at, a, b], _) = about_a_point(210.0);
    let line = doc.add_line(a, at).unwrap();
    let saved = save(&doc, &Metadata::default());
    let file = json(&saved);
    let lines = of_type(&file, "entities", "line");
    assert_eq!(lines.len(), 2);
    let angle = of_type(&file, "constraints", "angle")[0];
    assert_eq!(angle["a"], line.to_string());
    let (back, meta) = load(&saved).unwrap();
    assert!(back == doc && save(&back, &meta) == saved);
    // Two angles share the arm they both have.
    let c = doc.add_point(DVec2::new(100.0, 90.0));
    let more = Constraint::PointAngle {
        at,
        a: b,
        b: c,
        degrees: 240.0,
    };
    doc.add_constraint(more).unwrap();
    let saved = save(&doc, &Metadata::default());
    assert_eq!(of_type(&json(&saved), "entities", "line").len(), 3);
    assert!(load(&saved).unwrap().0 == doc);
}

#[test]
fn a_sheet_dimension_and_a_measurement_of_a_point_angle_round_trip() {
    let (mut doc, [at, a, b], id) = about_a_point(210.0);
    doc.remove_constraint(id);
    let c = Constraint::PointAngle {
        at,
        a,
        b,
        degrees: 0.0,
    };
    doc.add_measurement(c).unwrap();
    let crop = drift_core::Bounds {
        min: DVec2::ZERO,
        max: DVec2::new(200.0, 100.0),
    };
    let view = doc.add_view(drift_core::View::new("Plan", crop, 1.0));
    let mut s = Sheet::new("Sheet");
    s.viewports
        .push(drift_core::Viewport::new(view, DVec2::new(200.0, 150.0)));
    let sheet = doc.add_sheet(s);
    let port = doc.tie_viewport(sheet, 0).unwrap();
    doc.add_sheet_annotation(sheet, SheetAnnotation::dimension(port, c, None))
        .unwrap();
    let saved = save(&doc, &Metadata::default());
    let (back, meta, notes) = load_with_notes(&saved).unwrap();
    assert!(
        notes.is_empty() && !saved.contains("point_angle"),
        "{notes:?}"
    );
    let measured = |doc: &Document| -> Vec<Vec<EntityId>> {
        let of = |c: &Constraint| c.entities().collect();
        let own = doc.sheet(sheet).unwrap().annotations.values().cloned();
        let own = own.filter_map(|a| match a {
            SheetAnnotation::Dimension { measure, .. } => Some(of(&measure)),
            _ => None,
        });
        own.chain(doc.measurements().map(|(_, c)| of(c))).collect()
    };
    assert_eq!(measured(&back), [[at, a, b], [at, a, b]]);
    assert_eq!(save(&back, &meta), saved);
}

/// What 2.0.7 can make of the arms and the angle between them, and what is read of it.
#[test]
fn a_point_angle_an_older_build_changed_is_read_by_its_geometry() {
    let (doc, [at, a, b], id) = about_a_point(210.0);
    let saved = json(&save(&doc, &Metadata::default()));
    let read = |file: &serde_json::Value| {
        let (doc, meta, notes) = load_with_notes(&file.to_string()).unwrap();
        // (None of it is taken for something a newer build wrote.)
        assert!(notes.is_empty() && !meta.carried.any(), "{notes:?}");
        doc
    };
    let lines = |doc: &Document| -> Vec<EntityId> {
        let line = |e: &drift_core::Entity| matches!(e.kind, drift_core::EntityKind::Line { .. });
        doc.iter()
            .filter(|(_, e)| line(e))
            .map(|(id, _)| id)
            .collect()
    };
    let place = |file: &mut serde_json::Value, p: EntityId, to: DVec2| {
        let rows = file["entities"].as_array_mut().unwrap();
        let row = rows.iter_mut().find(|r| r["id"] == p.to_string()).unwrap();
        row["at"] = serde_json::json!([to.x, to.y]);
    };
    let round =
        |degrees: f64| DVec2::new(100.0, 50.0) + DVec2::from_angle(f64::to_radians(degrees)) * 30.0;
    // Another value typed, which it holds the way round it was; as it types them, or a formula.
    for (typed, drawn, want) in [
        (40.0, 220.0, 220.0),
        (40.0, 40.0, 40.0),
        (250.0, 250.0, 250.0),
    ] {
        let mut file = saved.clone();
        file["constraints"][0]["degrees"] = typed.into();
        place(&mut file, b, round(drawn));
        let got = read(&file);
        let now = Constraint::PointAngle {
            at,
            a,
            b,
            degrees: want,
        };
        assert_eq!((got.constraint(id), lines(&got).len()), (Some(&now), 0));
    }
    // An arm deleted took the angle with it: the other goes too.
    let mut file = saved.clone();
    file["constraints"] = serde_json::json!([]);
    file["entities"].as_array_mut().unwrap().pop();
    assert!(lines(&read(&file)).is_empty());
    // One used for something else is a line of the drawing's, and the angle is still one.
    let arm = of_type(&saved, "entities", "line")[1]["id"].clone();
    let mut file = saved.clone();
    let more = serde_json::json!({ "type": "horizontal", "id": "c90", "line": arm });
    file["constraints"].as_array_mut().unwrap().push(more);
    let got = read(&file);
    let kept = lines(&got);
    assert_eq!(kept.len(), 1);
    assert_eq!(got.constraints().count(), 2);
    let again = save(&got, &Metadata::default());
    let named = json(&again);
    let angle = of_type(&named, "constraints", "angle")[0];
    assert_eq!(angle["b"], arm, "it names the line that is there now");
    // The corner cut off: an angle between two lines, which are the drawing's.
    let mut file = saved.clone();
    let end = serde_json::json!({ "type": "point", "id": "e90", "at": [100.0, 55.0] });
    let rows = file["entities"].as_array_mut().unwrap();
    rows.push(end);
    let row = rows.iter_mut().find(|r| r["id"] == arm).unwrap();
    let key = if row["a"] == at.to_string() { "a" } else { "b" };
    row[key] = "e90".into();
    let got = read(&file);
    assert_eq!(lines(&got).len(), 2);
    let c = got.constraint(id).unwrap();
    assert!(matches!(c, Constraint::Angle { .. }), "{c:?}");
}

#[test]
fn an_arm_is_on_a_layer_where_it_holds_and_cuts_nothing() {
    let (mut doc, [at, ..], _) = about_a_point(60.0);
    let more = doc.add_layer(drift_core::Layer::new("More"));
    let mut l = doc.layer(drift_core::LayerId::DEFAULT).unwrap().clone();
    l.locked = true;
    doc.set_layer(drift_core::LayerId::DEFAULT, l);
    assert_eq!(doc.get(at).unwrap().layer, drift_core::LayerId::DEFAULT);
    let file = json(&save(&doc, &Metadata::default()));
    let on: Vec<_> = of_type(&file, "entities", "line")
        .iter()
        .map(|l| l["layer"].clone())
        .collect();
    assert_eq!(on, [more.to_string(), more.to_string()]);
}

#[test]
fn arms_keep_their_ids_from_save_to_save() {
    let (doc, [at, a, _], _) = about_a_point(60.0);
    let saved = save(&doc, &Metadata::default());
    let arms = |text: &str| -> Vec<(String, String)> {
        let file = json(text);
        let lines = of_type(&file, "entities", "line");
        let arms = lines.into_iter().filter(|l| l["arm"] == true);
        arms.map(|l| (l["id"].to_string(), l["b"].to_string()))
            .collect()
    };
    let (mut back, meta) = load(&saved).unwrap();
    let was = arms(&saved);
    assert_eq!(was.len(), 2);
    // What is drawn next has an id of its own, and one of an arm's goes with a line of the drawing's.
    let p = back.add_point(DVec2::new(300.0, 0.0));
    assert!(was.iter().all(|(id, _)| *id != format!("\"{p}\"")));
    assert_eq!(arms(&save(&back, &meta)), was);
    back.add_line(at, a).unwrap();
    assert_eq!(arms(&save(&back, &meta)), was[1..]);
}

#[test]
fn an_option_and_a_block_keep_their_point_angles() {
    let (mut doc, ..) = about_a_point(210.0);
    let sketch = doc.sketch_copy();
    doc.add_variant(drift_core::Variant::sketch("Other", &sketch));
    let saved = save(&doc, &Metadata::default());
    assert!(!saved.contains("point_angle"), "2.0.7 knows no such type");
    let (back, meta, notes) = load_with_notes(&saved).unwrap();
    assert!(notes.is_empty() && !meta.carried.any(), "{notes:?}");
    let (_, option) = back.variants().next().unwrap();
    let held = option.sketch.as_ref().unwrap();
    assert!(held.constraints().any(|(_, c)| c.value() == Some(210.0)));
    assert_eq!(held.iter().count(), 3);
    assert_eq!(save(&back, &meta), saved);
}

#[test]
fn an_angle_on_a_walls_point_or_a_copys_is_not_written() {
    let (mut doc, [at, a, _], id) = about_a_point(60.0);
    let line = doc.add_line(at, a).unwrap();
    let path = doc.add_path(drift_core::Path {
        curves: vec![line],
        closed: false,
    });
    let wall = drift_core::Wall::new(path.unwrap(), 10.0, doc.current_layer());
    doc.add_wall(wall).unwrap();
    assert!(doc.constraint(id).is_some());
    let saved = save(&doc, &Metadata::default());
    assert!(!saved.contains("point_angle") && !saved.contains("by_points"));
    let (back, _) = load(&saved).unwrap();
    assert_eq!(back.constraint(id), None);
}

/// A sheet's dimension, or an option's sketch, that 2.0.7 made something else of has no mark that a
/// newer build's would.
#[test]
fn what_an_older_build_left_of_a_point_angle_is_not_carried() {
    let (mut doc, [at, a, b], _) = about_a_point(60.0);
    let sketch = doc.sketch_copy();
    doc.add_variant(drift_core::Variant::sketch("Other", &sketch));
    let mut file = json(&save(&doc, &Metadata::default()));
    let end = serde_json::json!({ "type": "point", "id": "e90", "at": [100.0, 55.0] });
    // In the option: one arm cut off the corner, so an angle between two lines there.
    let held = &mut file["options"][0]["sketch"]["entities"];
    held.as_array_mut().unwrap().push(end);
    let line = held
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["type"] == "line");
    line.unwrap()["a"] = "e90".into();
    let (back, meta, notes) = load_with_notes(&file.to_string()).unwrap();
    assert!(notes.is_empty() && !meta.carried.any(), "{notes:?}");
    let own = back.constraints().next().unwrap().1;
    let want = Constraint::PointAngle {
        at,
        a,
        b,
        degrees: 60.0,
    };
    assert_eq!(
        (own, back.iter().count()),
        (&want, 3),
        "the drawing's own is as it was"
    );
    let again = save(&back, &meta);
    let held = json(&again)["options"][0]["sketch"].to_string();
    assert!(
        !held.contains("by_points") && !held.contains("arm"),
        "{held}"
    );
}

/// What someone calls `e4` is no use made of the arm with that id.
#[test]
fn a_name_like_an_arms_id_keeps_no_arm() {
    let (mut doc, ..) = about_a_point(60.0);
    for name in ["e4", "e5"] {
        doc.add_layer(drift_core::Layer::new(name));
        doc.add_variable(drift_core::Variable {
            name: name.into(),
            expr: "10".into(),
            kind: drift_core::Kind::Length,
        })
        .unwrap();
    }
    // Of a block, an option, what it sets and a sheet, too.
    let block = Block {
        name: "e4".into(),
        ..Default::default()
    };
    doc.add_block(block);
    let sketch = doc.sketch_copy();
    doc.add_variant(drift_core::Variant::sketch("e5", &sketch));
    let (id, _) = doc.variables().next().unwrap();
    let values = [(id, "e4".to_owned())].into();
    doc.add_variant(drift_core::Variant::values("e4", values));
    let mut sheet = Sheet::new("e5");
    sheet.fields.author = "e4".into();
    doc.add_sheet(sheet);
    let saved = save(&doc, &Metadata::default());
    let arms = json(&saved);
    let arms = of_type(&arms, "entities", "line");
    assert_eq!([&arms[0]["id"], &arms[1]["id"]], ["e4", "e5"]);
    let (back, _) = load(&saved).unwrap();
    assert!(back == doc, "{} entities", back.iter().count());
}
