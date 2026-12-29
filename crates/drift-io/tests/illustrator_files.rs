//! Files Illustrator itself saved (Illustrator 2026: as version 8, as Illustrator CS and CS3,
//! and as its own without the PDF copy), read by Drift. They are throwaway drawings made for
//! this, cut down: Adobe's prolog, the swatches, the thumbnail and the fonts are taken out of
//! them, the PDF around the newer ones is only a page, and every layer is as Illustrator wrote
//! it.

use drift_core::{DVec2, Rgb, Shape, TextAlign};
use drift_io::vector::{Artwork, Painted, Seg, shapes_of};
use drift_io::{ai, pdf_import};

const DRAWING: &[u8] = include_bytes!("fixtures/illustrator-8.ai");
const TEXT: &[u8] = include_bytes!("fixtures/illustrator-8-text.ai");
/// The same drawing without its PDF copy: plain, and packed as Illustrator does by default.
const OWN: &[u8] = include_bytes!("fixtures/illustrator-2026.ai");
const OWN_PACKED: &[u8] = include_bytes!("fixtures/illustrator-2026-packed.ai");
/// As Illustrator CS, with a PDF copy that has no layers.
const CS: &[u8] = include_bytes!("fixtures/illustrator-cs.ai");
/// Text of every kind, as Illustrator 2026 and CS3 (packed the older way).
const OWN_TEXT: &[u8] = include_bytes!("fixtures/illustrator-2026-text.ai");
const CS3_TEXT: &[u8] = include_bytes!("fixtures/illustrator-cs3-text.ai");
/// Images, symbols, effects, gradients and two artboards; and hidden and locked things.
const OBJECTS: &[u8] = include_bytes!("fixtures/illustrator-2026-objects.ai");
const HIDDEN: &[u8] = include_bytes!("fixtures/illustrator-2026-hidden.ai");
/// Clipping masks of every kind, as Illustrator 2026 (last in their groups) and as version 8
/// (first).
const MASKS: &[u8] = include_bytes!("fixtures/illustrator-2026-masks.ai");
const MASKS_8: &[u8] = include_bytes!("fixtures/illustrator-8-masks.ai");

fn on<'a>(art: &'a Artwork, layer: &str) -> Vec<&'a Painted> {
    art.paths.iter().filter(|p| p.layer == layer).collect()
}

/// Where a shape is, to the four places of a point Illustrator writes.
fn near(a: DVec2, x: f64, y: f64) -> bool {
    a.distance(DVec2::new(x, y)) < 1e-3
}

/// The corners of the box a path is in.
fn bounds(p: &Painted) -> [f64; 4] {
    let points = || {
        p.subpaths
            .iter()
            .flat_map(|s| std::iter::once(s.start).chain(s.segs.iter().map(Seg::end)))
    };
    let lo = points().reduce(DVec2::min).unwrap();
    let hi = points().reduce(DVec2::max).unwrap();
    [lo.x, lo.y, hi.x, hi.y]
}

fn is_box(p: &Painted, wanted: [f64; 4]) -> bool {
    bounds(p)
        .iter()
        .zip(wanted)
        .all(|(a, b)| (a - b).abs() < 1e-3)
}

#[test]
fn a_drawing_comes_in_as_it_was_drawn() {
    assert!(ai::is_postscript(DRAWING));
    check(&ai::read(DRAWING, "loose").unwrap());
}

#[test]
fn a_file_without_its_pdf_copy_comes_in_the_same() {
    for file in [OWN, OWN_PACKED] {
        let art = pdf_import::read_artwork(file, 1, "loose").unwrap();
        check(&art);
        // As an underlay: what shows (nothing hidden), in points.
        let page = pdf_import::read_page(file, 1).unwrap();
        assert!((page.size - DVec2::new(841.89, 595.276)).length() < 1e-2);
        assert_eq!(page.prims.len(), 20);
        assert!(!page.glyphs.is_empty());
        assert_eq!((page.skipped_text, page.skipped_images), (0, 0));
    }
    assert_eq!(
        pdf_import::read_artwork(OWN, 1, "loose"),
        pdf_import::read_artwork(OWN_PACKED, 1, "loose")
    );
}

#[test]
fn a_file_whose_pdf_copy_has_no_layers_brings_them_from_illustrators_data() {
    let art = pdf_import::read_artwork(CS, 1, "loose").unwrap();
    check(&art);
    assert!(
        art.notes.iter().any(|n| n.contains("PDF copy has none")),
        "{:?}",
        art.notes
    );
    // An underlay is traced as the page shows it: its one line here.
    assert_eq!(pdf_import::read_page(CS, 1).unwrap().prims.len(), 1);
}

