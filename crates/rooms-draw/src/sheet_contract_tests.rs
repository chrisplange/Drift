//! Tests of what the contract gained after wave A: the zone pen, shapes of dots, small tags
//! and dot leaders, the bundled font on the page and in the PDF, and the PNG.

use super::*;
use crate::ir::{Noted, Shape};
use crate::pattern;
use crate::style::paper_pt;
use drift_draft::page::Item;

const SCALE: f64 = 24.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<DVec2> {
    vec![v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)]
}

fn noted(key: &str, note: Note) -> Noted {
    Noted {
        key: key.to_owned(),
        note,
        of: None,
    }
}

/// A drawing on a small page, its origin an inch in from the lower left.
fn on_page(d: &Drawing, width_in: f64, height_in: f64) -> page::Drawing {
    let mut page = blank(width_in, height_in);
    to_page(
        d,
        SCALE,
        DVec2::splat(MM_PER_IN),
        &Style::office(),
        &mut page,
    );
    page
}

fn shapes(shapes: Vec<Shape>) -> Drawing {
    Drawing {
        shapes,
        ..Drawing::default()
    }
}

fn notes(notes: Vec<Note>) -> Drawing {
    Drawing {
        notes: notes.into_iter().map(|n| noted("n", n)).collect(),
        ..Drawing::default()
    }
}

/// Page mm of a point of the view.
fn at(p: DVec2) -> DVec2 {
    DVec2::splat(MM_PER_IN) + p * (MM_PER_IN / SCALE)
}

fn fills(page: &page::Drawing) -> Vec<(&Item, &Vec<Vec<DVec2>>, bool)> {
    page.items
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Fill { rings, mask, .. } => Some((i, rings, *mask)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_constructors_make_what_they_say() {
    let ring = rect(0.0, 0.0, 4.0, 2.0);
    let line = Shape::line(vec![ring.clone()], Pen::Fine, None);
    assert!(!line.closed && line.fill == Fill::None && line.pen == Some(Pen::Fine));
    assert_eq!(line.dots, None);
    let area = Shape::area(vec![ring.clone()], Fill::Paper, None, None);
    assert!(area.closed && area.fill == Fill::Paper && area.pen.is_none() && area.dots.is_none());
    let dots = Shape::dots(ring.clone(), 0.5, Pen::Joint, None);
    assert_eq!(dots.rings, vec![ring]);
    assert_eq!(dots.dots, Some(0.5));
    assert!(!dots.closed && dots.fill == Fill::None && dots.pen == Some(Pen::Joint));
    let tag = Note::tag(v(1.0, 2.0), None, "T-11");
    assert_eq!(
        tag,
        Note::Tag {
            at: v(1.0, 2.0),
            to: None,
            text: "T-11".into(),
            small: false,
            dot: false
        }
    );
}

#[test]
fn a_zone_line_is_in_the_zone_pen_on_its_own_layer() {
    let style = Style::office();
    assert_eq!(style.pen(Pen::Zone), style.zone);
    // Between the frame and an object's outline.
    assert!(style.cut.width > style.zone.width && style.zone.width > style.object.width);
    let page = on_page(
        &shapes(vec![Shape::line(
            vec![vec![v(0.0, 45.0), v(60.0, 45.0)]],
            Pen::Zone,
            None,
        )]),
        6.0,
        4.0,
    );
    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.layer, "Zones");
    assert_eq!(layer_of(Pen::Zone), "Zones");
    assert!((item.pen.width - style.zone.width * MM_PER_PT).abs() < 1e-9);
    assert!(matches!(item.prim, Prim::Line(..)));
    assert!(pdf(&[page.clone()], "z").len() > 100);
    assert!(svg(&page).contains("Zones"));
}

#[test]
fn dots_are_round_fills_of_their_diameter_in_the_pens_colour() {
    let points = vec![v(0.0, 0.0), v(12.0, 0.0), v(12.0, 24.0)];
    let page = on_page(
        &shapes(vec![Shape::dots(points.clone(), 0.5, Pen::Joint, None)]),
        4.0,
        4.0,
    );
    // One item, a fill that is not a paper mask: no lines between the dots.
    assert_eq!(page.items.len(), 1);
    let all = fills(&page);
    let (item, rings, mask) = all[0];
    assert!(!mask);
    assert_eq!(item.layer, "Joints");
    assert_eq!(item.pen.color, drift_core::Rgb([0x7f, 0x7f, 0x7f]));
    assert_eq!(rings.len(), 3);
    let radius = 0.25 * MM_PER_PT;
    for (ring, p) in rings.iter().zip(&points) {
        assert!(ring.len() >= 8);
        for q in ring {
            assert!(((*q - at(*p)).length() - radius).abs() < 1e-9, "{q}");
        }
    }
    // The triangles cover each dot: their area is the polygon's.
    let Prim::Fill { triangles, .. } = &item.prim else {
        unreachable!()
    };
    let area: f64 = triangles
        .iter()
        .map(|[a, b, c]| ((*b - *a).perp_dot(*c - *a) / 2.0).abs())
        .sum();
    let disc = std::f64::consts::PI * radius * radius;
    assert!(area > 2.8 * disc && area < 3.0 * disc, "{area} {disc}");
    // The diameter is on paper: the same at another scale.
    let mut other = blank(4.0, 4.0);
    let d = shapes(vec![Shape::dots(points, 0.5, Pen::Joint, None)]);
    to_page(&d, 48.0, DVec2::ZERO, &Style::office(), &mut other);
    let b = other.items[0].bounds();
    assert!((b.max.x - b.min.x - (12.0 * MM_PER_IN / 48.0 + 2.0 * radius)).abs() < 1e-6);
}

#[test]
fn dots_keep_their_place_in_the_drawing_order_and_reach_both_outputs() {
    let d = shapes(vec![
        Shape::dots(vec![v(5.0, 5.0)], 2.0, Pen::Fine, None),
        Shape::area(vec![rect(0.0, 0.0, 10.0, 10.0)], Fill::Paper, None, None),
        Shape::dots(vec![v(20.0, 5.0)], 2.0, Pen::Fine, None),
    ]);
    let page = on_page(&d, 4.0, 3.0);
    let all = fills(&page);
    assert_eq!(all.len(), 3);
    assert!(!all[0].2 && all[1].2 && !all[2].2);
    // The first dot is under the paper and the second is not: seen in the picture.
    let px = Picture::of(&page, 288.0);
    assert!(
        px.ink(at(v(5.0, 5.0))) < 0.05,
        "hidden by the paper drawn after it"
    );
    assert!(px.ink(at(v(20.0, 5.0))) > 0.9);
    // Black fills in the PDF's page and the SVG.
    let content = drift_io::pdf::inflated(&pdf(std::slice::from_ref(&page), "dots"));
    let content = String::from_utf8_lossy(&content);
    assert!(content.matches("0 0 0 rg").count() >= 2, "two black fills");
    assert!(svg(&page).matches("fill=\"#000000\"").count() >= 2);
}

#[test]
fn dots_with_no_size_or_no_pen_or_no_place_draw_nothing() {
    let p = vec![v(1.0, 1.0)];
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let page = on_page(
            &shapes(vec![Shape::dots(p.clone(), bad, Pen::Fine, None)]),
            2.0,
            2.0,
        );
        assert!(page.items.is_empty(), "{bad}");
    }
    let mut no_pen = Shape::dots(p, 1.0, Pen::Fine, None);
    no_pen.pen = None;
    assert!(on_page(&shapes(vec![no_pen]), 2.0, 2.0).items.is_empty());
    let nowhere = Shape::dots(vec![v(f64::NAN, 0.0)], 1.0, Pen::Fine, None);
    assert!(on_page(&shapes(vec![nowhere]), 2.0, 2.0).items.is_empty());
    let none = Shape::dots(vec![], 1.0, Pen::Fine, None);
    assert!(on_page(&shapes(vec![none]), 2.0, 2.0).items.is_empty());
}

