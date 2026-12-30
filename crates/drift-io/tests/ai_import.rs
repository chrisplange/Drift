//! What an Illustrator file in its PostScript form says that is easily read as something else:
//! which rings are holes, which texts are one, what belongs to another document, and numbers
//! nothing could be drawn at.

use drift_core::{DVec2, Rgb, Shape};
use drift_io::clip::FillRule;
use drift_io::vector::{Artwork, ImportOptions, Painted, Seg, Subpath, to_import};
use drift_io::{ai, pdf_import};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

const PT: f64 = 72.0 / 25.4;

/// A file with this artwork (points), and with this among its first comments.
fn file(head: &str, body: &str) -> Vec<u8> {
    format!("%!PS-Adobe-3.0 \n%AI5_FileFormat 3\n{head}%%EndComments\n{body}\n%%Trailer\n")
        .into_bytes()
}

fn read(body: &str) -> Artwork {
    ai::read(&file("%%HiResBoundingBox: 0 0 400 400\n", body), "art").unwrap()
}

/// A page with this drawn on it.
fn pdf(content: &str) -> Artwork {
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let content = doc.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => content,
        "Resources" => Dictionary::new(),
        "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()],
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    pdf_import::read_artwork(&out, 1, "art").unwrap()
}

/// What is filled: each fill by its loops, as points (millimetres).
fn fills(art: &Artwork) -> Vec<Vec<Vec<DVec2>>> {
    let points = |shapes: &Vec<Shape>| {
        let starts = shapes.iter().map(|s| match s {
            Shape::Line { a, .. } => *a,
            other => panic!("{other:?}"),
        });
        starts.collect()
    };
    let import = to_import(art, &ImportOptions::default());
    let hatches = import.hatches.iter();
    hatches
        .map(|h| h.loops.iter().map(points).collect())
        .collect()
}

/// How many of them cover a point: a loop in another is a hole.
fn over(fills: &[Vec<Vec<DVec2>>], p: DVec2) -> usize {
    let within = |l: &&Vec<DVec2>| drift_core::polygon::contains(l, p);
    let odd = |f: &&Vec<Vec<DVec2>>| f.iter().filter(within).count() % 2 == 1;
    fills.iter().filter(odd).count()
}

/// How many times over what is filled covers a point (points).
fn covered(art: &Artwork, x: f64, y: f64) -> usize {
    over(&fills(art), DVec2::new(x, y) / PT)
}

/// A box, run anticlockwise, or clockwise with its corners given the other way about.
fn ring([x0, y0, x1, y1]: [i32; 4], line: &str) -> String {
    format!("{x0} {y0} m {x1} {y0} {line} {x1} {y1} {line} {x0} {y1} {line} ")
}

/// Boxes as one path filled by each rule, from an Illustrator file and from a PDF.
fn filled(
    boxes: &[[i32; 4]],
    winding: bool,
    around: impl Fn(&str, bool) -> String,
) -> [Artwork; 2] {
    let xr = if winding { "0 XR" } else { "1 XR" };
    let f = if winding { "f" } else { "f*" };
    let rings: String = boxes.iter().map(|b| ring(*b, "L") + "f\n").collect();
    let ai = read(&around(&format!("{xr}\n*u\n{rings}*U"), true));
    let rings: String = boxes.iter().map(|b| ring(*b, "l") + "h ").collect();
    [ai, pdf(&around(&format!("{rings}{f}"), false))]
}