/// The drawing the samples hold, however it was saved.
fn check(art: &Artwork) {
    // Its page is the artboard (A4), so what was drawn at 10, 200 is there, and not half a
    // line's width off as by the artwork's bounding box.
    assert!((art.size - DVec2::new(297.0, 210.0)).length() < 1e-3);
    // Bottom first; a sublayer after its layer; two of one name kept apart.
    assert_eq!(
        art.layers,
        [
            "Outlines", "Fills", "Masked", "Notes", "Parent", "Child", "Twin", "Twin (2)",
            "No print", "Locked", "Hidden"
        ]
    );
    for (name, flags) in &art.layer_flags {
        assert_eq!(flags.visible, name != "Hidden", "{name}");
        assert_eq!(flags.locked, name == "Locked", "{name}");
        assert_eq!(flags.printable, name != "No print", "{name}");
    }

    let [line, rect, circle, pen, dashed] = on(art, "Outlines")[..] else {
        panic!("{:?}", on(art, "Outlines"));
    };
    assert!(near(line.subpaths[0].start, 10.0, 200.0));
    assert!(near(line.subpaths[0].segs[0].end(), 90.0, 200.0));
    assert!(rect.subpaths[0].closed && rect.subpaths[0].segs.len() == 3);
    match shapes_of(&circle.subpaths[0])[..] {
        [Shape::Circle { center, radius }] => {
            assert!(near(center, 140.0, 140.0), "{center:?}");
            assert!((radius - 50.0).abs() < 1e-3, "{radius}");
        }
        ref other => panic!("{other:?}"),
    }
    assert_eq!(circle.stroke.as_ref().unwrap().color, Rgb([255, 0, 0]));
    // An S is a curve, not a piece of a circle kilometres across.
    assert!(
        matches!(shapes_of(&pen.subpaths[0])[..], [Shape::Bezier { p }]
            if near(p[1], 30.0, 145.0) && near(p[2], 50.0, 95.0)),
        "{:?}",
        shapes_of(&pen.subpaths[0])
    );
    let dashes = &dashed.stroke.as_ref().unwrap().dashes;
    assert!((dashes[0] - 6.0 / 72.0 * 25.4).abs() < 1e-9 && dashes.len() == 2);

    // A fill with its hole, a solid one, then the gradient and the pattern as grey.
    let fills = on(art, "Fills");
    assert_eq!(fills[0].subpaths.len(), 2);
    let colors: Vec<_> = fills.iter().filter_map(|p| p.fill).collect();
    let grey = Rgb([128, 128, 128]);
    assert_eq!(
        colors,
        [Rgb([0, 160, 0]), Rgb([255, 128, 0]), grey, grey],
        "{fills:?}"
    );
    assert_eq!(fills.len(), 6);
    // A circle and a bar, cut to a square mask of 40 mm, as the PDF copy shows them.
    let [circle, bar] = on(art, "Masked")[..] else {
        panic!("{:?}", on(art, "Masked"));
    };
    assert!(is_box(circle, [20.0, 10.0, 60.0, 50.0]), "{circle:?}");
    assert!(is_box(bar, [20.0, 27.0, 60.0, 35.0]), "{bar:?}");
    assert_eq!((art.clipping.trimmed, art.clipping.whole), (2, 0));
    assert!(art.skipped.is_empty(), "{:?}", art.skipped);
    assert_eq!(on(art, "Child").len(), 1);

    // Each line of text whole, though Illustrator wrote "café" and "Turned" in pieces.
    let texts: Vec<_> = art.texts.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(texts, ["Ø6 thru", "café 1:50", "Turned 30"]);
    let turned = &art.texts[2];
    assert_eq!((turned.layer.as_str(), turned.angle), ("Notes", 30.0));
    assert!(near(art.texts[0].at, 200.0, 186.457), "{:?}", art.texts[0]);
    for t in &art.texts {
        assert!((t.size - 14.0 / 72.0 * 25.4).abs() < 1e-9, "{t:?}");
    }
}

