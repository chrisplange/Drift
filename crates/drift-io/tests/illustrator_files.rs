//! Files Illustrator itself saved (Illustrator 2026, as version 8), read by Drift. They are
//! throwaway drawings made for this, cut down: Adobe's prolog, the swatches and the thumbnail
//! are taken out of them, and every layer is as Illustrator wrote it.

use drift_core::{DVec2, Rgb, Shape};
use drift_io::ai;
use drift_io::vector::{Artwork, Painted, shapes_of};

const DRAWING: &[u8] = include_bytes!("fixtures/illustrator-8.ai");
const TEXT: &[u8] = include_bytes!("fixtures/illustrator-8-text.ai");

fn on<'a>(art: &'a Artwork, layer: &str) -> Vec<&'a Painted> {
    art.paths.iter().filter(|p| p.layer == layer).collect()
}

/// Where a shape is, to the four places of a point Illustrator writes.
fn near(a: DVec2, x: f64, y: f64) -> bool {
    a.distance(DVec2::new(x, y)) < 1e-3
}

#[test]
fn a_drawing_comes_in_as_it_was_drawn() {
    assert!(ai::is_postscript(DRAWING));
    let art = ai::read(DRAWING, "loose").unwrap();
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

    let [line, rect, circle, pen, dashed] = on(&art, "Outlines")[..] else {
        panic!("{:?}", on(&art, "Outlines"));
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
    let fills = on(&art, "Fills");
    assert_eq!(fills[0].subpaths.len(), 2);
    let colors: Vec<_> = fills.iter().filter_map(|p| p.fill).collect();
    let grey = Rgb([128, 128, 128]);
    assert_eq!(
        colors,
        [Rgb([0, 160, 0]), Rgb([255, 128, 0]), grey, grey],
        "{fills:?}"
    );
    assert_eq!(fills.len(), 6);
    assert_eq!(on(&art, "Masked").len(), 2);
    assert_eq!(on(&art, "Child").len(), 1);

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