#[test]
fn which_rings_are_holes_goes_by_the_files_fill_rule() {
    let outer = [100, 100, 200, 200];
    let same = [120, 120, 140, 140];
    let against = [140, 120, 120, 140];
    let plain = |s: &str, _: bool| s.to_owned();
    // Each path, the rule, and how often it covers the inner box, and the rest of the outer.
    for (what, boxes, winding, inner) in [
        ("the same way round", vec![outer, same], true, 1),
        ("the other way round", vec![outer, against], true, 0),
        ("the inner one first", vec![same, outer], true, 1),
        ("by even-odd", vec![outer, same], false, 0),
        ("by even-odd, against", vec![outer, against], false, 0),
        // A hole in a hole's own ring: round it twice, and once back.
        (
            "within two",
            vec![outer, [110, 110, 190, 190], against],
            true,
            1,
        ),
    ] {
        for (k, art) in filled(&boxes, winding, plain).iter().enumerate() {
            assert_eq!(covered(art, 130.0, 130.0), inner, "{what} ({k})");
            assert_eq!(covered(art, 105.0, 150.0), 1, "{what} ({k})");
        }
    }
    // An island in a hole, and boxes side by side with an edge in common, are there.
    let island = [125, 125, 135, 135];
    for art in filled(&[outer, against, island], true, plain) {
        assert_eq!(covered(&art, 130.0, 130.0), 1);
        assert_eq!(covered(&art, 122.0, 130.0), 0);
    }
    let cells: Vec<[i32; 4]> = (0..9)
        .map(|k| (100 + 20 * (k % 3), 100 + 20 * (k / 3)))
        .map(|(x, y)| [x, y, x + 20, y + 20])
        .collect();
    for art in filled(&cells, true, plain) {
        for [x, y, ..] in &cells {
            assert_eq!(covered(&art, f64::from(x + 10), f64::from(y + 10)), 1);
        }
    }
    // Two that cross are one shape, with no hole where they do.
    for art in filled(&[outer, [150, 150, 250, 250]], true, plain) {
        for at in [110.0, 175.0, 240.0] {
            assert!(covered(&art, at, at) > 0, "{at}");
        }
    }
    // A hole that shares part of an edge with what it is in is one.
    for art in filled(&[outer, [140, 100, 120, 140]], true, plain) {
        assert_eq!(covered(&art, 130.0, 120.0), 0);
        assert_eq!(covered(&art, 150.0, 150.0), 1);
    }
}

/// Rings, each run as its corners are given.
fn drawn(rings: &[Vec<(i32, i32)>]) -> Artwork {
    let ring = |r: &Vec<(i32, i32)>| -> String {
        let steps = r.iter().enumerate();
        let step = |(k, (x, y)): (usize, &(i32, i32))| {
            format!("{x} {y} {} ", if k == 0 { "m" } else { "l" })
        };
        steps.map(step).collect::<String>() + "h "
    };
    pdf(&(rings.iter().map(ring).collect::<String>() + "f"))
}

#[test]
fn rings_that_touch_at_corners_and_edges_are_all_there() {
    let square = |x: i32, y: i32, w: i32, back: bool| {
        let mut r = vec![(x, y), (x + w, y), (x + w, y + w), (x, y + w)];
        if back {
            r.reverse();
        }
        r
    };
    let outer = square(100, 100, 100, false);
    // A box half in another, with corners on its edge.
    let half = vec![
        (150, 130),
        (200, 130),
        (250, 130),
        (250, 170),
        (200, 170),
        (150, 170),
    ];
    assert_eq!(covered(&drawn(&[outer.clone(), half]), 225.0, 150.0), 1);
    // A round cap on the end of a bar.
    let cap: Vec<(i32, i32)> = (0..16)
        .map(|k| f64::from(k + 4) * std::f64::consts::TAU / 16.0)
        .map(|a| {
            (
                (300.0 + 50.0 * a.cos()).round() as i32,
                (200.0 + 50.0 * a.sin()).round() as i32,
            )
        })
        .collect();
    let bar = vec![(200, 150), (300, 150), (300, 250), (200, 250)];
    assert_eq!(covered(&drawn(&[bar, cap]), 330.0, 200.0), 1);
    // A tile drawn twice, and its neighbour.
    let tile = vec![(200, 160), (180, 160), (180, 200), (200, 200)];
    let below = vec![(200, 100), (180, 100), (180, 160), (200, 160)];
    assert_eq!(
        covered(&drawn(&[tile.clone(), below, tile]), 190.0, 180.0),
        1
    );
    // Holes side by side, the middle one with holes all round it.
    let mut rings = vec![outer.clone()];
    rings.extend((0..9).map(|k| square(120 + 20 * (k % 3), 120 + 20 * (k / 3), 20, true)));
    assert_eq!(covered(&drawn(&rings), 150.0, 150.0), 0);
    assert_eq!(covered(&drawn(&rings), 110.0, 150.0), 1);
    // All of it drawn twice.
    let once = vec![outer.clone(), square(120, 120, 20, true)];
    let twice = [once.clone(), once].concat();
    assert_eq!(covered(&drawn(&twice), 130.0, 130.0), 0);
    assert_eq!(covered(&drawn(&twice), 150.0, 150.0), 1);
    // What is drawn and drawn back is nothing.
    let mut back = outer.clone();
    back.reverse();
    assert_eq!(covered(&drawn(&[outer, back]), 150.0, 150.0), 0);
}