#[test]
fn a_small_tag_is_set_at_seven_points_in_a_smaller_box() {
    let style = Style::office();
    let tag = |small: bool| Note::Tag {
        at: v(20.0, 20.0),
        to: None,
        text: "HW-4".into(),
        small,
        dot: false,
    };
    let height = |page: &page::Drawing| {
        page.items
            .iter()
            .find_map(|i| match &i.prim {
                Prim::Text { height, .. } => Some(*height),
                _ => None,
            })
            .expect("its text")
    };
    let (big, small) = (
        on_page(&notes(vec![tag(false)]), 4.0, 3.0),
        on_page(&notes(vec![tag(true)]), 4.0, 3.0),
    );
    let cap = crate::font::cap_ratio();
    assert!((height(&big) - 8.0 * MM_PER_PT * cap).abs() < 1e-9);
    assert!((height(&small) - 7.0 * MM_PER_PT * cap).abs() < 1e-9);
    let size = |page: &page::Drawing| {
        let (item, _, _) = fills(page)[0];
        let b = item.bounds();
        (b.max - b.min) / MM_PER_PT
    };
    let (b, s) = (size(&big), size(&small));
    assert!((b - tag_size_pt("HW-4", false, &style)).length() < 1e-6);
    assert!((s - tag_size_pt("HW-4", true, &style)).length() < 1e-6);
    // 7 pt and 8 pt text, each with the same padding.
    assert!((s.y - (7.0 + 2.0 * style.tag_pad_y)).abs() < 1e-6, "{s}");
    assert!((b.y - (8.0 + 2.0 * style.tag_pad_y)).abs() < 1e-6, "{b}");
    assert!((s.x - (text_width_pt("HW-4", 7.0, false) + 2.0 * style.tag_pad_x)).abs() < 1e-6);
    assert!(s.x < b.x);
    // Both boxes are centred on the tag's point.
    for page in [&big, &small] {
        let bounds = fills(page)[0].0.bounds();
        assert!(((bounds.min + bounds.max) / 2.0 - at(v(20.0, 20.0))).length() < 1e-9);
    }
}

