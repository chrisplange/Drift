//! DWG and DXF R2018 export: dimensions as DIMENSION entities (#871), one of each kind, read
//! back with what they measure, say and look like.
#![cfg(feature = "dwg")]

use std::f64::consts::{FRAC_PI_2, FRAC_PI_3};

use acadrust::entities::Dimension as Cad;
use acadrust::xdata::XDataValue;
use acadrust::{CadDocument, DwgReader, DxfReader, EntityType};
use drift_core::{
    AngleFormat, ArrowStyle, DVec2, DimNote, DimTextAt, DraftStyle, ExtensionLines, LengthFormat,
    Tolerance, Units,
};
use drift_draft::dims::{Dimension, Measures, TextPlace};
use drift_draft::page::{Align, Drawing, Pen, Prim};
use drift_io::cad::{write_dwg, write_dxf};
use drift_io::dxf::DxfUnits;

const LAYER: &str = "ANNOTATIONS";

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn dimension(what: Measures) -> Dimension {
    Dimension {
        items: 0..0,
        what,
        text: v(10.0, 20.0),
        place: TextPlace::Middle,
        note: DimNote::default(),
        lead: "",
        sign: "",
        driven: false,
        named: None,
        style: DraftStyle::default(),
    }
}

/// A drawing of `dims`, each drawn as a line and a word, between two lines of its own.
fn drawing(style: DraftStyle, units: Units, dims: Vec<Dimension>) -> Drawing {
    let mut d = Drawing::new(v(1000.0, 1000.0));
    d.dims.style = style;
    d.dims.units = units;
    let pen = Pen::new(0.18);
    d.line("Walls", pen, v(0.0, 0.0), v(500.0, 0.0));
    for (k, mut dim) in dims.into_iter().enumerate() {
        let from = d.items.len();
        let y = 100.0 * k as f64;
        d.line(LAYER, pen, v(0.0, y), v(100.0, y));
        d.text(LAYER, pen, v(50.0, y), 3.5, Align::Left, format!("D{k}"));
        dim.items = from..d.items.len();
        d.dims.push(Some(dim));
    }
    d.line("Walls", pen, v(0.0, 900.0), v(500.0, 900.0));
    d
}

/// Written both ways and read back.
fn both(d: &Drawing, units: DxfUnits) -> [CadDocument; 2] {
    let dwg = write_dwg(d, units).unwrap();
    let dxf = write_dxf(d, units).unwrap();
    [
        DwgReader::from_stream(std::io::Cursor::new(dwg))
            .read()
            .unwrap(),
        DxfReader::from_reader(std::io::Cursor::new(dxf))
            .unwrap()
            .read()
            .unwrap(),
    ]
}

fn dimensions(doc: &CadDocument) -> Vec<Cad> {
    let model = doc.header.model_space_block_handle;
    doc.entities()
        .filter(|e| e.common().owner_handle == model)
        .filter_map(|e| match e {
            EntityType::Dimension(d) => Some((**d).clone()),
            _ => None,
        })
        .collect()
}

