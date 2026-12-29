//! A filled shape and a mask that isn't convex, through each importer that clips: Illustrator
//! (its own form), PDF and SVG. Such a fill can't be cut, so it comes in whole where it crosses
//! the mask; where it is all outside, it is left out.

use drift_core::DVec2;
use drift_io::vector::{Artwork, Seg};
use drift_io::{ai, pdf_import, svg_import};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

type Ring = &'static [(i32, i32)];
type Box = [i32; 4];

/// An L, and a square with a square hole (which runs the other way round).
const ELL: &[Ring] = &[&[
    (100, 100),
    (200, 100),
    (200, 140),
    (140, 140),
    (140, 200),
    (100, 200),
]];
const HOLED: &[Ring] = &[
    &[(100, 100), (200, 100), (200, 200), (100, 200)],
    &[(130, 130), (130, 170), (170, 170), (170, 130)],
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Comes {
    /// Not in: it is left out, and counted so.
    Not,
    /// As it is, with nothing to say.
    In,
    /// Whole, and the import says so.
    Whole,
}

const CASES: &[(&str, &[Ring], Box, Comes)] = &[
    ("far off", ELL, [300, 300, 350, 350], Comes::Not),
    ("in the L's notch", ELL, [160, 160, 190, 190], Comes::Not),
    ("filling the notch", ELL, [140, 140, 200, 200], Comes::Not),
    ("beside it, touching", ELL, [200, 90, 260, 210], Comes::Not),
    ("in the hole", HOLED, [140, 140, 160, 160], Comes::Not),
    ("filling the hole", HOLED, [130, 130, 170, 170], Comes::Not),
    ("inside", ELL, [110, 110, 130, 130], Comes::In),
    ("over a corner", ELL, [120, 120, 180, 180], Comes::Whole),
    // No corner of it is in the L, nor any of the L's in it.
    ("across an arm", ELL, [160, 90, 180, 150], Comes::Whole),
    ("round all of it", ELL, [50, 50, 250, 250], Comes::Whole),
    (
        "round the holed one",
        HOLED,
        [50, 50, 250, 250],
        Comes::Whole,
    ),
    (
        "over the hole's edge",
        HOLED,
        [140, 140, 180, 160],
        Comes::Whole,
    ),
];

/// Every ring as `m`, `l` and a closing, in the words each format has for them.
fn rings(rings: &[Ring], line: &str, close: &str) -> String {
    rings
        .iter()
        .map(|r| {
            let points = r.iter().enumerate();
            let path: String = points
                .map(|(k, (x, y))| format!("{x} {y} {} ", if k == 0 { "m" } else { line }))
                .collect();
            format!("{path}{close}\n")
        })
        .collect()
}

/// A line that isn't clipped is in each, so there is always something to read.
fn illustrator(mask: &[Ring], [x0, y0, x1, y1]: Box) -> Artwork {
    let mask = rings(mask, "L", "h W n");
    let fill = format!("{x0} {y0} m {x1} {y0} L {x1} {y1} L {x0} {y1} L f");
    let read = |body: &str| {
        let file = format!(
            "%!PS-Adobe-3.0 \n%AI5_FileFormat 3\n%%HiResBoundingBox: 0 0 400 400\n\
             %%EndComments\n5 5 m 20 5 L S\nq\n{body}\nQ\n%%Trailer\n"
        );
        ai::read(file.as_bytes(), "art").unwrap()
    };
    // The mask first in its group, and last.
    let art = read(&format!("*u\n{mask}*U\n{fill}"));
    assert_eq!(art, read(&format!("{fill}\n*u\n{mask}*U")));
    art
}

fn pdf(mask: &[Ring], [x0, y0, x1, y1]: Box) -> Artwork {
    let content = format!(
        "5 5 m 20 5 l S q {} W n {x0} {y0} m {x1} {y0} l {x1} {y1} l {x0} {y1} l f Q",
        rings(mask, "l", "h")
    );
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let content = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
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

fn svg(mask: &[Ring], [x0, y0, x1, y1]: Box) -> Artwork {
    // (Its letters come before their numbers.)
    let mask: String = mask
        .iter()
        .map(|r| {
            let points: Vec<String> = r.iter().map(|(x, y)| format!("{x} {y}")).collect();
            format!("M{} Z ", points.join(" L"))
        })
        .collect();
    let file = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="400mm" height="400mm" viewBox="0 0 400 400">
  <defs><clipPath id="m"><path d="{mask}"/></clipPath></defs>
  <path d="M5 5 H20" stroke="black" fill="none"/>
  <path clip-path="url(#m)" d="M{x0} {y0} H{x1} V{y1} H{x0} Z" fill="red"/>
</svg>"#
    );
    svg_import::read(&file, "art").unwrap()
}

#[test]
fn a_fill_outside_a_mask_that_isnt_convex_is_left_out() {
    for (name, read) in [
        ("ai", illustrator as fn(&[Ring], Box) -> Artwork),
        ("pdf", pdf),
        ("svg", svg),
    ] {
        for (what, mask, fill, wanted) in CASES {
            let art = read(mask, *fill);
            let what = format!("{name}, {what}: {:?} {:?}", art.clipping, art.notes);
            let fills: Vec<_> = art.paths.iter().filter(|p| p.fill.is_some()).collect();
            let said = |words: &str| art.notes.iter().any(|n| n.contains(words));
            let (left_out, whole) = (art.clipping.hidden, art.clipping.whole);
            match wanted {
                Comes::Not => {
                    assert!(fills.is_empty(), "{what}");
                    assert_eq!((left_out, whole), (1, 0), "{what}");
                    assert!(said("1 hidden one left out"), "{what}");
                    assert!(!said("too intricate"), "{what}");
                    continue;
                }
                Comes::In => assert_eq!((left_out, whole), (0, 0), "{what}"),
                Comes::Whole => {
                    assert_eq!((left_out, whole), (0, 1), "{what}");
                    assert!(said("too intricate"), "{what}");
                }
            }
            // All of it.
            assert_eq!(fills.len(), 1, "{what}");
            let points: Vec<DVec2> = fills[0]
                .subpaths
                .iter()
                .flat_map(|s| std::iter::once(s.start).chain(s.segs.iter().map(Seg::end)))
                .collect();
            let lo = points.iter().copied().reduce(DVec2::min).unwrap();
            let hi = points.iter().copied().reduce(DVec2::max).unwrap();
            let unit = if name == "svg" { 1.0 } else { 25.4 / 72.0 };
            let size = DVec2::new(f64::from(fill[2] - fill[0]), f64::from(fill[3] - fill[1]));
            assert!((hi - lo - size * unit).length() < 1e-6, "{what}");
        }
    }
}