#[test]
fn a_dot_leader_ends_in_a_round_dot_at_its_point_and_has_no_arrowhead() {
    let style = Style::office();
    let tag = |dot: bool| Note::Tag {
        at: v(10.0, 30.0),
        to: Some(v(40.0, 12.0)),
        text: "PT-10".into(),
        small: false,
        dot,
    };
    let tip = at(v(40.0, 12.0));
    let ends = |page: &page::Drawing| -> Vec<(DVec2, DVec2)> {
        page.items
            .iter()
            .filter_map(|i| match &i.prim {
                Prim::Line(a, b) => Some((*a, *b)),
                _ => None,
            })
            .collect()
    };
    let dotted = on_page(&notes(vec![tag(true)]), 4.0, 3.0);
    let marks: Vec<_> = fills(&dotted).into_iter().filter(|f| !f.2).collect();
    assert_eq!(marks.len(), 1);
    let ring = &marks[0].1[0];
    assert!(ring.len() >= 16, "round, not a triangle");
    for q in ring {
        assert!(((*q - tip).length() - style.leader_dot * MM_PER_PT / 2.0).abs() < 1e-9);
    }
    assert_eq!(marks[0].0.pen.color, drift_core::Rgb([0, 0, 0]));
    // The line runs right to the dot's middle.
    let line = ends(&dotted)[0];
    assert!((line.1 - tip).length() < 1e-9);
    // With an arrowhead instead: a triangle whose point is at the thing, the line stopping
    // short inside it.
    let arrowed = on_page(&notes(vec![tag(false)]), 4.0, 3.0);
    let marks: Vec<_> = fills(&arrowed).into_iter().filter(|f| !f.2).collect();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].1[0].len(), 3);
    assert!((marks[0].1[0][0] - tip).length() < 1e-9);
    assert!((ends(&arrowed)[0].1 - tip).length() > 0.5);
    // Both start from the same place on the box, and the box is drawn after the leader.
    assert!((ends(&arrowed)[0].0 - line.0).length() < 1e-9);
    // A dot is drawn in the picture where the leader ends.
    let px = Picture::of(&dotted, 600.0);
    assert!(px.ink(tip) > 0.9);
    // No dot for a tag with no leader, or one pointing into its own box.
    let none = Note::Tag {
        at: v(10.0, 30.0),
        to: Some(v(10.2, 30.0)),
        text: "PT-10".into(),
        small: false,
        dot: true,
    };
    assert!(
        fills(&on_page(&notes(vec![none]), 4.0, 3.0))
            .iter()
            .all(|f| f.2)
    );
}

#[test]
fn a_page_is_set_in_the_bundled_font_and_measured_in_it() {
    let font = crate::font::page_font().expect("the bundled font");
    assert!(
        blank(36.0, 24.0)
            .font
            .as_ref()
            .is_some_and(|f| **f == *font)
    );
    // A page made elsewhere is given it when a drawing goes on.
    let mut page = page::Drawing::new(DVec2::new(200.0, 100.0));
    assert!(page.font.is_none());
    let d = notes(vec![Note::tag(v(20.0, 20.0), None, "WC-4")]);
    to_page(&d, SCALE, DVec2::ZERO, &Style::office(), &mut page);
    assert!(
        page.font
            .as_ref()
            .is_some_and(|f| f.regular.family == "Jost")
    );
    // The box is as wide as the text is in that font (not in Helvetica) and its padding.
    let b = fills(&page)[0].0.bounds();
    let wide = (b.max.x - b.min.x) / MM_PER_PT;
    let jost = font
        .regular
        .width("WC-4", 8.0 * font.regular.cap_ratio(), 0.0);
    assert!((wide - (jost + 6.5)).abs() < 1e-6, "{wide} {jost}");
    let helvetica = page::styled_width("WC-4", 8.0 * page::CAP_HEIGHT, page::TextStyle::REGULAR);
    assert!(
        (jost - helvetica).abs() > 0.2,
        "the fonts differ: {jost} {helvetica}"
    );
    // A page that has a font of its own keeps it.
    let mut own = page::Drawing::new(DVec2::new(200.0, 100.0));
    own.font = Some(drift_draft::font::standard_font());
    to_page(&d, SCALE, DVec2::ZERO, &Style::office(), &mut own);
    assert!(
        own.font
            .as_ref()
            .is_some_and(|f| f.regular.family != "Jost")
    );
    // A note's extent is measured the same way.
    let title = Note::Title {
        at: v(0.0, 0.0),
        number: "1".into(),
        title: "Room - View 1".into(),
        scale: String::new(),
        width: 0.0,
    };
    let [_, max] = note_extent(&title, SCALE, &Style::office()).expect("a title");
    let style = Style::office();
    let text_end = style.bubble + style.title_indent + text_width_pt("Room - View 1", 13.5, true);
    assert!(max.x >= text_end / 72.0 * SCALE - 1e-6);
}

