//! Hatches as Illustrator's pattern swatches: out as one path filled with a swatch of the
//! pattern's name, and back as the same hatch, from Drift's own file and from what Illustrator
//! 2026 made of one (saved as version 8 and as its own form, cut down as those in
//! `illustrator_files.rs` are).

use drift_core::{Bounds, DVec2, Document, Fill, FillKind, Hatch, LineWeight, Rgb};
use drift_draft::page::{Drawing, HatchPrim, Item, Pen, Prim};
use drift_draft::{PatLine, Pattern, Placement, find, swatch, to_pat};
use drift_geom::regions::{Edge, Loop, Region};
use drift_io::dxf::{DxfImport, ImportReport, add_to_document};
use drift_io::vector::{ImportOptions, to_import};
use drift_io::{ai, pdf_import};

const RED: Rgb = Rgb([200, 0, 0]);

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn placement(scale: f64, angle: f64, origin: DVec2) -> Placement {
    Placement {
        scale,
        angle,
        origin,
    }
}

fn hatch(region: Region, pattern: &Pattern, at: Placement) -> Item {
    Item {
        layer: "Walls".into(),
        pen: Pen::new(0.25).with_color(RED),
        prim: Prim::Hatch(Box::new(HatchPrim {
            region,
            pattern: Some((pattern.clone(), at)),
            opacity: 1.0,
            paper: false,
            whole: true,
        })),
        clip: None,
        hatch: true,
        group: None,
    }
}

fn page(items: Vec<Item>) -> Drawing {
    let mut d = Drawing::new(v(210.0, 100.0));
    d.items = items;
    d
}

fn bytes(d: &Drawing) -> Vec<u8> {
    ai::write(d).unwrap().0
}

fn import(bytes: &[u8]) -> DxfImport {
    let art = if ai::is_postscript(bytes) {
        ai::read(bytes, "loose")
    } else {
        pdf_import::read_artwork(bytes, 1, "loose")
    };
    to_import(&art.unwrap(), &ImportOptions::default())
}

/// What comes into a drawing, whose own patterns are `custom`.
fn drawn(import: &DxfImport, custom: &str) -> (Document, ImportReport) {
    let mut doc = Document::new();
    doc.set_custom_patterns(custom.to_owned());
    let report = add_to_document(&mut doc, import);
    (doc, report)
}

fn fills(doc: &Document) -> Vec<Fill> {
    doc.fills().map(|(_, f)| f.clone()).collect()
}

fn hatch_of(f: &Fill) -> &Hatch {
    match &f.kind {
        FillKind::Hatch(h) => h,
        other => panic!("{other:?}"),
    }
}

/// Whether two origins of a pattern draw the same: some whole tiles apart.
fn same_place(name: &str, at: Placement, a: DVec2, b: DVec2) -> bool {
    let size = swatch::tile_size(find(name).unwrap()).unwrap() * at.scale;
    let by = DVec2::from_angle(-at.angle.to_radians()).rotate(a - b) / size;
    ((by - by.round()) * size).length() < 0.01
}

/// A page with ANSI31 at a scale and an angle comes back as that one hatch, with none of its
/// lines loose.
#[test]
fn a_hatch_goes_out_as_a_swatch_and_comes_back_a_hatch() {
    let ring = |r: f64, sweep: f64| Loop {
        edges: (0..2)
            .map(|k| Edge::Arc {
                center: v(50.0, 50.0),
                radius: r,
                start: f64::from(k) * sweep,
                sweep,
            })
            .collect(),
        sources: vec![0, 1],
    };
    let half = std::f64::consts::PI;
    let region = Region::from_loops(ring(30.0, half), vec![ring(10.0, -half)]);
    let at = placement(1.5, 20.0, v(3.0, 4.0));
    let file = bytes(&page(vec![hatch(region, find("ANSI31").unwrap(), at)]));
    let text = String::from_utf8(file.clone()).unwrap();
    assert!(text.contains("\r\n(Walls - HATCH) Ln\r\n"));
    let body = text.split("%%EndSetup").nth(1).unwrap();
    assert_eq!(body.matches(" p\r\n").count(), 1);
    assert_eq!(body.matches("S\r\n").count(), 0, "a line drawn loose");
    // In the Swatches panel too.
    assert_eq!(text.matches("%AI3_BeginPattern: (ANSI31)").count(), 1);
    assert!(text.contains("[1 0 0 1 0 0] p\r\n(ANSI31)\r\nPc\r\nPB\r\n%AI5_EndPalette"));

    let import = import(&file);
    assert!(import.entities.is_empty(), "{:?}", import.entities);
    assert_eq!(import.hatches.len(), 1);
    assert_eq!(import.hatches[0].loops.len(), 2);
    let (doc, report) = drawn(&import, "");
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    let [fill] = &fills(&doc)[..] else {
        panic!("{:?}", fills(&doc));
    };
    let h = hatch_of(fill);
    assert_eq!(
        (h.pattern.as_str(), h.scale, h.angle),
        ("ANSI31", 1.5, 20.0)
    );
    assert_eq!((h.origin, h.model), (v(3.0, 4.0), true));
    assert_eq!((fill.color, fill.weight), (Some(RED), Some(LineWeight(25))));
}