#[test]
fn a_line_of_text_in_pieces_is_one_and_separate_texts_stay_apart() {
    let art = ai::read(TEXT, "loose").unwrap();
    let texts: Vec<_> = art.texts.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "PLAIN",
            // Two texts side by side in one group.
            "AB",
            "CD",
            // Kerned: a piece for nearly every letter, one of them only a space.
            "Centred AV To",
            "Right",
            "longer line",
            "Tracked",
            // What a tab sets apart stays where it is.
            "a",
            "b   c",
            // Another size is another text.
            "Red",
            "b",
            "lue",
            "50% - 1/2\" (x)",
            "Area text that wraps over a",
            "few lines here",
        ]
    );
}

#[test]
fn text_is_where_illustrator_set_it() {
    use TextAlign::{Center, Left, Right};
    // What each says, where Illustrator says its anchor is (mm), its size (points) and angle.
    let wanted: &[(&str, f64, f64, f64, f64, TextAlign)] = &[
        ("Left", 20.0, 196.457, 12.0, 0.0, Left),
        ("Centred", 60.0, 196.457, 12.0, 0.0, Center),
        ("two", 60.0, 191.377, 12.0, 0.0, Center),
        ("Right", 120.0, 196.457, 12.0, 0.0, Right),
        ("longer one", 120.0, 191.377, 12.0, 0.0, Right),
        ("Red blue", 140.0, 196.457, 12.0, 0.0, Left),
        // Another size is another text.
        ("Big", 180.0, 196.457, 12.0, 0.0, Left),
        ("small", 186.549, 196.457, 6.0, 0.0, Left),
        // A leading of 30 points.
        ("one", 220.0, 196.457, 12.0, 0.0, Left),
        ("two", 220.0, 185.873, 12.0, 0.0, Left),
        ("three", 220.0, 175.290, 12.0, 0.0, Left),
        ("Turned", 58.705, 165.161, 12.0, 90.0, Center),
        ("middle", 63.785, 165.161, 12.0, 90.0, Center),
        ("Scaled", 94.222, 165.214, 24.0, 0.0, Left),
        // Mirrored: the right way round, in the same place.
        ("Flipped", 153.305, 166.457, 12.0, 0.0, Right),
        // A line break within a paragraph.
        ("soft", 180.0, 166.457, 12.0, 0.0, Left),
        ("break", 180.0, 161.377, 12.0, 0.0, Left),
        (
            "50% (a\\b) \u{2205} \u{4e2d}\u{6587}",
            220.0,
            146.274,
            12.0,
            0.0,
            Left,
        ),
        ("CAPS ON", 20.0, 146.457, 12.0, 0.0, Left),
        // Set down the page.
        ("Vert", 270.0, 146.457, 12.0, -90.0, Left),
        // In a box: broken where Illustrator broke it.
        (
            "Area text that wraps over a",
            20.0,
            126.994,
            12.0,
            0.0,
            Left,
        ),
        ("few lines here.", 20.0, 121.914, 12.0, 0.0, Left),
        ("Second paragraph.", 20.0, 116.834, 12.0, 0.0, Left),
        (
            "Area centred that wraps",
            96.516,
            124.704,
            12.0,
            30.0,
            Center,
        ),
        (
            "over a few lines here.",
            99.056,
            120.305,
            12.0,
            30.0,
            Center,
        ),
        // Running on from one box into another.
        ("Threaded text", 150.0, 126.994, 12.0, 0.0, Left),
        ("that runs on", 150.0, 121.914, 12.0, 0.0, Left),
        ("from one box", 190.0, 126.994, 12.0, 0.0, Left),
        ("into the next", 190.0, 121.914, 12.0, 0.0, Left),
        ("one.", 190.0, 116.834, 12.0, 0.0, Left),
        // The rest of it doesn't fit its box, and doesn't show.
        ("Overset text", 240.0, 126.994, 12.0, 0.0, Left),
        // Along a slanting line, and from the left of a circle.
        ("Along a path", 20.0, 40.0, 12.0, 11.310, Left),
        ("Round a circle", 180.0, 40.0, 12.0, 54.522, Left),
    ];
    for file in [OWN_TEXT, CS3_TEXT] {
        let art = pdf_import::read_artwork(file, 1, "loose").unwrap();
        for (t, (text, x, y, size, angle, align)) in art.texts.iter().zip(wanted) {
            assert_eq!((t.text.as_str(), t.align), (*text, *align));
            assert!(near(t.at, *x, *y), "{t:?}");
            assert!((t.size / 25.4 * 72.0 - size).abs() < 1e-6, "{t:?}");
            assert!((t.angle - angle).abs() < 2e-3, "{t:?}");
        }
        assert_eq!(art.texts.len(), wanted.len());
        assert_eq!(art.texts[5].color, Some(Rgb([255, 0, 0])));
        // One more is hidden by itself.
        assert_eq!(art.skipped.values().sum::<usize>(), 1, "{:?}", art.skipped);
        assert!(art.notes.iter().any(|n| n.contains("along a path")));
    }
}