#[test]
fn the_pdf_carries_both_faces_and_bold_titles_are_in_the_bold_one() {
    let d = notes(vec![
        Note::tag(v(20.0, 30.0), None, "T-11"),
        Note::Title {
            at: v(0.0, 0.0),
            number: "3".into(),
            title: "Room - View 3".into(),
            scale: String::new(),
            width: 60.0,
        },
    ]);
    let page = on_page(&d, 8.0, 4.0);
    let bytes = pdf(std::slice::from_ref(&page), "Fonts");
    let plain = String::from_utf8_lossy(&bytes).into_owned();
    // Two embedded TrueType files, named for the family and its bold.
    assert_eq!(plain.matches("/FontFile2").count(), 2, "regular and bold");
    assert!(plain.contains("Jost-Bold"));
    assert!(plain.contains("/BaseFont /") && plain.contains("Jost"));
    assert!(!plain.contains("Helvetica"));
    // The tag is set in /F1 and the title in /F2, in the page's content.
    let content = String::from_utf8_lossy(&drift_io::pdf::inflated(&bytes)).into_owned();
    assert!(content.contains("/F1 ") && content.contains("/F2 "));
    // Centred text starts half its own width (in this font) left of its point: the writer
    // measures it in the page's font, whatever font the thread had before, which is put back.
    assert!(drift_draft::font::drawing_font().is_none());
    let lone = on_page(
        &notes(vec![Note::tag(v(20.0, 30.0), None, "T-11")]),
        8.0,
        4.0,
    );
    let one = String::from_utf8_lossy(&drift_io::pdf::inflated(&pdf(&[lone], "One"))).into_owned();
    let tm = one
        .lines()
        .find(|l| l.ends_with(" Tm"))
        .expect("the text's place");
    let numbers: Vec<f64> = tm.split(' ').filter_map(|n| n.parse().ok()).collect();
    let x = numbers[4];
    let centre = at(v(20.0, 30.0)).x / MM_PER_PT;
    assert!(
        (x - (centre - text_width_pt("T-11", 8.0, false) / 2.0)).abs() < 0.01,
        "{tm}: centre {centre}"
    );
    // And the text can still be found.
    let text = drift_io::pdf::searchable(&bytes);
    assert!(
        text.contains("(T-11)") && text.contains("(Room - View 3)"),
        "{text}"
    );
    // Regular text alone leaves the bold face out.
    let plain_only = on_page(
        &notes(vec![Note::tag(v(20.0, 30.0), None, "T-11")]),
        8.0,
        4.0,
    );
    let bytes = pdf(&[plain_only], "One");
    assert_eq!(
        String::from_utf8_lossy(&bytes)
            .matches("/FontFile2")
            .count(),
        1
    );
    // The SVG asks for the family by name, bold where it is.
    let svg = svg(&page);
    assert!(
        svg.contains("font-family=\"'Jost', "),
        "{}",
        &svg[..svg.len().min(400)]
    );
    assert!(svg.contains("font-weight=\"700\""));
}

/// A page as pixels, to look into.
struct Picture {
    pixmap: tiny_skia::Pixmap,
    /// Pixels per mm.
    k: f64,
    height_mm: f64,
}

impl Picture {
    fn of(page: &page::Drawing, ppi: f64) -> Self {
        let bytes = png(page, ppi);
        let pixmap = tiny_skia::Pixmap::decode_png(&bytes).expect("a PNG");
        Self {
            pixmap,
            k: ppi / MM_PER_IN,
            height_mm: page.size.y,
        }
    }

    fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let p = self.pixmap.pixel(x, y).expect("inside the picture");
        assert_eq!(p.alpha(), 255, "opaque");
        [p.red(), p.green(), p.blue()]
    }

    /// The colour at a point of the page (mm).
    fn at(&self, p: DVec2) -> [u8; 3] {
        let x = (p.x * self.k).floor() as u32;
        let y = ((self.height_mm - p.y) * self.k).floor() as u32;
        self.rgb(
            x.min(self.pixmap.width() - 1),
            y.min(self.pixmap.height() - 1),
        )
    }

    /// How dark the page is at a point: 0 white, 1 black.
    fn ink(&self, p: DVec2) -> f64 {
        let [r, g, b] = self.at(p);
        1.0 - (f64::from(r) + f64::from(g) + f64::from(b)) / 765.0
    }

    /// The ink in a box of the page (mm), summed over its pixels.
    fn ink_in(&self, min: DVec2, max: DVec2) -> f64 {
        let x0 = (min.x * self.k).floor().max(0.0) as u32;
        let x1 = ((max.x * self.k).ceil() as u32).min(self.pixmap.width());
        let y0 = ((self.height_mm - max.y) * self.k).floor().max(0.0) as u32;
        let y1 = (((self.height_mm - min.y) * self.k).ceil() as u32).min(self.pixmap.height());
        let mut sum = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let [r, g, b] = self.rgb(x, y);
                sum += 1.0 - (f64::from(r) + f64::from(g) + f64::from(b)) / 765.0;
            }
        }
        sum
    }
}