/// A drawing brought in at 1 : 50 has its hatches fifty times the size, their lines as heavy.
#[test]
fn a_hatch_comes_in_at_the_drawings_scale() {
    let region = Region::rectangle(v(10.0, 10.0), v(60.0, 60.0));
    let at = placement(1.0, 0.0, v(3.0, 4.0));
    let file = bytes(&page(vec![hatch(region, find("GRID").unwrap(), at)]));
    let options = ImportOptions {
        scale: 50.0,
        ..ImportOptions::default()
    };
    let art = ai::read(&file, "loose").unwrap();
    let (doc, _) = drawn(&to_import(&art, &options), "");
    let fill = &fills(&doc)[0];
    let h = hatch_of(fill);
    assert_eq!((h.scale, h.origin), (50.0, v(150.0, 200.0)));
    assert_eq!(fill.weight, Some(LineWeight(25)));
}

/// Every built-in pattern with a tile comes back as itself; those without go out as lines.
#[test]
fn every_pattern_comes_back_or_goes_out_as_lines() {
    let at = placement(0.5, 0.0, v(1.0, 2.0));
    let region = || Region::rectangle(v(10.0, 10.0), v(60.0, 60.0));
    for p in drift_draft::builtin() {
        let file = bytes(&page(vec![hatch(region(), p, at)]));
        // (A finish drawn at half its real size has a tile larger than any written.)
        let whole = swatch::tile_size(p).is_some_and(|s| s.max_element() * 0.5 < 1524.0);
        if !whole {
            // (Enough of it to show a line: stone is drawn at its real size.)
            let side = p.max_spacing().max(10.0) * 2.0;
            let large = Region::rectangle(v(10.0, 10.0), v(10.0 + side, 10.0 + side));
            let file = bytes(&page(vec![hatch(large, p, at)]));
            let text = String::from_utf8_lossy(&file);
            assert!(text.contains(" L\r\nS\r\n"), "{}", p.name);
            assert!(!text.contains("BeginPattern"), "{}", p.name);
            continue;
        }
        let import = import(&file);
        assert!(import.entities.is_empty(), "{}", p.name);
        let (doc, _) = drawn(&import, "");
        let fill = &fills(&doc)[0];
        let h = hatch_of(fill);
        assert_eq!((&h.pattern, h.scale), (&p.name, 0.5));
        assert_eq!((h.angle, h.origin), (0.0, v(1.0, 2.0)), "{}", p.name);
        assert_eq!(fill.weight, Some(LineWeight(25)), "{}", p.name);
    }
}

/// CONCRETE, whose lines repeat over no rectangle, is lines as it always was.
#[test]
fn a_pattern_that_is_no_tile_goes_out_as_lines() {
    let concrete = find("CONCRETE").unwrap();
    assert_eq!(swatch::tile_size(concrete), None);
    let region = Region::rectangle(v(10.0, 10.0), v(60.0, 60.0));
    let d = page(vec![hatch(
        region,
        concrete,
        placement(1.0, 0.0, v(0.0, 0.0)),
    )]);
    let text = String::from_utf8(bytes(&d)).unwrap();
    assert!(!text.contains("BeginPattern") && !text.contains("BeginPalette"));
    assert!(import(text.as_bytes()).entities.len() > 50);
}