#[test]
fn what_a_newer_drawing_has_is_read_or_counted() {
    let art = pdf_import::read_artwork(OBJECTS, 1, "loose").unwrap();
    let count = |layer: &str| on(&art, layer).len();
    // CMYK, a spot colour at half tint, grey, and a see-through fill.
    let fill = |layer: &str, k: usize| on(&art, layer)[k].fill;
    assert_eq!(fill("Cmyk", 0), Some(Rgb([0, 255, 255])));
    assert_eq!(fill("Spot", 0), Some(Rgb([255, 192, 128])));
    assert_eq!(fill("Gray", 0), Some(Rgb([153, 153, 153])));
    assert_eq!(on(&art, "Opacity")[0].fill_opacity, 0.5);
    // What is drawn beside an image, a linked one, two symbols and a shadow (an image with
    // more to it than it says) is all there, and they are counted.
    for (layer, paths) in [
        ("Image", 1),
        ("Linked", 1),
        ("Symbol", 1),
        ("Effect", 2),
        ("Guide", 1),
        ("HiddenObj", 1),
        ("LockedObj", 2),
        // As its effect rounds it, and a blend with its steps.
        ("RoundEffect", 1),
        ("Blend", 4),
        ("Clip", 2),
        ("Dash", 1),
        ("A", 1),
        ("B", 1),
        ("C", 1),
        ("Board2", 1),
    ] {
        assert_eq!(count(layer), paths, "{layer}");
    }
    // Cut to a circle 16 mm across: the rectangle round it is gone, and the bar's outline is
    // open and its fill's end round.
    let [outline, bar] = on(&art, "Clip")[..] else {
        panic!("{:?}", on(&art, "Clip"));
    };
    assert!(outline.subpaths.iter().all(|s| !s.closed), "{outline:?}");
    assert_eq!((art.clipping.trimmed, art.clipping.hidden), (1, 1));
    assert!(bounds(bar)[2] - bounds(bar)[0] < 16.0, "{bar:?}");
    assert_eq!(art.skipped["images"], 3);
    assert_eq!(art.skipped["symbols"], 2);
    assert_eq!(art.skipped["hidden objects"], 1);
    assert_eq!(on(&art, "RoundEffect")[0].subpaths[0].segs.len(), 7);
    assert_eq!(on(&art, "Dash")[0].stroke.as_ref().unwrap().dashes.len(), 4);
    // Gradients are grey, on a line and on a compound path too.
    let grey = Rgb([128, 128, 128]);
    let line = |k: usize| on(&art, "GradStroke")[k].stroke.as_ref().unwrap().color;
    assert_eq!((line(0), line(1)), (grey, Rgb([0, 0, 0])));
    assert_eq!(fill("GradCompound", 0), Some(grey));
    // Its page is the artboard it was saved from, the second: what is on it is there.
    assert!((art.size - DVec2::new(100.0, 100.0)).length() < 1e-3);
    assert!(near(on(&art, "Board2")[0].subpaths[0].start, 10.0, 10.0));
    assert!(art.notes.iter().any(|n| n.contains("2 artboards")));
}

#[test]
fn hidden_and_locked_go_by_what_things_are_in() {
    let art = pdf_import::read_artwork(HIDDEN, 1, "loose").unwrap();
    // A hidden group's paths, a hidden path in a group, and a hidden compound path are left
    // out; what comes after them isn't.
    assert_eq!(on(&art, "HiddenGroup").len(), 2);
    assert_eq!(on(&art, "HiddenInside").len(), 1);
    assert_eq!(on(&art, "HiddenCompound").len(), 1);
    assert_eq!(art.skipped["hidden objects"], 4);
    // A sublayer is as its layer is, though it says otherwise itself.
    for (layer, visible, locked) in [
        ("P", false, false),
        ("PKid", false, false),
        ("LP", true, true),
        ("LPKid", true, true),
    ] {
        let flags = art.layer_flags[layer];
        assert_eq!((flags.visible, flags.locked), (visible, locked), "{layer}");
    }
}