#[test]
fn the_png_is_the_page_at_the_asked_size_on_white() {
    let page = blank(4.0, 3.0);
    let bytes = png(&page, 100.0);
    assert!(bytes.starts_with(b"\x89PNG"));
    let px = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
    assert_eq!((px.width(), px.height()), (400, 300));
    assert!(
        px.pixels()
            .iter()
            .all(|p| p.red() == 255 && p.green() == 255 && p.alpha() == 255)
    );
    let px = tiny_skia::Pixmap::decode_png(&png(&page, 50.0)).unwrap();
    assert_eq!((px.width(), px.height()), (200, 150));
    // No picture of nothing, and no panic for an ask that is not a size.
    for bad in [0.0, -72.0, f64::NAN, f64::INFINITY] {
        assert!(png(&page, bad).is_empty(), "{bad}");
    }
    assert!(png(&blank(0.0, 3.0), 100.0).is_empty());
    assert!(png(&page::Drawing::new(DVec2::new(f64::NAN, 10.0)), 100.0).is_empty());
    // A page too big for a picture at the size asked is drawn smaller, whole.
    let size = DVec2::new(36.0, 24.0) * MM_PER_IN;
    let (w, h, k) = crate::raster::picture_size(size, 1200.0).expect("a size");
    assert!(w <= 16_000 && h <= 16_000);
    assert!(u64::from(w) * u64::from(h) <= 64_000_000 && u64::from(w) * u64::from(h) > 63_000_000);
    assert!((f64::from(w) / f64::from(h) - 1.5).abs() < 0.01);
    assert!(k < 1200.0 / MM_PER_IN && (size.x * k - f64::from(w)).abs() < 1.0);
    let (w, h, _) = crate::raster::picture_size(DVec2::new(100_000.0, 10.0), 300.0).unwrap();
    assert_eq!((w, h), (16_000, 1));
    assert_eq!(
        crate::raster::picture_size(size, 150.0),
        Some((5400, 3600, 150.0 / MM_PER_IN))
    );
}

#[test]
fn the_png_shows_lines_tones_holes_and_what_paper_hides() {
    let d = shapes(vec![
        // A grey wall with a window through it.
        Shape::area(
            vec![rect(0.0, 0.0, 48.0, 48.0), rect(12.0, 12.0, 36.0, 36.0)],
            Fill::Tone("#C0C0C0".into()),
            Some(Pen::Cut),
            None,
        ),
        // A line right across, then paper over its middle.
        Shape::line(vec![vec![v(-6.0, 6.0), v(54.0, 6.0)]], Pen::Cut, None),
        Shape::area(vec![rect(18.0, 2.0, 30.0, 10.0)], Fill::Paper, None, None),
    ]);
    let page = on_page(&d, 4.0, 4.0);
    let px = Picture::of(&page, 300.0);
    // The wall's tone; white through the window and outside the wall.
    assert_eq!(px.at(at(v(6.0, 30.0))), [0xC0, 0xC0, 0xC0]);
    assert_eq!(px.at(at(v(24.0, 24.0))), [255, 255, 255]);
    assert_eq!(px.at(at(v(-3.0, 24.0))), [255, 255, 255]);
    assert_eq!(px.at(at(v(24.0, 60.0))), [255, 255, 255]);
    // The outline is black, on the outer ring and on the hole's.
    assert!(px.ink(at(v(0.0, 24.0))) > 0.9);
    assert!(px.ink(at(v(12.0, 24.0))) > 0.9);
    assert!(px.ink(at(v(24.0, 48.0))) > 0.9);
    // The line shows over the wall and beside it, and not under the paper.
    assert!(px.ink(at(v(6.0, 6.0))) > 0.9);
    assert!(px.ink(at(v(-4.0, 6.0))) > 0.9);
    assert_eq!(px.at(at(v(24.0, 6.0))), [255, 255, 255]);
    // A heavier pen leaves more ink than a fine one over the same run.
    let ink = |pen: Pen| {
        let d = shapes(vec![Shape::line(
            vec![vec![v(0.0, 24.0), v(48.0, 24.0)]],
            pen,
            None,
        )]);
        let page = on_page(&d, 4.0, 4.0);
        Picture::of(&page, 300.0).ink_in(at(v(0.0, 20.0)), at(v(48.0, 28.0)))
    };
    let (cut, zone, object, fine) = (
        ink(Pen::Cut),
        ink(Pen::Zone),
        ink(Pen::Object),
        ink(Pen::Fine),
    );
    assert!(
        cut > zone * 1.2 && zone > object * 1.2 && object > fine * 1.2,
        "{cut} {zone} {object} {fine}"
    );
    // The ink is the pen's width times the line's length, near enough (0.992 pt by 2").
    let expected = 0.992 / 72.0 * 300.0 * 600.0;
    assert!((cut - expected).abs() < expected * 0.15, "{cut} {expected}");
}