/// A dimension's own settings over its style, by code.
fn own(d: &Cad) -> Vec<(i16, XDataValue)> {
    let Some(record) = d.base().common.extended_data.get_record("ACAD") else {
        return Vec::new();
    };
    assert_eq!(record.values[0], XDataValue::String("DSTYLE".into()));
    let inner = &record.values[2..record.values.len() - 1];
    inner
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| match &p[0] {
            XDataValue::Integer16(code) => (*code, p[1].clone()),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn kinds() -> Vec<(Measures, f64)> {
    let (o, ray) = (DVec2::ZERO, DVec2::from_angle(FRAC_PI_3) * 100.0);
    vec![
        (
            Measures::Linear {
                from: o,
                to: v(300.0, 40.0),
                line: v(300.0, 80.0),
                turn: Some(0.0),
            },
            300.0,
        ),
        (
            Measures::Linear {
                from: o,
                to: v(300.0, 40.0),
                line: v(350.0, 40.0),
                turn: Some(FRAC_PI_2),
            },
            40.0,
        ),
        (
            Measures::Linear {
                from: o,
                to: v(30.0, 40.0),
                line: v(22.0, 46.0),
                turn: None,
            },
            50.0,
        ),
        (
            Measures::Radius {
                center: v(100.0, 100.0),
                on: v(100.0, 125.0),
            },
            25.0,
        ),
        (
            Measures::Diameter {
                ends: [v(75.0, 100.0), v(125.0, 100.0)],
            },
            50.0,
        ),
        (
            Measures::Angle {
                a: [o, v(100.0, 0.0)],
                b: [o, ray],
                arc: v(40.0, 20.0),
            },
            FRAC_PI_3,
        ),
        (
            Measures::Ordinate {
                origin: o,
                point: v(120.0, 60.0),
                end: v(120.0, -30.0),
                x: true,
            },
            120.0,
        ),
        (
            Measures::Ordinate {
                origin: o,
                point: v(120.0, 60.0),
                end: v(-30.0, 60.0),
                x: false,
            },
            60.0,
        ),
    ]
}

#[test]
fn one_of_each_kind_is_a_dimension() {
    let dims = kinds().into_iter().map(|(w, _)| dimension(w)).collect();
    let d = drawing(DraftStyle::default(), Units::default(), dims);
    let inches = DxfUnits::of(&Units::architectural());
    for units in [DxfUnits::MM, inches] {
        for doc in both(&d, units) {
            let back = dimensions(&doc);
            assert_eq!(back.len(), kinds().len());
            for (k, (dim, (what, value))) in back.iter().zip(kinds()).enumerate() {
                let base = dim.base();
                let angle = matches!(what, Measures::Angle { .. });
                let want = if angle {
                    value
                } else {
                    value / units.mm_per_unit
                };
                assert!(near(base.actual_measurement, want), "{k}: {base:?}");
                // What a program measures itself, from the points.
                let measured = match dim {
                    Cad::Linear(d) => d.measurement(),
                    Cad::Aligned(d) => d.measurement(),
                    Cad::Radius(d) => d.measurement(),
                    Cad::Diameter(d) => d.measurement(),
                    Cad::Angular2Ln(d) => d.measurement_radians(),
                    Cad::Ordinate(d) => d.measurement(),
                    other => panic!("{k}: {other:?}"),
                };
                assert!(near(measured, want), "{k}: {measured} for {want}");
                assert_eq!(base.text_override().unwrap_or(""), "", "the value alone");
                assert_eq!(base.style_name, "Drift");
                assert_eq!(base.common.layer, LAYER);
                assert!(!base.text_user_positioned);
                // Its own block of what it is drawn with (a DWG's reader numbers them).
                assert!(base.block_name.starts_with("*D"), "{}", base.block_name);
                let block = doc.block_records.get(&base.block_name).expect("its block");
                let drawn: Vec<_> = block
                    .entity_handles
                    .iter()
                    .filter_map(|h| doc.get_entity(*h))
                    .filter(|e| matches!(e, EntityType::Line(_) | EntityType::Text(_)))
                    .collect();
                assert!(
                    matches!(drawn[..], [EntityType::Line(_), EntityType::Text(t)]
                        if t.value == format!("D{k}")),
                    "{drawn:?}"
                );
            }
            // The kinds, each a kind of its own.
            assert!(matches!(
                back[..],
                [
                    Cad::Linear(_),
                    Cad::Linear(_),
                    Cad::Aligned(_),
                    Cad::Radius(_),
                    Cad::Diameter(_),
                    Cad::Angular2Ln(_),
                    Cad::Ordinate(_),
                    Cad::Ordinate(_),
                ]
            ));
            // Nothing of them is left loose in the model, nor is anything else lost.
            let model = doc.header.model_space_block_handle;
            let loose = doc
                .entities()
                .filter(|e| e.common().owner_handle == model)
                .filter(|e| matches!(e, EntityType::Line(_) | EntityType::Text(_)))
                .count();
            assert_eq!(loose, 2, "the drawing's own two lines");
        }
    }
}

/// A style with another head at its far end says that its heads differ (DIMSAH): without it
/// AutoCAD draws the near one at both ends.
#[test]
fn a_style_keeps_a_head_for_each_end() {
    let style = DraftStyle {
        arrow: ArrowStyle::Tick,
        arrow_far: Some(ArrowStyle::OpenDot),
        ..DraftStyle::iso()
    };
    let units = Units::metric();
    let dim = Dimension {
        style,
        ..dimension(kinds()[0].0)
    };
    for doc in both(&drawing(style, units, vec![dim]), DxfUnits::of(&units)) {
        let s = doc.dim_styles.get("Drift").expect("the style");
        let head = |name: &str| doc.block_records.get(name).expect("a head").handle;
        assert_eq!(
            [s.dimblk1, s.dimblk2],
            [head("_Oblique"), head("_Small")],
            "its heads"
        );
        assert!(s.dimsah, "in the style");
        assert!(doc.header.dim_separate_arrows, "for new dimensions");
    }
}

/// The dimension style: sizes on paper, at the drawing's scale, in the file's units.
#[test]
fn the_style_is_the_drawings() {
    let style = DraftStyle {
        scale: 50.0,
        arrow: ArrowStyle::Tick,
        trailing_zeros: true,
        alt_units: Some(LengthFormat::Architectural),
        ..DraftStyle::iso()
    };
    let units = Units {
        decimals: 1,
        ..Units::metric()
    };
    let one = |style| Dimension {
        style,
        ..dimension(kinds()[0].0)
    };
    for doc in both(
        &drawing(style, units, vec![one(style)]),
        DxfUnits::of(&units),
    ) {
        let s = doc.dim_styles.get("Drift").expect("the style");
        assert!(near(s.dimscale, 50.0) && near(s.dimtxt, 3.5) && near(s.dimasz, 2.5));
        assert!(near(s.dimexo, 0.8) && near(s.dimexe, 2.0));
        assert_eq!((s.dimtad, s.dimtih, s.dimtoh), (1, false, false));
        assert_eq!((s.dimlunit, s.dimdec, s.dimzin), (2, 1, 0));
        assert!(near(s.dimlfac, 1.0));
        assert!(s.dimalt && near(s.dimaltf, 1.0 / 25.4), "{}", s.dimaltf);
        assert_eq!(s.dimaltu, 6);
        let tick = doc.block_records.get("_Oblique").expect("its head");
        assert_eq!([s.dimblk1, s.dimblk2], [tick.handle; 2]);
        // New dimensions are drawn the same.
        assert_eq!(doc.header.current_dimstyle_name, "Drift");
        assert!(near(doc.header.dim_scale, 50.0) && near(doc.header.dim_text_height, 3.5));
        assert!(own(&dimensions(&doc)[0]).is_empty(), "nothing of its own");
    }
    // In inches, feet and inches.
    let units = Units::architectural();
    let asme = DraftStyle::asme();
    for doc in both(&drawing(asme, units, vec![one(asme)]), DxfUnits::of(&units)) {
        let s = doc.dim_styles.get("Drift").unwrap();
        assert!(near(s.dimtxt, 0.125), "{}", s.dimtxt);
        assert_eq!((s.dimlunit, s.dimdec, s.dimzin, s.dimfrac), (4, 4, 3, 2));
        assert_eq!((s.dimtad, s.dimtih, s.dimtoh), (0, true, true));
    }
}

#[test]
fn what_is_round_the_value_goes_with_it() {
    let of = |note: DimNote| Dimension {
        note,
        ..dimension(kinds()[0].0)
    };
    let note = DimNote::default;
    let cases = vec![
        (
            of(DimNote {
                prefix: "4×".into(),
                suffix: "TYP {A}".into(),
                ..note()
            }),
            "4× <> TYP \\{A\\}",
        ),
        (
            of(DimNote {
                below: "TO FACE".into(),
                ..note()
            }),
            "<>\\XTO FACE",
        ),
        (
            of(DimNote {
                text: "EQ".into(),
                tolerance: Tolerance::Symmetric(1.0),
                ..note()
            }),
            "EQ",
        ),
        (
            Dimension {
                driven: true,
                sign: "~",
                ..of(note())
            },
            "(~<>)",
        ),
        (
            // (As architects have it.)
            Dimension {
                driven: true,
                style: drift_core::DraftStyle::architectural(false),
                sign: "~",
                ..of(note())
            },
            "~<>",
        ),
        (
            of(DimNote {
                tolerance: Tolerance::Fit("H7".into()),
                ..note()
            }),
            "<> H7",
        ),
        (
            Dimension {
                lead: "Σ",
                ..of(note())
            },
            "Σ<>",
        ),
    ];
    let (dims, want): (Vec<_>, Vec<_>) = cases.into_iter().unzip();
    let d = drawing(DraftStyle::default(), Units::default(), dims);
    for doc in both(&d, DxfUnits::MM) {
        let said: Vec<String> = dimensions(&doc)
            .iter()
            .map(|d| d.base().text_override().unwrap_or("").to_owned())
            .collect();
        assert_eq!(said, want);
        assert!(own(&dimensions(&doc)[2]).is_empty(), "EQ has no tolerance");
    }
}

#[test]
fn a_tolerance_is_the_dimensions_own() {
    let with = |k: usize, tolerance| Dimension {
        note: DimNote {
            tolerance,
            ..DimNote::default()
        },
        ..dimension(kinds()[k].0)
    };
    // In cm, to two places: tolerances are in what the value is shown in.
    let units = Units {
        length: LengthFormat::Centimetre,
        decimals: 2,
        ..Units::metric()
    };
    let dims = vec![
        with(0, Tolerance::Symmetric(1.0)),
        with(
            0,
            Tolerance::Deviation {
                upper: 1.0,
                lower: 0.25,
            },
        ),
        with(
            0,
            Tolerance::Limits {
                upper: 1.0,
                lower: 0.5,
            },
        ),
        with(5, Tolerance::Symmetric(0.5)),
    ];
    let d = drawing(DraftStyle::default(), units, dims);
    for doc in both(&d, DxfUnits::of(&units)) {
        let back = dimensions(&doc);
        let has = |k: usize, code: i16| {
            own(&back[k])
                .into_iter()
                .find(|(c, _)| *c == code)
                .map(|(_, v)| v)
        };
        let real = |k, code| match has(k, code) {
            Some(XDataValue::Real(v)) => (v * 1e9).round() / 1e9,
            other => panic!("{k} {code}: {other:?}"),
        };
        let on = Some(XDataValue::Integer16(1));
        // DIMTOL 71, DIMLIM 72, DIMTP 47, DIMTM 48, DIMTDEC 272.
        assert_eq!((has(0, 71), has(0, 72)), (on.clone(), None));
        assert_eq!((real(0, 47), real(0, 48)), (0.1, 0.1));
        assert_eq!((real(1, 47), real(1, 48)), (0.1, 0.025));
        assert_eq!(has(1, 272), None, "to the places Drift writes it with");
        assert_eq!((has(2, 71), has(2, 72)), (None, on.clone()));
        assert_eq!((has(3, 71), real(3, 47)), (on.clone(), 0.5), "in degrees");
        // DIMTFAC: ± is as tall as the value, the others are the style's size.
        assert_eq!((real(0, 146), real(3, 146)), (1.0, 1.0));
        assert_eq!((has(1, 146), has(2, 146)), (None, None));
    }
}

/// A named style is one of its own name; what a dimension has besides is its own.
#[test]
fn named_styles_and_own_settings() {
    let drawing_style = DraftStyle::default();
    let named = DraftStyle {
        text_height: 5.0,
        ..drawing_style
    };
    let dims = vec![
        Dimension {
            named: Some(("Big: text".into(), named)),
            style: named,
            ..dimension(kinds()[0].0)
        },
        Dimension {
            named: Some(("Big: text".into(), named)),
            style: DraftStyle {
                arrow: ArrowStyle::Dot,
                arrow_far: Some(ArrowStyle::Closed),
                ..named
            },
            place: TextPlace::Off { leader: false },
            ..dimension(kinds()[0].0)
        },
        Dimension {
            style: DraftStyle {
                angles: AngleFormat::Dms,
                ..drawing_style
            },
            ..dimension(kinds()[5].0)
        },
    ];
    let d = drawing(drawing_style, Units::default(), dims);
    for doc in both(&d, DxfUnits::MM) {
        let back = dimensions(&doc);
        assert_eq!(back[0].base().style_name, "Big_ text");
        assert!(near(doc.dim_styles.get("Big_ text").unwrap().dimtxt, 5.0));
        assert!(own(&back[0]).is_empty());
        let codes = |k: usize| {
            own(&back[k])
                .into_iter()
                .map(|(c, _)| c)
                .collect::<Vec<_>>()
        };
        // DIMTMOVE and the first head; the second is the style's closed one.
        assert_eq!(codes(1), [279, 343]);
        assert!(back[1].base().text_user_positioned);
        // Level text (DIMTIH, DIMTOH, DIMTAD), degrees, minutes and seconds, and its text kept
        // midway (DIMTIX).
        assert_eq!(codes(2), [73, 74, 77, 79, 174, 179, 275]);
    }
}

/// What CAD has nothing to hold isn't a dimension: it stays as it is drawn.
#[test]
fn what_measures_nothing_is_only_drawn() {
    let flat = Measures::Angle {
        a: [v(0.0, 0.0), v(10.0, 0.0)],
        b: [v(0.0, 5.0), v(10.0, 5.0)],
        arc: v(5.0, 2.0),
    };
    let nowhere = Measures::Linear {
        from: v(1.0, 1.0),
        to: v(1.0, 1.0),
        line: v(1.0, 5.0),
        turn: None,
    };
    let dims = vec![dimension(flat), dimension(nowhere), dimension(kinds()[0].0)];
    let d = drawing(DraftStyle::default(), Units::default(), dims);
    assert_eq!((d.dims.list.len(), d.dims.drawn), (1, 2));
    for doc in both(&d, DxfUnits::MM) {
        assert_eq!(dimensions(&doc).len(), 1);
        let texts = doc
            .entities()
            .filter(|e| matches!(e, EntityType::Text(_)))
            .count();
        assert_eq!(texts, 3);
    }
}

/// In inches and feet the lengths' marks go in the style; an angle has its own.
#[test]
fn an_angle_has_no_mark_of_a_length() {
    for length in [
        LengthFormat::Inch,
        LengthFormat::Foot,
        LengthFormat::FractionalInch,
    ] {
        let units = Units {
            length,
            ..Units::metric()
        };
        let dims = vec![dimension(kinds()[0].0), dimension(kinds()[5].0)];
        let d = drawing(DraftStyle::default(), units, dims);
        for doc in both(&d, DxfUnits::of(&units)) {
            assert!(!doc.dim_styles.get("Drift").unwrap().dimpost.is_empty());
            let back = dimensions(&doc);
            assert!(own(&back[0]).is_empty());
            let post = own(&back[1]).into_iter().find(|(c, _)| *c == 3);
            assert_eq!(post, Some((3, XDataValue::String(String::new()))));
        }
    }
}

/// Tolerances are written to the places Drift writes them with, not all they come to in
/// another unit.
#[test]
fn a_tolerance_has_the_places_it_is_drawn_with() {
    let of = |k: usize, tolerance, style| Dimension {
        note: DimNote {
            tolerance,
            ..DimNote::default()
        },
        style,
        ..dimension(kinds()[k].0)
    };
    let place = |doc: &CadDocument, k: usize, code: i16| {
        let own = own(&dimensions(doc)[k]);
        own.into_iter().find(|(c, _)| *c == code).map(|(_, v)| v)
    };
    let to = |n| Some(XDataValue::Integer16(n));
    let inches = Units {
        length: LengthFormat::Inch,
        decimals: 3,
        ..Units::metric()
    };
    let base = DraftStyle::default();
    let limits = |t| Tolerance::Limits { upper: t, lower: t };
    let dims = vec![
        // ±0.1 mm is ±0.004": three places, as the style has.
        of(0, Tolerance::Symmetric(0.1), base),
        of(0, limits(0.1), base),
    ];
    for doc in both(&drawing(base, inches, dims), DxfUnits::of(&inches)) {
        for k in [0, 1] {
            assert_eq!((place(&doc, k, 271), place(&doc, k, 272)), (None, None));
        }
    }
    // An angle's places are DIMADEC (179), and finer limits take the value's with them.
    let fine = DraftStyle {
        decimals: Some(1),
        ..base
    };
    let dms = DraftStyle {
        angles: AngleFormat::Dms,
        decimals: Some(8),
        ..base
    };
    let dims = vec![
        of(5, limits(0.25), fine),
        of(5, Tolerance::Symmetric(0.01), dms),
    ];
    for doc in both(&drawing(base, Units::metric(), dims), DxfUnits::MM) {
        assert_eq!(place(&doc, 0, 272), to(2));
        // (The style's own two places, so not said again.)
        assert_eq!(place(&doc, 0, 179), None);
        assert_eq!((place(&doc, 1, 179), place(&doc, 1, 272)), (to(8), to(8)));
    }
    // In fractions, one too fine for any is to the finest there is, not nothing.
    let arch = Units::architectural();
    let dims = vec![
        of(0, Tolerance::Symmetric(0.1), base),
        // (±1/16" as Drift writes it, and limits to the drawing's sixteenths.)
        of(0, Tolerance::Symmetric(2.0), base),
        of(0, limits(25.4 / 16.0), base),
    ];
    for doc in both(&drawing(base, arch, dims), DxfUnits::of(&arch)) {
        assert_eq!(place(&doc, 0, 272), to(8));
        for k in [1, 2] {
            assert_eq!((place(&doc, k, 271), place(&doc, k, 272)), (None, None));
        }
    }
}

/// An ordinate's own gap (DIMEXO), and the rest of what it has of its own.
fn gap_and_rest(d: &Cad) -> (f64, Vec<(i16, XDataValue)>) {
    let mut own = own(d);
    let (code, XDataValue::Real(gap)) = own.remove(0) else {
        panic!("no gap first")
    };
    assert_eq!(code, 42);
    (gap, own)
}

/// Drift writes no alternate units on an ordinate.
#[test]
fn an_ordinate_has_no_alternate_units() {
    let style = DraftStyle {
        alt_units: Some(LengthFormat::Inch),
        ..DraftStyle::default()
    };
    let dims = [0, 6].map(|k| Dimension {
        style,
        ..dimension(kinds()[k].0)
    });
    let d = drawing(style, Units::default(), dims.into());
    for doc in both(&d, DxfUnits::MM) {
        let back = dimensions(&doc);
        assert!(own(&back[0]).is_empty());
        let int = XDataValue::Integer16;
        // (DIMTAD: the text is at the leader's end, not over it.)
        // (DIMEXO: the leader's own gap.)
        let (gap, rest) = gap_and_rest(&back[1]);
        assert!(near(gap, 4.0 * 25.4 / 96.0), "{gap}");
        assert_eq!(rest, [(77, int(0)), (170, int(0))]);
    }
}

/// Where the text goes, and the lines over and under the value, on the side of the dimension
/// line they are on.
#[test]
fn text_goes_where_the_style_has_it() {
    for (text_at, tad, level, said) in [
        (DimTextAt::Above, 1, false, "A\\P<>\\XB"),
        (DimTextAt::Below, 4, false, "A\\X<>\\PB"),
        (DimTextAt::InLine, 0, false, "A\\P<>\\PB"),
        (DimTextAt::Horizontal, 0, true, "A\\P<>\\PB"),
    ] {
        let style = DraftStyle {
            text_at,
            ..DraftStyle::default()
        };
        let with = |k: usize| Dimension {
            style,
            note: DimNote {
                above: "A".into(),
                below: "B".into(),
                ..DimNote::default()
            },
            ..dimension(kinds()[k].0)
        };
        // (A radius's text is level, all of it together, whatever the style.)
        let d = drawing(style, Units::default(), vec![with(0), with(3)]);
        for doc in both(&d, DxfUnits::MM) {
            let s = doc.dim_styles.get("Drift").unwrap();
            assert_eq!((s.dimtad, s.dimtih, s.dimtoh), (tad, level, level));
            let texts: Vec<_> = dimensions(&doc)
                .iter()
                .map(|d| d.base().text_override().unwrap_or("").to_owned())
                .collect();
            assert_eq!(texts, [said, "A\\P<>\\PB"], "{text_at:?}");
        }
    }
}

/// Which extension lines there are, how long, and the lines' weight: as the drawing has them in
/// the style, or as a dimension's own.
#[test]
fn lines_are_as_the_style_has_them() {
    let plain = DraftStyle::default();
    let other = DraftStyle {
        extensions: ExtensionLines::End,
        extension_length: 8.0,
        line_weight: drift_core::LineWeight(50),
        ..plain
    };
    let of = |style| Dimension {
        style,
        ..dimension(kinds()[0].0)
    };
    for doc in both(
        &drawing(other, Units::default(), vec![of(other)]),
        DxfUnits::MM,
    ) {
        let s = doc.dim_styles.get("Drift").unwrap();
        assert_eq!((s.dimse1, s.dimse2, s.dimfxlon), (true, false, true));
        assert!(near(s.dimfxl, 8.0));
        assert_eq!((s.dimlwd, s.dimlwe), (50, 50));
        let h = &doc.header;
        assert_eq!((h.dim_suppress_ext1, h.dim_suppress_ext2), (true, false));
        assert!(h.dim_fixed_ext_line_on && near(h.dim_fixed_ext_line_length, 8.0));
        assert!(own(&dimensions(&doc)[0]).is_empty());
    }
    let hair = DraftStyle {
        line_weight: drift_core::LineWeight::HAIRLINE,
        ..plain
    };
    let dims = vec![of(plain), of(other), of(hair)];
    for doc in both(&drawing(plain, Units::default(), dims), DxfUnits::MM) {
        let back = dimensions(&doc);
        assert!(own(&back[0]).is_empty());
        let int = XDataValue::Integer16;
        assert_eq!(
            own(&back[1]),
            [
                (49, XDataValue::Real(8.0)),
                (75, int(1)),
                (290, int(1)),
                (371, int(50)),
                (372, int(50)),
            ]
        );
        assert_eq!(own(&back[2]), [(371, int(13)), (372, int(13))]);
    }
}

/// An ordinate is drawn one way, whatever the drawing's dimensions are like.
#[test]
fn an_ordinate_has_no_lines_of_the_styles() {
    let style = DraftStyle {
        extensions: ExtensionLines::None,
        extension_length: 8.0,
        line_weight: drift_core::LineWeight(50),
        text_at: DimTextAt::Horizontal,
        ..DraftStyle::default()
    };
    let dims = vec![Dimension {
        style,
        ..dimension(kinds()[6].0)
    }];
    for doc in both(&drawing(style, Units::default(), dims), DxfUnits::MM) {
        let int = XDataValue::Integer16;
        let (_, own) = gap_and_rest(&dimensions(&doc)[0]);
        let want = [
            (73, 0),
            (74, 0),
            (75, 0),
            (76, 0),
            (290, 0),
            (371, -2),
            (372, -2),
        ];
        assert_eq!(own, want.map(|(code, v)| (code, int(v))));
    }
}

/// Fixed extension lines are in the file's units, and the drawing's own variables agree with
/// the style.
#[test]
fn a_file_in_inches_has_its_lines_in_inches() {
    let units = Units::architectural();
    let style = DraftStyle {
        extension_length: 25.4,
        line_weight: drift_core::LineWeight(50),
        text_at: DimTextAt::Below,
        ..DraftStyle::default()
    };
    let dims = vec![Dimension {
        style,
        ..dimension(kinds()[0].0)
    }];
    for doc in both(&drawing(style, units, dims), DxfUnits::of(&units)) {
        let (s, h) = (doc.dim_styles.get("Drift").unwrap(), &doc.header);
        assert!(s.dimfxlon && near(s.dimfxl, 1.0), "{}", s.dimfxl);
        assert!(near(h.dim_fixed_ext_line_length, 1.0));
        assert_eq!((s.dimtad, h.dim_text_above), (4, 4));
        assert_eq!((h.dim_line_weight, h.dim_ext_line_weight), (50, 50));
    }
}

/// Only an angle's text is kept where CAD would move it for want of room, and only if it is
/// midway: a straight dimension's Drift moves itself.
#[test]
fn an_angles_text_stays_midway() {
    let of = |k: usize, place| Dimension {
        place,
        ..dimension(kinds()[k].0)
    };
    let dims = vec![
        of(0, TextPlace::Middle),
        of(5, TextPlace::Middle),
        of(5, TextPlace::Moved),
    ];
    let d = drawing(DraftStyle::default(), Units::default(), dims);
    for doc in both(&d, DxfUnits::MM) {
        let kept = dimensions(&doc)
            .iter()
            .map(|d| own(d).contains(&(174, XDataValue::Integer16(1))))
            .collect::<Vec<_>>();
        assert_eq!(kept, [false, true, false]);
        assert!(!doc.dim_styles.get("Drift").unwrap().dimtix);
    }
}

/// Heads of three or four corners are SOLIDs in a dimension's block, their corners as a SOLID
/// has them, in the order they are drawn; other fills, and those of no dimension, are hatches.
#[test]
fn heads_are_solids() {
    let dims = vec![dimension(kinds()[0].0)];
    let mut d = drawing(DraftStyle::default(), Units::default(), dims);
    let fill = |ring: Vec<DVec2>| {
        let mut one = Drawing::new(v(1.0, 1.0));
        let triangles = (2..ring.len())
            .map(|k| [ring[0], ring[k - 1], ring[k]])
            .collect();
        let prim = Prim::Fill {
            rings: vec![ring],
            triangles,
            mask: false,
        };
        one.push(LAYER, Pen::new(0.18), prim);
        one.items.pop().unwrap()
    };
    let head = vec![v(0.0, 0.0), v(3.0, 1.0), v(3.0, -1.0)];
    let square = vec![v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)];
    let dart = vec![v(0.0, 0.0), v(3.0, 1.0), v(2.0, 0.0), v(3.0, -1.0)];
    let dot = (0..12).map(|k| DVec2::from_angle(f64::from(k) * FRAC_PI_2 / 3.0));
    let at = d.dims.list[0].items.end;
    let heads = [head.clone(), square, dart, dot.collect()].map(fill);
    d.items.splice(at..at, heads);
    d.dims.list[0].items.end += 4;
    d.items.push(fill(head));
    for doc in both(&d, DxfUnits::MM) {
        let block = doc.block_records.iter();
        let block = block
            .filter(|b| b.name.starts_with("*D"))
            .map(|b| b.handle)
            .collect::<Vec<_>>();
        assert_eq!(block.len(), 1);
        let (inside, outside): (Vec<_>, Vec<_>) = doc
            .entities()
            .partition(|e| block.contains(&e.common().owner_handle));
        let kinds: Vec<_> = inside
            .iter()
            .map(|e| match e {
                EntityType::Solid(s) => {
                    let c = [
                        s.first_corner,
                        s.second_corner,
                        s.third_corner,
                        s.fourth_corner,
                    ];
                    format!("{:?}", c.map(|c| (c.x as i32, c.y as i32)))
                }
                EntityType::Hatch(_) => "hatch".to_owned(),
                _ => "other".to_owned(),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "other",
                "other",
                "[(0, 0), (3, 1), (3, -1), (3, -1)]",
                "[(0, 0), (1, 0), (0, 1), (1, 1)]",
                "hatch",
                "hatch",
            ]
        );
        assert!(outside.iter().any(|e| matches!(e, EntityType::Hatch(_))));
        assert!(!outside.iter().any(|e| matches!(e, EntityType::Solid(_))));
    }
}

/// An angle about a point is a three point one: its points in their own order, and what it measures
/// round to 360°, which the CAD library's own measuring stops short of at 180.
#[test]
fn a_point_angle_is_a_three_point_dimension() {
    let at = v(120.0, -40.0);
    let way = |degrees: f64, out: f64| at + DVec2::from_angle(degrees.to_radians()) * out;
    let inches = DxfUnits::of(&Units::architectural());
    for degrees in [0.0, 60.0, 180.0, 210.0, 300.0] {
        let (a, b) = (way(20.0, 30.0), way(20.0 + degrees, 70.0));
        let arc = way(20.0 + degrees / 2.0, 50.0);
        let mut dim = dimension(Measures::PointAngle { at, a, b, arc });
        dim.note.tolerance = Tolerance::Symmetric(0.5);
        let d = drawing(DraftStyle::default(), Units::default(), vec![dim]);
        assert_eq!((d.dims.list.len(), d.dims.drawn), (1, 0), "{degrees}");
        for units in [DxfUnits::MM, inches] {
            for doc in both(&d, units) {
                let back = dimensions(&doc);
                let [Cad::Angular3Pt(d)] = &back[..] else {
                    panic!("{degrees}: {back:?}")
                };
                let points = [
                    (d.angle_vertex, at),
                    (d.first_point, a),
                    (d.second_point, b),
                    (d.definition_point, arc),
                ];
                for (is, want) in points {
                    let want = want / units.mm_per_unit;
                    assert!(near(is.x, want.x) && near(is.y, want.y), "{is:?} {want}");
                }
                let reads = d.base.actual_measurement.to_degrees();
                assert!((reads - degrees).abs() < 1e-9, "{reads} for {degrees}");
                assert_eq!(d.base.text_override().unwrap_or(""), "", "the value alone");
                assert_eq!(d.base.style_name, "Drift");
                assert!(doc.block_records.get(&d.base.block_name).is_some());
            }
        }
    }
}