/// Each layer is a line and a filled square (or two) across a mask of 20 mm: what shows is what
/// Illustrator's own PDF copy of the drawing shows.
#[test]
fn clipping_masks_hide_what_illustrator_hides() {
    let new = pdf_import::read_artwork(MASKS, 1, "loose").unwrap();
    let old = ai::read(MASKS_8, "loose").unwrap();
    for art in [&new, &old] {
        let check = |layer: &str, boxes: &[[f64; 4]]| {
            let paths = on(art, layer);
            assert_eq!(paths.len(), boxes.len(), "{layer}: {paths:?}");
            for (p, b) in paths.iter().zip(boxes) {
                assert!(is_box(p, *b), "{layer}: {p:?} isn't {b:?}");
            }
        };
        check(
            "Plain",
            &[[10.0, 20.0, 30.0, 20.0], [20.0, 20.0, 30.0, 30.0]],
        );
        // One mask in another: the inner group's line and square are cut to both.
        check(
            "Nested",
            &[
                [110.0, 25.0, 130.0, 25.0],
                [120.0, 20.0, 130.0, 20.0],
                [120.0, 20.0, 130.0, 25.0],
                [110.0, 12.0, 130.0, 12.0],
            ],
        );
        // A group in a clip group; the line after it isn't clipped.
        check(
            "GroupIn",
            &[
                [10.0, 120.0, 30.0, 120.0],
                [20.0, 120.0, 30.0, 130.0],
                [10.0, 115.0, 30.0, 115.0],
                [5.0, 135.0, 40.0, 135.0],
            ],
        );
        // A path left open is closed to mask with.
        check(
            "Open",
            &[[130.0, 70.0, 150.0, 70.0], [140.0, 70.0, 150.0, 80.0]],
        );
        // A mask with a fill and a stroke: the fill under what it masks, the stroke over it.
        let whole = [210.0, 10.0, 230.0, 30.0];
        check(
            "Painted",
            &[
                whole,
                [210.0, 20.0, 230.0, 20.0],
                [220.0, 20.0, 230.0, 30.0],
                whole,
            ],
        );
        let painted = on(art, "Painted");
        assert_eq!(painted[0].fill, Some(Rgb([0, 0, 200])));
        assert!(painted[0].stroke.is_none() && painted[3].fill.is_none());
        assert_eq!(painted[3].stroke.as_ref().unwrap().color, Rgb([0, 200, 0]));
        // A compound mask: nothing shows in its hole, and the square across it comes in whole.
        let hole = on(art, "Hole");
        let runs: Vec<_> = hole[0]
            .subpaths
            .iter()
            .map(|s| (s.start.x.round(), s.segs[0].end().x.round()))
            .collect();
        assert_eq!(runs, [(160.0, 165.0), (175.0, 180.0)]);
        assert!(is_box(hole[1], [176.0, 12.0, 196.0, 18.0]));
        assert_eq!(art.clipping.whole, 1);
        // Its inner path running the same way as the outer, it has no hole.
        check(
            "SameWay",
            &[[250.0, 20.0, 270.0, 20.0], [266.0, 12.0, 270.0, 18.0]],
        );
        // Text comes in whole if any of it shows; what doesn't is counted.
        let texts: Vec<_> = art
            .texts
            .iter()
            .filter(|t| t.layer == "Text")
            .map(|t| t.text.as_str())
            .collect();
        assert_eq!(texts, ["Inside", "Over the edge", "Two"]);
        assert_eq!(art.clipping.texts, 2);
        assert!(
            art.notes
                .iter()
                .any(|n| n.starts_with("Clipping is applied"))
        );
    }
    // A hidden mask hides nothing, and what is hidden in a clip group is left out. (Version 8
    // can't say what is hidden.)
    assert!(is_box(on(&new, "HiddenMask")[0], [45.0, 70.0, 75.0, 70.0]));
    assert_eq!(on(&new, "HiddenInside").len(), 2);
    assert_eq!(new.skipped["hidden objects"], 1);
    // A mask made of text isn't applied, and that is said. (Version 8 has it as outlines.)
    assert!(is_box(on(&new, "TextMask")[0], [165.0, 72.0, 230.0, 72.0]));
    let unapplied = |art: &Artwork| {
        art.skipped
            .iter()
            .filter(|(what, _)| what.starts_with("clipping masks"))
            .map(|(_, n)| n)
            .sum::<usize>()
    };
    assert_eq!((unapplied(&new), unapplied(&old)), (1, 0));
    assert_eq!(on(&old, "TextMask")[0].subpaths.len(), 8);
}