#[test]
fn the_png_draws_text_as_the_fonts_outlines_where_the_page_puts_it() {
    let style = Style::office();
    let text = |look: TextLook, anchor: Anchor| Note::Text {
        at: v(24.0, 24.0),
        text: "HEADROOM".into(),
        look,
        anchor,
        frame: Frame::None,
        upright: false,
    };
    let ppi = 600.0;
    let c = at(v(24.0, 24.0));
    let cap = |size: f64| size * MM_PER_PT * crate::font::cap_ratio();
    let wide = |size: f64, bold: bool| text_width_pt("HEADROOM", size, bold) * MM_PER_PT;
    // Centred: all its ink is inside the box the widths say, about the point.
    let page = on_page(&notes(vec![text(TextLook::Note, Anchor::Middle)]), 4.0, 3.0);
    let px = Picture::of(&page, ppi);
    let half = DVec2::new(wide(8.0, false) / 2.0, cap(8.0) / 2.0);
    let slack = DVec2::splat(0.15);
    let inside = px.ink_in(c - half - slack, c + half + slack);
    let all = px.ink_in(DVec2::ZERO, page.size);
    assert!(inside > 100.0, "text was drawn: {inside}");
    assert!(
        (all - inside).abs() < 1e-6,
        "and nowhere else: {all} {inside}"
    );
    // Capitals fill the cap height: ink in the top and the bottom tenth of the box, and
    // at both ends of its width.
    let strip = DVec2::new(half.x, half.y * 0.2);
    assert!(
        px.ink_in(
            c + DVec2::new(-half.x, half.y * 0.8) - slack,
            c + half + slack
        ) > 5.0
    );
    assert!(px.ink_in(c - half - slack, c - half + 2.0 * strip + slack) > 5.0);
    assert!(
        px.ink_in(
            c - half - slack,
            c + DVec2::new(-half.x * 0.9, half.y) + slack
        ) > 5.0
    );
    assert!(
        px.ink_in(
            c + DVec2::new(half.x * 0.9, -half.y) - slack,
            c + half + slack
        ) > 5.0
    );
    // Starting at the point: nothing to its left.
    let page = on_page(&notes(vec![text(TextLook::Note, Anchor::Start)]), 4.0, 3.0);
    let px = Picture::of(&page, ppi);
    assert!(px.ink_in(DVec2::ZERO, DVec2::new(c.x - 0.15, page.size.y)) < 1e-6);
    assert!(
        px.ink_in(
            c - DVec2::new(0.0, half.y),
            c + DVec2::new(2.0 * half.x, half.y)
        ) > 100.0
    );
    // A title is bold and bigger: more ink for each unit of its box than regular text
    // scaled to its size would leave.
    assert!(style.title.bold);
    let page = on_page(
        &notes(vec![text(TextLook::Title, Anchor::Middle)]),
        4.0,
        3.0,
    );
    let bold = Picture::of(&page, ppi).ink_in(DVec2::ZERO, page.size);
    let scaled = inside * (13.5f64 / 8.0).powi(2);
    assert!(
        bold > scaled * 1.25,
        "bold {bold}, regular at that size {scaled}"
    );
    assert!(wide(13.5, true) > wide(13.5, false));
    // Upright text reads upward: its box is the other way round.
    let up = Note::Text {
        at: v(24.0, 24.0),
        text: "HEADROOM".into(),
        look: TextLook::Note,
        anchor: Anchor::Middle,
        frame: Frame::None,
        upright: true,
    };
    let page = on_page(&notes(vec![up]), 4.0, 3.0);
    let px = Picture::of(&page, ppi);
    let turned = DVec2::new(half.y, half.x);
    let inside = px.ink_in(c - turned - slack, c + turned + slack);
    assert!(inside > 100.0);
    assert!((px.ink_in(DVec2::ZERO, page.size) - inside).abs() < 1e-6);
}