/// Boxes on a grid, so that edges and corners meet all the time, against the winding rule itself.
#[test]
fn boxes_on_a_grid_fill_what_the_winding_rule_says() {
    let mut seed = 7_u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from((seed >> 16) % n)
    };
    let (mut wrong, mut worse) = ([0; 2], 0);
    for case in 0..3000 {
        let mixed = case % 2;
        let rings: Vec<Vec<DVec2>> = (0..2 + next(3) as usize)
            .map(|_| {
                let (x, y, w, h) = (next(5), next(5), 1.0 + next(4), 1.0 + next(4));
                let mut r =
                    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| DVec2::new(x, y));
                if mixed == 1 && next(2) == 0.0 {
                    r.reverse();
                }
                r.rotate_left(next(4) as usize);
                r.to_vec()
            })
            .collect();
        // Whether it differs anywhere from the winding rule, filled by each.
        let differs = |rule: FillRule| {
            let art = Artwork {
                paths: vec![Painted {
                    layer: "0".into(),
                    subpaths: rings
                        .iter()
                        .map(|r| Subpath {
                            start: r[0],
                            segs: r[1..].iter().map(|p| Seg::Line(*p)).collect(),
                            closed: true,
                        })
                        .collect(),
                    stroke: None,
                    fill: Some(Rgb([0, 0, 0])),
                    swatch: None,
                    fill_rule: rule,
                    fill_opacity: 1.0,
                }],
                ..Artwork::default()
            };
            let fills = fills(&art);
            (0..81).any(|k| {
                let p = DVec2::new(f64::from(k % 9), f64::from(k / 9)) + 0.5;
                let turns = |r: &Vec<DVec2>| drift_core::polygon::winding(r, p);
                let filled = rings.iter().map(turns).sum::<i32>() != 0;
                filled != (over(&fills, p) > 0)
            })
        };
        if differs(FillRule::Winding) {
            wrong[mixed] += 1;
            if !differs(FillRule::EvenOdd) {
                worse += 1;
            }
        }
    }
    // (Rings that run against each other and cross are filled as by the even-odd rule.)
    assert_eq!((wrong[0], worse), (0, 0), "{wrong:?}");
}

#[test]
fn a_solid_fill_shows_through_a_mask_over_what_only_looks_like_its_hole() {
    // The mask, an L and then a square, is all within the inner box.
    for mask in [
        "125 125 m 135 125 L 135 128 L 128 128 L 128 135 L 125 135 L h W n",
        "125 125 m 135 125 L 135 135 L 125 135 L h W n",
    ] {
        let through = |s: &str, ai: bool| {
            let mask = if ai {
                mask.to_owned()
            } else {
                mask.replace('L', "l")
            };
            // (A line that is always there to be read.)
            let line = if ai {
                "5 5 m 20 5 L S"
            } else {
                "5 5 m 20 5 l S"
            };
            format!("{line}\nq\n{mask}\n{s}\nQ")
        };
        let boxes = [[100, 100, 200, 200], [120, 120, 140, 140]];
        for (k, art) in filled(&boxes, true, through).iter().enumerate() {
            assert!(covered(art, 126.0, 126.0) > 0, "{mask} ({k})");
        }
        for art in filled(&boxes, false, through) {
            assert_eq!(covered(&art, 126.0, 126.0), 0, "{mask}");
        }
    }
}

/// Texts of 12 points in one group, each where it says.
fn labels(texts: &[(f64, &str)]) -> Vec<String> {
    let body: String = texts
        .iter()
        .map(|(x, t)| {
            format!("0 To\n1 0 0 1 {x} 100 0 Tp\nTP\n/_Helvetica 12 Tf\n({t}) Tx 1 0 Tk\nTO\n")
        })
        .collect();
    let art = read(&format!("u\n{body}U"));
    art.texts.iter().map(|t| t.text.clone()).collect()
}

#[test]
fn labels_side_by_side_in_a_group_stay_apart() {
    let columns = [(100.0, "Qty"), (130.0, "Item"), (170.0, "Price")];
    assert_eq!(labels(&columns), ["Qty", "Item", "Price"]);
    // Narrow letters reach less far than wide ones.
    assert_eq!(labels(&[(100.0, "ill"), (118.0, "1")]), ["ill", "1"]);
    // Pieces of a line, where the last one ends (in a font wider than Helvetica, too).
    assert_eq!(labels(&[(100.0, "Qt"), (112.7, "y")]), ["Qty"]);
    assert_eq!(labels(&[(100.0, "WA"), (124.0, "VE")]), ["WAVE"]);
    // Where every letter is as wide as every other, narrow ones are too.
    let mono = "u\n0 To\n1 0 0 1 100 100 0 Tp\nTP\n/_CourierNewPSMT 12 Tf\n(fil) Tx 1 0 Tk\nTO\n\
                0 To\n1 0 0 1 121.6 100 0 Tp\nTP\n(let) Tx 1 0 Tk\nTO\nU";
    let texts = read(mono).texts;
    assert_eq!(texts.len(), 1, "{texts:?}");
}