/// One pattern at two sizes and in two colours is three swatches, each found again; a second
/// hatch like one there is uses its swatch.
#[test]
fn hatches_that_look_different_are_swatches_of_their_own() {
    let ansi31 = find("ANSI31").unwrap();
    let area = |k: f64| Region::rectangle(v(10.0 + k * 40.0, 10.0), v(40.0 + k * 40.0, 60.0));
    let at = |scale| placement(scale, 0.0, v(0.0, 0.0));
    let mut items: Vec<Item> = [1.0, 2.0, 1.0, 1.0]
        .into_iter()
        .enumerate()
        .map(|(k, scale)| hatch(area(k as f64), ansi31, at(scale)))
        .collect();
    items[2].pen.color = Rgb([0, 0, 0]);
    let file = bytes(&page(items));
    let text = String::from_utf8_lossy(&file);
    assert_eq!(text.matches("%AI3_BeginPattern").count(), 3);
    assert!(text.contains("%AI3_BeginPattern: (ANSI31 \\(3\\))"));
    let (doc, _) = drawn(&import(&file), "");
    let found: Vec<_> = fills(&doc)
        .iter()
        .map(|f| (hatch_of(f).pattern.clone(), hatch_of(f).scale, f.color))
        .collect();
    let of = |scale, color| ("ANSI31".to_owned(), scale, Some(color));
    let black = Rgb([0, 0, 0]);
    assert_eq!(
        found,
        [of(1.0, RED), of(2.0, RED), of(1.0, black), of(1.0, RED)]
    );
}

/// A hatch a view's frame cuts is one path still, cut to the frame, with the pattern where it
/// was.
#[test]
fn a_hatch_seen_through_a_frame_is_cut_to_it() {
    let area = Region::rectangle(v(10.0, 10.0), v(90.0, 90.0));
    let mut item = hatch(
        area,
        find("ANSI37").unwrap(),
        placement(1.0, 0.0, v(0.0, 0.0)),
    );
    item.clip = Some(Bounds {
        min: v(30.0, 30.0),
        max: v(60.0, 50.0),
    });
    let mut d = page(vec![item]);
    d.crop_to_windows();
    assert!(matches!(
        d.items[..],
        [Item {
            prim: Prim::Hatch(_),
            ..
        }]
    ));
    let import = import(&bytes(&d));
    let mut points = Vec::new();
    for edge in import.hatches[0].loops.iter().flatten() {
        edge.flatten_into(0.01, &mut points);
    }
    let lo = points.iter().copied().reduce(DVec2::min).unwrap();
    let hi = points.iter().copied().reduce(DVec2::max).unwrap();
    // (To within what the page is cut to: it has no mask over it to trim it finer.)
    let edge = 2.0 * drift_draft::crop::EDGE;
    assert!(lo.distance(v(30.0, 30.0)) < edge && hi.distance(v(60.0, 50.0)) < edge);
    let (doc, _) = drawn(&import, "");
    assert_eq!(hatch_of(&fills(&doc)[0]).pattern, "ANSI37");
}

/// A pattern of the drawing's own comes back where the drawing has it, and is grey (and said to
/// be) where it doesn't. So is a swatch of a Drift pattern's name that isn't its tile.
#[test]
fn only_a_pattern_the_drawing_has_comes_back() {
    let own = |spacing: f64| Pattern {
        name: "STUDIO".into(),
        description: String::new(),
        group: String::new(),
        model: false,
        lines: vec![PatLine {
            angle: 30.0,
            origin: DVec2::ZERO,
            delta: v(0.0, spacing),
            dashes: Vec::new(),
        }],
        tile: None,
    };
    let area = || Region::rectangle(v(10.0, 10.0), v(90.0, 90.0));
    let at = placement(2.0, 10.0, v(1.0, 1.0));
    let file = import(&bytes(&page(vec![hatch(area(), &own(4.0), at)])));
    let (doc, report) = drawn(&file, &to_pat(&[own(4.0)]));
    let h = hatch_of(&fills(&doc)[0]).clone();
    assert_eq!(
        (h.pattern.as_str(), h.scale, h.angle),
        ("STUDIO", 2.0, 10.0)
    );
    assert!(report.notes.is_empty(), "{:?}", report.notes);

    let (doc, report) = drawn(&file, "");
    let grey = |doc: &Document| {
        let fill = &fills(doc)[0];
        assert_eq!(fill.kind, FillKind::Solid);
        assert_eq!(fill.color, Some(Rgb([128, 128, 128])));
    };
    grey(&doc);
    assert!(report.notes[0].contains("(STUDIO)"), "{:?}", report.notes);

    // A tile twice as wide as ANSI31's for its height.
    let text = String::from_utf8(bytes(&page(vec![hatch(
        area(),
        find("ANSI31").unwrap(),
        placement(1.0, 0.0, v(0.0, 0.0)),
    )])))
    .unwrap();
    let other = text.replace("(ANSI31) 0 0 12.727922", "(ANSI31) 0 0 25.455844");
    assert_ne!(text, other);
    grey(&drawn(&import(other.as_bytes()), "").0);
}