#[test]
fn the_png_draws_circles_dashes_and_windows() {
    let style = Style::office();
    // A title's bubble: a ring of ink, clear inside.
    let title = Note::Title {
        at: v(0.0, 24.0),
        number: String::new(),
        title: String::new(),
        scale: String::new(),
        width: 0.0,
    };
    let page = on_page(&notes(vec![title]), 6.0, 3.0);
    let px = Picture::of(&page, 300.0);
    let r = style.bubble * MM_PER_PT / 2.0;
    let c = at(v(0.0, 24.0)) + DVec2::new(r, -style.title_drop * MM_PER_PT);
    for a in [0.3, 1.2, 2.5, 4.0, 5.5] {
        assert!(
            px.ink(c + DVec2::from_angle(a) * r) > 0.5,
            "on the circle at {a}"
        );
    }
    assert_eq!(px.at(c), [255, 255, 255]);
    assert_eq!(px.at(c + DVec2::new(0.0, r * 0.8)), [255, 255, 255]);
    // A hidden line: ink and gaps along it.
    let d = shapes(vec![Shape::line(
        vec![vec![v(0.0, 24.0), v(48.0, 24.0)]],
        Pen::Hidden,
        None,
    )]);
    let page = on_page(&d, 4.0, 3.0);
    let px = Picture::of(&page, 600.0);
    let along: Vec<bool> = (0..400)
        .map(|i| px.ink(at(v(f64::from(i) * 0.12, 24.0))) > 0.3)
        .collect();
    let changes = along.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes > 20, "dashes: {changes} changes");
    let on = along.iter().filter(|b| **b).count() as f64 / 400.0;
    assert!(on > 0.3 && on < 0.7, "half on, half off: {on}");
    // An item seen through a window is cut to it.
    let mut page = blank(4.0, 3.0);
    page.line(
        "Cut",
        page::Pen::new(0.5),
        DVec2::new(10.0, 40.0),
        DVec2::new(90.0, 40.0),
    );
    page.items[0].clip = Some(drift_core::Bounds {
        min: DVec2::new(30.0, 30.0),
        max: DVec2::new(60.0, 50.0),
    });
    let px = Picture::of(&page, 300.0);
    assert!(px.ink(DVec2::new(45.0, 40.0)) > 0.9);
    assert_eq!(px.at(DVec2::new(20.0, 40.0)), [255, 255, 255]);
    assert_eq!(px.at(DVec2::new(70.0, 40.0)), [255, 255, 255]);
    // An arc is the part of the circle it says.
    let mut page = blank(4.0, 3.0);
    page.push(
        "Fine",
        page::Pen::new(0.5),
        Prim::Arc {
            center: DVec2::new(50.0, 40.0),
            radius: 20.0,
            start: 0.0,
            sweep: std::f64::consts::FRAC_PI_2,
        },
    );
    let px = Picture::of(&page, 300.0);
    let on = |deg: f64| px.ink(DVec2::new(50.0, 40.0) + DVec2::from_angle(deg.to_radians()) * 20.0);
    assert!(on(10.0) > 0.9 && on(45.0) > 0.9 && on(80.0) > 0.9);
    assert!(on(135.0) < 0.01 && on(270.0) < 0.01 && on(350.0) < 0.01);
}

/// A wall as the office draws one, with everything the contract gained: a base course, a
/// tile wainscot with its zone edge, stippled wallcovering, a mirror with glass dots, a
/// hardware tag in small text, a paint tag whose leader ends in a dot.
pub(super) fn wall() -> Drawing {
    let (w, h) = (90.0, 108.0);
    let style = Style::office();
    let mut shapes = Vec::new();
    let mirror = rect(30.0, 48.0, 54.0, 84.0);
    let door = rect(62.0, 0.0, 86.0, 84.0);
    // Wallcovering: its stipple over the field, clear of the mirror and the door.
    let field = rect(0.0, 45.0, w, h);
    shapes.push(Shape::area(vec![field.clone()], Fill::Paper, None, None));
    let holes = vec![mirror.clone(), rect(60.0, 45.0, 88.0, 86.0)];
    let dots = pattern::stipple(&field, &holes, paper_pt(3.16, SCALE));
    shapes.push(Shape::dots(dots, 0.5, Pen::Fine, None));
    // Tile: 3 x 6 in running bond from the base to 45".
    let tile = rooms_model::Tile {
        w: 6.0,
        h: 3.0,
        joint: 0.125,
        pattern: rooms_model::TilePattern::Brick,
    };
    let wainscot = rect(0.0, 12.0, w, 45.0);
    shapes.push(Shape::area(vec![wainscot.clone()], Fill::Paper, None, None));
    let door_hole = vec![rect(60.0, 0.0, 88.0, 86.0)];
    let joints = pattern::tile_joints(&wainscot, &door_hole, &tile, v(0.0, 12.0));
    shapes.push(Shape::line(
        joints.iter().map(|s| s.to_vec()).collect(),
        Pen::Joint,
        None,
    ));
    let base = pattern::tile_joints(
        &rect(0.0, 0.0, w, 12.0),
        &door_hole,
        &rooms_model::Tile {
            w: 24.0,
            h: 12.0,
            joint: 0.125,
            pattern: rooms_model::TilePattern::Stack,
        },
        v(0.0, 0.0),
    );
    shapes.push(Shape::line(
        base.iter().map(|s| s.to_vec()).collect(),
        Pen::Joint,
        None,
    ));
    // The zone edges: the top of the base and of the wainscot, each side of the door.
    shapes.push(Shape::line(
        vec![
            vec![v(0.0, 45.0), v(60.0, 45.0)],
            vec![v(88.0, 45.0), v(w, 45.0)],
            vec![v(0.0, 12.0), v(60.0, 12.0)],
            vec![v(88.0, 12.0), v(w, 12.0)],
        ],
        Pen::Zone,
        None,
    ));
    // The door: casing and leaf.
    shapes.push(Shape::area(
        vec![rect(60.0, 0.0, 88.0, 86.0)],
        Fill::Paper,
        Some(Pen::Object),
        None,
    ));
    shapes.push(Shape::area(
        vec![door.clone()],
        Fill::None,
        Some(Pen::Object),
        None,
    ));
    // The mirror: frame, glass and its dots.
    shapes.push(Shape::area(
        vec![mirror.clone()],
        Fill::Paper,
        Some(Pen::Object),
        None,
    ));
    let glass = rect(31.0, 49.0, 53.0, 83.0);
    shapes.push(Shape::area(
        vec![glass.clone()],
        Fill::None,
        Some(Pen::Fine),
        None,
    ));
    let (spacing, pitch) = (paper_pt(4.0, SCALE), paper_pt(1.7, SCALE));
    let dots = pattern::dotted_hatch(&glass, &[], spacing, 45.0, pitch);
    shapes.push(Shape::dots(dots, 0.6, Pen::Joint, None));
    // A grab bar.
    shapes.push(Shape::area(
        vec![rect(4.0, 33.75, 28.0, 35.25)],
        Fill::Paper,
        Some(Pen::Object),
        None,
    ));
    // The frame.
    shapes.push(Shape::area(
        vec![rect(0.0, 0.0, w, h)],
        Fill::None,
        Some(Pen::Cut),
        None,
    ));
    let notes = vec![
        noted("tag:field", Note::tag(v(14.0, 80.0), None, "WC-4")),
        noted("tag:wainscot", Note::tag(v(42.0, 28.5), None, "T-11")),
        noted("tag:base", Note::tag(v(42.0, 6.0), None, "T-8")),
        noted(
            "tag:mirror",
            Note::tag(v(42.0, 94.0), Some(v(42.0, 80.0)), "GL-3"),
        ),
        noted(
            "tag:bar",
            Note::Tag {
                at: v(16.0, 54.0),
                to: Some(v(16.0, 35.25)),
                text: "HW-4".into(),
                small: true,
                dot: false,
            },
        ),
        noted(
            "tag:door",
            Note::Tag {
                at: v(74.0, 98.0),
                to: Some(v(74.0, 60.0)),
                text: "PT-10".into(),
                small: false,
                dot: true,
            },
        ),
        noted(
            "dim:bar",
            Note::Dim {
                a: v(4.0, 0.0),
                b: v(4.0, 34.5),
                offset: paper_pt(style.dim_offset, SCALE),
                text: "34 1/2\"".into(),
                note: String::new(),
                drives: None,
            },
        ),
        noted(
            "dim:width",
            Note::Dim {
                a: v(0.0, h),
                b: v(w, h),
                offset: paper_pt(style.dim_offset, SCALE),
                text: "7'-6\"".into(),
                note: "VIF".into(),
                drives: None,
            },
        ),
        noted(
            "title",
            Note::Title {
                at: v(0.0, 0.0),
                number: "2".into(),
                title: "Toilet Room - View 2".into(),
                scale: String::new(),
                width: w,
            },
        ),
    ];
    Drawing {
        shapes,
        notes,
        min: DVec2::ZERO,
        max: v(w, h),
    }
}