#[test]
fn letters_set_wide_are_still_one_line() {
    let body = "u\n0 To\n1 0 0 1 100 100 0 Tp\nTP\n/_Helvetica 12 Tf\n6 Tc\n(PL) Tx 1 0 Tk\nTO\n\
                0 To\n1 0 0 1 127 100 0 Tp\nTP\n(AN) Tx 1 0 Tk\nTO\nU";
    let texts = read(body).texts;
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert_eq!(texts[0].text, "PLAN");
}

const LINE: &str = "10 10 m 60 10 L S\n";

#[test]
fn a_document_in_the_file_is_counted_not_drawn() {
    let inner = "%%BeginDocument: logo.eps\n%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 9 9\n\
                 %%HiResBoundingBox: 0 0 9 9\n%%EndComments\n1 1 m 8 8 L S\n";
    let one = format!("{inner}%%Trailer\n%%EOF\n%%EndDocument\n");
    let nested = format!("{inner}{one}2 2 m 7 7 L S\n%%Trailer\n%%EOF\n%%EndDocument\n");
    for (what, document) in [("one", one.clone()), ("one in another", nested)] {
        let art = read(&format!("{LINE}{document}10 20 m 60 20 L S"));
        assert_eq!(art.paths.len(), 2, "{what}");
        assert_eq!(art.skipped.get("images"), Some(&1), "{what}");
        assert!((art.size.x * PT - 400.0).abs() < 1e-6, "{what}");
    }
    // Placed by Illustrator's own operator, it is still one image.
    let placed = format!("[1 0 0 1 0 0] 0 0 9 9 9 9 (logo.eps) `\n{one}~\n");
    let art = read(&format!("{LINE}{placed}{LINE}{placed}{one}"));
    assert_eq!((art.paths.len(), art.skipped.get("images")), (2, Some(&3)));
    // Many that are never ended take no time, and one that is after them is still left out.
    let many = "%%BeginDocument: a\n".repeat(50_000);
    let art = read(&format!("{LINE}{many}{one}{LINE}"));
    assert_eq!((art.paths.len(), art.skipped.get("images")), (2, Some(&1)));
    // One that is never ended hides nothing that was there.
    let art = read(&format!(
        "{LINE}%%BeginDocument: logo.eps\n10 20 m 60 20 L S"
    ));
    assert_eq!(art.paths.len(), 2);
}

#[test]
fn what_is_too_far_off_to_draw_is_left_out_and_counted() {
    const FAR: &str = "curves too large to draw";
    // With nothing to say how big the page is, but what is drawn.
    for number in ["1e308", "-1e308", "1e999", "inf", "NaN", "1e30"] {
        let far = format!("20 20 m {number} 30 L S\n");
        let art = ai::read(&file("", &format!("{LINE}{far}10 40 m 60 40 L S")), "art").unwrap();
        assert_eq!(art.paths.len(), 2, "{number}");
        assert_eq!(
            art.skipped.get(FAR),
            Some(&1),
            "{number}: {:?}",
            art.skipped
        );
        assert!(
            (art.size * PT - DVec2::new(50.0, 30.0)).length() < 1e-6,
            "{number}"
        );
        // Nothing else: not a drawing of no size.
        assert!(ai::read(&file("", &far), "art").is_err(), "{number}");
    }
    let text = "0 To\n1 0 0 1 1e308 5 0 Tp\nTP\n/_Helvetica 12 Tf\n(far) Tx\nTO\n";
    let art = read(&format!("{LINE}{text}"));
    assert_eq!(
        (art.texts.len(), art.skipped.get("TEXT (no size)")),
        (0, Some(&1))
    );
    // A page of no size that can be is not one.
    let head = "%%HiResBoundingBox: -1e308 0 1e308 400\n";
    let art = ai::read(&file(head, LINE), "art").unwrap();
    assert!(art.size.is_finite(), "{:?}", art.size);
}