/// What Illustrator 2026 made of a Drift export: the first hatch as it was, the second scaled
/// to twice the size and turned by 30° about its middle, the third turned a quarter with its
/// shape, the fourth mirrored and the fifth stretched.
#[test]
fn hatches_come_back_from_a_file_illustrator_saved_again() {
    for file in [
        &include_bytes!("fixtures/illustrator-8-hatches.ai")[..],
        &include_bytes!("fixtures/illustrator-2026-hatches.ai")[..],
    ] {
        let import = import(file);
        assert!(import.entities.is_empty());
        let (doc, report) = drawn(&import, "");
        let fills = fills(&doc);
        assert_eq!(fills.len(), 5);

        let first = hatch_of(&fills[0]);
        let same = (
            first.pattern.as_str(),
            first.scale,
            first.angle,
            first.origin,
        );
        assert_eq!(same, ("ANSI31", 1.5, 20.0, v(3.0, 4.0)));
        assert_eq!(fills[0].color, Some(RED));
        assert_eq!(fills[0].weight, Some(LineWeight(25)));

        // About the middles of their shapes, from an origin at zero.
        let edited = |k: usize, name: &str, scale: f64, angle: f64, middle: DVec2| {
            let h = hatch_of(&fills[k]);
            assert_eq!((h.pattern.as_str(), h.scale, h.angle), (name, scale, angle));
            let turned = DVec2::from_angle(angle.to_radians()).rotate(-middle * scale);
            let at = placement(scale, angle, middle + turned);
            assert!(
                same_place(name, at, h.origin, at.origin),
                "{name}: {} for {}",
                h.origin,
                at.origin
            );
            assert!(h.origin.distance(middle) < 100.0 * 10.0, "{}", h.origin);
        };
        edited(1, "ANSI31", 2.0, 30.0, v(65.0, 50.0));
        edited(2, "HONEYCOMB", 1.0, 90.0, v(105.0, 50.0));
        // (Its lines are twice as wide, as Illustrator draws them.)
        assert_eq!(fills[1].weight, Some(LineWeight(25)));

        assert_eq!(
            (&fills[3].kind, &fills[4].kind),
            (&FillKind::Solid, &FillKind::Solid)
        );
        let note = report.notes.iter().find(|n| n.contains("flat grey"));
        assert!(note.unwrap().contains("mirrored"), "{:?}", report.notes);
    }
}

/// Swatches cut short, or with nothing or nonsense in them, are read as far as they go: what
/// they fill comes in grey, and nothing panics.
#[test]
fn a_broken_swatch_is_grey() {
    let region = Region::rectangle(v(10.0, 10.0), v(60.0, 60.0));
    let at = placement(1.0, 0.0, v(0.0, 0.0));
    let file = bytes(&page(vec![hatch(region, find("ANSI31").unwrap(), at)]));
    let text = String::from_utf8(file).unwrap();
    let tile = "(ANSI31) 0 0 12.727922 12.727922 [";
    let fill = "0 0 1 1 0 0 0 0 0 [1 0 0 1 0 0] p\r\n28";
    assert!(text.contains(tile) && text.contains(fill));
    for (from, to) in [
        (tile, "(ANSI31) 0 0 12.727922 ["),
        (tile, "(ANSI31) 0 0 0 0 ["),
        (tile, "(ANSI31) 0 0 -12.727922 -12.727922 ["),
        (tile, "(ANSI31) 0 0 nan inf ["),
        (tile, "(ANSI31) 0 0 1e300 1e300 ["),
        (tile, "(ANSI31"),
        (tile, "ANSI31 0 0 12.727922 12.727922 ["),
        (fill, "0 0 1 1 0 0 0 0 0 [0 0 0 0 0 0] p\r\n28"),
        (fill, "0 0 1 1 0 0 0 0 0 [1 0 0] p\r\n28"),
        (fill, "0 0 1 1 0 0 0 0 0 [1e300 0 0 1e300 1e300 0] p\r\n28"),
        (fill, "0 0 1 1 45 0 0 0 0 [1 0 0 1 0 0] p\r\n28"),
        (fill, "[1 0 0 1 0 0] p\r\n28"),
        (fill, "p\r\n28"),
    ] {
        let import = import(text.replace(from, to).as_bytes());
        let (doc, _) = drawn(&import, "");
        let fills = fills(&doc);
        assert_eq!(fills.len(), 1, "{to}");
        assert_eq!(fills[0].kind, FillKind::Solid, "{to}");
    }
    for file in [
        &include_bytes!("fixtures/illustrator-8-hatches.ai")[..],
        text.as_bytes(),
    ] {
        for end in (20..file.len()).step_by(97) {
            if let Ok(art) = ai::read(&file[..end], "loose") {
                drawn(&to_import(&art, &ImportOptions::default()), "");
            }
        }
    }
}