#[test]
fn the_sample_wall_has_its_stipple_its_glass_and_its_notes_in_the_picture() {
    let d = wall();
    let page = on_page(&d, 7.0, 7.0);
    let px = Picture::of(&page, 600.0);
    // Stipple: a light, even tone over the wallcovering (about one 0.5 pt dot to 10 square
    // points is 2% ink), none on the mirror's frame or the tile.
    let tone = |min: DVec2, max: DVec2| {
        let (a, b) = (at(min), at(max));
        px.ink_in(a, b) / ((b.x - a.x) * (b.y - a.y) * px.k * px.k)
    };
    let stipple = tone(v(4.0, 60.0), v(26.0, 76.0));
    assert!(stipple > 0.01 && stipple < 0.04, "{stipple}");
    let other = tone(v(4.0, 86.0), v(26.0, 106.0));
    assert!(
        (other - stipple).abs() < stipple * 0.35,
        "even: {stipple} {other}"
    );
    // The glass is dotted in grey, a little denser.
    let glass = tone(v(33.0, 52.0), v(51.0, 78.0));
    assert!(glass > 0.005 && glass < 0.06, "{glass}");
    // Tile joints are fine grey lines: lighter than the zone edge above them.
    let joint = px.ink(at(v(20.0, 30.0)));
    let zone = px.ink(at(v(20.0, 45.0)));
    assert!(joint > 0.05 && zone > joint * 1.5, "{joint} {zone}");
    // Nothing of the patterns under the door.
    assert!(tone(v(64.0, 4.0), v(84.0, 56.0)) < 1e-9);
    // The dot at the end of the paint tag's leader, on the door.
    assert!(px.ink(at(v(74.0, 60.0))) > 0.9);
    if let Ok(dir) = std::env::var("ROOMS_SHEET_OUT") {
        let dir = std::path::Path::new(&dir);
        std::fs::write(dir.join("wall.png"), png(&page, 300.0)).expect("the png");
        std::fs::write(
            dir.join("wall.pdf"),
            pdf(std::slice::from_ref(&page), "Wall"),
        )
        .expect("the pdf");
        std::fs::write(dir.join("wall.svg"), svg(&page)).expect("the svg");
    }
}
