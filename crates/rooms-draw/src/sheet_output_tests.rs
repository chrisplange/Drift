//! Tests of the sheet's output: a small room elevation built by hand, put on a 36 × 24 inch
//! page at 1/2" = 1'-0", and what comes out as page items, SVG and PDF.

use super::*;
use crate::ir::{Noted, Shape};
use drift_draft::page::Item;

const SCALE: f64 = 24.0;
/// Where the view's lower left is on the page (mm): 3" in, 12" up.
const AT: DVec2 = DVec2::new(3.0 * MM_PER_IN, 12.0 * MM_PER_IN);

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<DVec2> {
    vec![
        DVec2::new(x0, y0),
        DVec2::new(x1, y0),
        DVec2::new(x1, y1),
        DVec2::new(x0, y1),
    ]
}

fn area(ring: Vec<DVec2>, fill: Fill, pen: Option<Pen>) -> Shape {
    Shape {
        rings: vec![ring],
        closed: true,
        fill,
        pen,
        of: None,
    }
}

fn line(a: (f64, f64), b: (f64, f64), pen: Pen) -> Shape {
    Shape {
        rings: vec![vec![DVec2::new(a.0, a.1), DVec2::new(b.0, b.1)]],
        closed: false,
        fill: Fill::None,
        pen: Some(pen),
        of: None,
    }
}

/// A door's outline with a round head: jambs from the floor to the springing, a half circle
/// of radius half the width over them.
fn arched(center: f64, half: f64, spring: f64) -> Vec<DVec2> {
    let mut ring = vec![
        DVec2::new(center - half, 0.0),
        DVec2::new(center + half, 0.0),
    ];
    for i in 0..=32 {
        let a = std::f64::consts::PI * f64::from(i) / 32.0;
        ring.push(DVec2::new(center + half * a.cos(), spring + half * a.sin()));
    }
    ring
}

fn circle(c: (f64, f64), r: f64) -> Vec<DVec2> {
    (0..32)
        .map(|i| {
            DVec2::new(c.0, c.1)
                + DVec2::from_angle(std::f64::consts::TAU * f64::from(i) / 32.0) * r
        })
        .collect()
}

fn noted(key: &str, note: Note) -> Noted {
    Noted {
        key: key.to_owned(),
        note,
        of: None,
    }
}

/// One wall of a small room, 74" wide and 107" high: a 12" base band, 3 × 6 tile in running
/// bond to 45", a door with an arched head and a casing, a grab bar, tags, three dimensions
/// and a title.
pub(super) fn room_elevation() -> Drawing {
    let (w, h) = (74.0, 107.0);
    let mut shapes = Vec::new();
    // The wainscot's field and its joints.
    shapes.push(area(
        rect(0.0, 12.0, w, 45.0),
        Fill::Paper,
        Some(Pen::Object),
    ));
    for course in 0..11 {
        let y = 12.0 + 3.0 * f64::from(course);
        if course > 0 {
            shapes.push(line((0.0, y), (w, y), Pen::Joint));
        }
        let mut x = if course % 2 == 0 { 6.0 } else { 3.0 };
        while x < w {
            shapes.push(line((x, y), (x, y + 3.0), Pen::Joint));
            x += 6.0;
        }
    }
    // The door at 54": casing 36" over all, opening 32", springing at 80".
    shapes.push(area(
        arched(54.0, 18.0, 80.0),
        Fill::Paper,
        Some(Pen::Object),
    ));
    shapes.push(area(
        arched(54.0, 16.0, 80.0),
        Fill::None,
        Some(Pen::Object),
    ));
    shapes.push(line((38.0, 80.0), (70.0, 80.0), Pen::Object));
    shapes.push(area(
        rect(38.5, 0.0, 69.5, 79.5),
        Fill::None,
        Some(Pen::Fine),
    ));
    shapes.push(area(
        circle((42.25, 39.0), 1.5),
        Fill::Paper,
        Some(Pen::Fine),
    ));
    shapes.push(area(
        rect(42.25, 38.5, 48.25, 39.5),
        Fill::Paper,
        Some(Pen::Fine),
    ));
    // A grab bar 24" long, its centre line 34 1/2" up: flanges and the bar.
    shapes.push(area(
        rect(2.0, 34.0, 26.0, 35.0),
        Fill::Paper,
        Some(Pen::Object),
    ));
    shapes.push(area(
        circle((2.0, 34.5), 1.0),
        Fill::Paper,
        Some(Pen::Object),
    ));
    shapes.push(area(
        circle((26.0, 34.5), 1.0),
        Fill::Paper,
        Some(Pen::Object),
    ));
    // The room's frame, last and heaviest.
    shapes.push(area(rect(0.0, 0.0, w, h), Fill::None, Some(Pen::Cut)));

    let tag = |x: f64, y: f64, text: &str| Note::Tag {
        at: DVec2::new(x, y),
        to: None,
        text: text.to_owned(),
    };
    let dim = |a: (f64, f64), b: (f64, f64), offset: f64, text: &str, note: &str| Note::Dim {
        a: DVec2::new(a.0, a.1),
        b: DVec2::new(b.0, b.1),
        offset,
        text: text.to_owned(),
        note: note.to_owned(),
        drives: None,
    };
    let notes = vec![
        noted("tag:base", tag(16.0, 6.0, "T-8")),
        noted("tag:wainscot", tag(16.0, 24.0, "T-11")),
        noted("tag:field", tag(16.0, 76.0, "WC-4")),
        noted("tag:door", tag(54.0, 60.0, "PT-10")),
        noted(
            "tag:bar",
            Note::Tag {
                at: DVec2::new(26.0, 54.0),
                to: Some(DVec2::new(22.0, 35.0)),
                text: "HW-4".to_owned(),
            },
        ),
        // Up from the floor to the bar's centre line, 3" past the bar's end.
        noted(
            "dim:bar:height",
            dim((26.0, 0.0), (26.0, 34.5), -3.0, "34 1/2\"", ""),
        ),
        // The bar's length, over it.
        noted(
            "dim:bar:length",
            dim((2.0, 35.5), (26.0, 35.5), 5.0, "24\"", ""),
        ),
        // From the corner to the door's casing, to be checked on site.
        noted(
            "dim:bar:offset",
            dim((0.0, 95.0), (36.0, 95.0), 0.0, "36\"", "(VIF)"),
        ),
        noted(
            "title",
            Note::Title {
                at: DVec2::ZERO,
                number: "7".to_owned(),
                title: "Rooms - Room 2 - View 3".to_owned(),
                scale: String::new(),
                width: w,
            },
        ),
    ];
    Drawing {
        shapes,
        notes,
        min: DVec2::ZERO,
        max: DVec2::new(w, h),
    }
}

/// The room's elevation on the office's sheet, and beside it an elevation key.
fn sheet() -> page::Drawing {
    let mut page = blank(36.0, 24.0);
    let style = Style::office();
    to_page(&room_elevation(), SCALE, AT, &style, &mut page);
    let key = Drawing {
        notes: vec![noted(
            "key",
            Note::Key {
                at: DVec2::new(140.0, 50.0),
                looks: vec![
                    (90, "1".to_owned()),
                    (0, "2".to_owned()),
                    (270, "3".to_owned()),
                    (180, "4".to_owned()),
                ],
                sheet: "204".to_owned(),
            },
        )],
        ..Drawing::default()
    };
    to_page(&key, SCALE, AT, &style, &mut page);
    page
}

fn close(a: DVec2, b: DVec2) -> bool {
    (a - b).length() < 1e-6
}

/// Page mm for points measured from the view's lower left.
fn pt(x: f64, y: f64) -> DVec2 {
    AT + DVec2::new(x, y) * MM_PER_PT
}

fn texts(page: &page::Drawing) -> Vec<(&str, DVec2, f64, Align)> {
    page.items
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Text {
                at,
                height,
                align,
                text,
                ..
            } => Some((text.as_str(), *at, *height, *align)),
            _ => None,
        })
        .collect()
}

fn is_line(item: &Item, a: DVec2, b: DVec2) -> bool {
    matches!(&item.prim, Prim::Line(p, q) if (close(*p, a) && close(*q, b)) || (close(*p, b) && close(*q, a)))
}

fn index_of(page: &page::Drawing, what: impl Fn(&Item) -> bool) -> usize {
    page.items
        .iter()
        .position(what)
        .expect("the item is on the page")
}

/// The box a paper fill covers.
fn fill_box(item: &Item) -> Option<(DVec2, DVec2)> {
    match &item.prim {
        Prim::Fill {
            rings, mask: true, ..
        } => {
            let b = item.bounds();
            (!rings.is_empty()).then_some((b.min, b.max))
        }
        _ => None,
    }
}

#[test]
fn an_inch_of_the_room_is_three_points_on_the_page() {
    let page = sheet();
    assert!(close(page.size, DVec2::new(914.4, 609.6)));
    // The frame: 74" × 107" is 222 × 321 pt, from where the view was put.
    let frame = page
        .items
        .iter()
        .find(|i| i.layer == "Cut")
        .expect("the frame");
    let Prim::Polyline { points, closed } = &frame.prim else {
        panic!("the frame is an outline: {:?}", frame.prim);
    };
    assert!(*closed);
    assert!(close(points[0], AT));
    assert!(close(points[2], pt(222.0, 321.0)));
    assert!(close(
        points[2],
        AT + DVec2::new(74.0, 107.0) * (25.4 / 24.0)
    ));
    // In the frame's pen: 0.992 pt, black.
    assert!((frame.pen.width - 0.35).abs() < 1e-3);
    assert_eq!(frame.pen.color, Rgb([0, 0, 0]));
    // A tile joint 3" high is 9 pt, thin and grey.
    let joint = page
        .items
        .iter()
        .find(|i| is_line(i, pt(18.0, 36.0), pt(18.0, 45.0)))
        .expect("the first joint of the first course");
    assert!((joint.pen.width - 0.177 * MM_PER_PT).abs() < 1e-9);
    assert_eq!(joint.pen.color, Rgb([0x7f, 0x7f, 0x7f]));
    assert_eq!(joint.layer, "Joints");
}

#[test]
fn another_scale_and_place_move_everything() {
    let style = Style::office();
    let mut page = blank(36.0, 24.0);
    // 3/8" = 1'-0": an inch is 72 / 32 = 2.25 pt.
    to_page(
        &room_elevation(),
        32.0,
        DVec2::new(10.0, 20.0),
        &style,
        &mut page,
    );
    let frame = page.items.iter().find(|i| i.layer == "Cut").expect("frame");
    let Prim::Polyline { points, .. } = &frame.prim else {
        panic!()
    };
    assert!(close(points[0], DVec2::new(10.0, 20.0)));
    assert!(close(
        points[2],
        DVec2::new(10.0, 20.0) + DVec2::new(74.0 * 2.25, 107.0 * 2.25) * MM_PER_PT
    ));
    // Notes are sized on paper: the tag's text is as high as at any scale.
    let at_half = sheet();
    let height = |p: &page::Drawing| {
        texts(p)
            .iter()
            .find(|t| t.0 == "T-11")
            .map(|t| t.2)
            .expect("the tag")
    };
    assert!((height(&page) - height(&at_half)).abs() < 1e-12);
}

#[test]
fn a_scale_that_is_none_draws_nothing() {
    let style = Style::office();
    let mut page = blank(36.0, 24.0);
    for scale in [0.0, -24.0, f64::NAN, f64::INFINITY] {
        to_page(&room_elevation(), scale, AT, &style, &mut page);
    }
    to_page(
        &room_elevation(),
        SCALE,
        DVec2::new(f64::NAN, 0.0),
        &style,
        &mut page,
    );
    assert!(page.items.is_empty());
    assert!(note_extent(&room_elevation().notes[0].note, 0.0, &style).is_none());
}

#[test]
fn odd_shapes_and_notes_are_left_out_without_a_panic() {
    let style = Style::office();
    let nan = DVec2::new(f64::NAN, 1.0);
    let d = Drawing {
        shapes: vec![
            area(vec![], Fill::Paper, Some(Pen::Object)),
            area(vec![DVec2::ZERO], Fill::Tone("nonsense".into()), None),
            area(vec![nan, nan, nan], Fill::Paper, Some(Pen::Cut)),
            Shape {
                rings: vec![],
                closed: false,
                fill: Fill::None,
                pen: Some(Pen::Hidden),
                of: None,
            },
        ],
        notes: vec![
            noted(
                "a",
                Note::Tag {
                    at: nan,
                    to: Some(nan),
                    text: String::new(),
                },
            ),
            noted(
                "b",
                Note::Dim {
                    a: DVec2::ONE,
                    b: DVec2::ONE,
                    offset: 4.0,
                    text: "0\"".into(),
                    note: String::new(),
                    drives: None,
                },
            ),
            noted(
                "c",
                Note::Title {
                    at: nan,
                    number: String::new(),
                    title: String::new(),
                    scale: String::new(),
                    width: f64::NAN,
                },
            ),
            noted(
                "d",
                Note::Key {
                    at: nan,
                    looks: vec![],
                    sheet: String::new(),
                },
            ),
            noted(
                "e",
                Note::Text {
                    at: DVec2::ZERO,
                    text: "  ".into(),
                    look: TextLook::Note,
                    anchor: Anchor::Start,
                    frame: Frame::Box,
                    upright: true,
                },
            ),
        ],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &style, &mut page);
    assert!(page.items.is_empty(), "{:?}", page.items);
}

#[test]
fn a_tag_is_a_square_paper_box_sized_from_its_text() {
    let page = sheet();
    let all = texts(&page);
    let (_, at, height, align) = *all.iter().find(|t| t.0 == "T-11").expect("the tag's text");
    assert_eq!(align, Align::Center);
    // 8 pt text.
    assert!((height - 8.0 * MM_PER_PT * drift_draft::font::cap_ratio()).abs() < 1e-9);
    let k = index_of(
        &page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == "T-11"),
    );
    // Before the text its outline, and before that its paper.
    let (min, max) = fill_box(&page.items[k - 2]).expect("a paper fill under the tag");
    let Prim::Polyline {
        points,
        closed: true,
    } = &page.items[k - 1].prim
    else {
        panic!("the box's outline");
    };
    assert_eq!(points.len(), 4, "square corners");
    assert!(close(points[0], min) && close(points[2], max));
    assert!((page.items[k - 1].pen.width - 0.25 * MM_PER_PT).abs() < 1e-9);
    // Centred on (16", 24") = (48, 72) pt.
    assert!(close((min + max) / 2.0, pt(48.0, 72.0)));
    assert!((at.x - pt(48.0, 72.0).x).abs() < 1e-9);
    // As high as the font and 5.6 pt; as wide as the text and 6.5 pt.
    let size = (max - min) / MM_PER_PT;
    assert!((size.y - 13.6).abs() < 1e-6, "{size}");
    let text = page::styled_width("T-11", height, TextStyle::REGULAR) / MM_PER_PT;
    assert!(
        (size.x - (text + 6.5)).abs() < 1e-6,
        "{size} for text {text}"
    );
    // The office's T-11 box is 21.4 pt wide in its own font: this one is near it.
    assert!((size.x - 21.4).abs() < 3.0, "{size}");
    assert!(close(tag_size_pt("T-11", &Style::office()), size));
    // The text sits in the middle of the box's height.
    assert!((at.y + height / 2.0 - (min.y + max.y) / 2.0).abs() < 1e-9);
    // A wider code has a wider box of the same height.
    assert!(tag_size_pt("WC-4", &Style::office()).x > tag_size_pt("T-8", &Style::office()).x);
}

#[test]
fn a_leader_runs_from_the_box_to_an_arrowhead_at_the_thing() {
    let page = sheet();
    let k = index_of(
        &page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == "HW-4"),
    );
    let (min, max) = fill_box(&page.items[k - 2]).expect("the tag's paper");
    let to = pt(66.0, 105.0);
    // The arrowhead: a filled triangle with a point on the bar, 4.43 pt long.
    let Prim::Fill {
        rings, mask: false, ..
    } = &page.items[k - 3].prim
    else {
        panic!("an arrowhead before the box: {:?}", page.items[k - 3].prim);
    };
    assert_eq!(page.items[k - 3].pen.color, Rgb([0, 0, 0]));
    let tri = &rings[0];
    assert_eq!(tri.len(), 3);
    assert!(close(tri[0], to));
    let back = (tri[1] + tri[2]) / 2.0;
    assert!(((back - to).length() / MM_PER_PT - 4.43).abs() < 1e-6);
    assert!(((tri[1] - tri[2]).length() / MM_PER_PT - 1.56).abs() < 1e-6);
    // The leader: one straight line from the box's edge toward the point.
    let Prim::Line(from, end) = &page.items[k - 4].prim else {
        panic!("a leader before the arrowhead");
    };
    let c = (min + max) / 2.0;
    let on_edge = (from.y - min.y).abs() < 1e-9 || (from.x - min.x).abs() < 1e-9;
    assert!(
        on_edge,
        "the leader starts on the box's edge: {from} in {min}..{max}"
    );
    let dir = (to - c).normalize();
    assert!((*from - c).normalize().dot(dir) > 1.0 - 1e-9);
    assert!((*end - *from).normalize().dot(dir) > 1.0 - 1e-9);
    assert!((*end - to).length() < 4.43 * MM_PER_PT);
    // A tag with nowhere to point has neither.
    let k = index_of(
        &page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == "WC-4"),
    );
    assert!(matches!(&page.items[k - 3].prim, Prim::Text { .. }));
}

/// The items of the dimension whose value's first run is `first`: from its first line to
/// its last text.
fn dim_items<'a>(page: &'a page::Drawing, first: &str, runs: usize) -> &'a [Item] {
    let k = index_of(
        page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == first),
    );
    let start = (0..k)
        .rev()
        .find(|&i| matches!(&page.items[i].prim, Prim::Text { .. }))
        .map_or(0, |i| i + 1);
    &page.items[start..k + runs]
}

#[test]
fn a_dimension_has_witness_lines_arrowheads_and_a_level_boxed_value() {
    let page = sheet();
    // The bar's height: (26", 0) to (26", 34.5"), set off 3" to the right (a → b is up).
    let items = dim_items(&page, "34", 5);
    let (a, b) = (pt(78.0, 0.0), pt(78.0, 103.5));
    let (a1, b1) = (pt(87.0, 0.0), pt(87.0, 103.5));
    // Witness lines from the points measured, 3 pt past the dimension line.
    assert!(is_line(&items[0], a, pt(90.0, 0.0)), "{:?}", items[0].prim);
    assert!(is_line(&items[1], b, pt(90.0, 103.5)));
    // The line, between its arrowheads.
    let Prim::Line(p, q) = &items[2].prim else {
        panic!()
    };
    assert!((p.x - a1.x).abs() < 1e-9 && (q.x - a1.x).abs() < 1e-9);
    assert!(p.y > a1.y && q.y < b1.y);
    // Filled arrowheads with their points on the witness lines, pointing outward.
    let tips: Vec<(DVec2, DVec2)> = items[3..5]
        .iter()
        .map(|i| match &i.prim {
            Prim::Fill {
                rings, mask: false, ..
            } => (rings[0][0], (rings[0][1] + rings[0][2]) / 2.0),
            other => panic!("an arrowhead: {other:?}"),
        })
        .collect();
    assert!(close(tips[0].0, a1) && tips[0].1.y > a1.y);
    assert!(close(tips[1].0, b1) && tips[1].1.y < b1.y);
    // The value's box: paper, then its outline, centred on the line.
    let (min, max) = fill_box(&items[5]).expect("paper under the value");
    assert!(matches!(
        &items[6].prim,
        Prim::Polyline { closed: true, .. }
    ));
    assert!(close((min + max) / 2.0, (a1 + b1) / 2.0));
    assert!(
        ((max.y - min.y) / MM_PER_PT - 12.9).abs() < 1e-6,
        "an 8 pt value's box"
    );
    // The text is level, though the dimension is upright; its fraction is stacked: the
    // numerator small and raised, the denominator small on the baseline.
    let runs: Vec<(&str, DVec2, f64, f64)> = items[7..]
        .iter()
        .map(|i| match &i.prim {
            Prim::Text {
                text,
                at,
                height,
                angle,
                ..
            } => (text.as_str(), *at, *height, *angle),
            other => panic!("text: {other:?}"),
        })
        .collect();
    let said: Vec<&str> = runs.iter().map(|r| r.0).collect();
    assert_eq!(said, ["34", "1", "/", "2", "\""]);
    assert!(runs.iter().all(|r| r.3 == 0.0), "never turned");
    assert!((runs[1].2 / runs[0].2 - 0.7).abs() < 1e-9);
    assert!((runs[1].1.y + runs[1].2 - (runs[0].1.y + runs[0].2)).abs() < 1e-9);
    assert!((runs[3].1.y - runs[0].1.y).abs() < 1e-9 && runs[3].2 == runs[1].2);
    assert!(runs.windows(2).all(|w| w[0].1.x < w[1].1.x));
    // All of it inside the box.
    assert!(runs[0].1.x > min.x && runs[4].1.x < max.x);
    assert!(runs[0].1.y > min.y && runs[0].1.y + runs[0].2 < max.y);
}

#[test]
fn a_dimension_with_a_note_has_two_lines_and_no_witness_lines_at_no_offset() {
    let page = sheet();
    let k = index_of(
        &page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == "(VIF)"),
    );
    // … line, two arrowheads, paper, outline, `36"`, `(VIF)`.
    let (min, max) = fill_box(&page.items[k - 3]).expect("paper");
    assert!(
        ((max.y - min.y) / MM_PER_PT - 22.5).abs() < 1e-6,
        "a two-line box"
    );
    assert!(close((min + max) / 2.0, pt(54.0, 285.0)));
    let line_of = |i: usize| match &page.items[i].prim {
        Prim::Text { at, text, .. } => (*at, text.clone()),
        other => panic!("{other:?}"),
    };
    let (value, note) = (line_of(k - 1), line_of(k));
    assert_eq!(value.1, "36\"");
    // 1.2 × 8 pt from line to line.
    assert!(((value.0.y - note.0.y) / MM_PER_PT - 9.6).abs() < 1e-6);
    assert!(matches!(
        &page.items[k - 4].prim,
        Prim::Fill { mask: false, .. }
    ));
    assert!(matches!(
        &page.items[k - 5].prim,
        Prim::Fill { mask: false, .. }
    ));
    assert!(is_line(
        &page.items[k - 6],
        pt(0.0, 285.0) + DVec2::X * 2.215 * MM_PER_PT,
        pt(108.0, 285.0) - DVec2::X * 2.215 * MM_PER_PT
    ));
    // Before it is the dimension before, not a witness line.
    assert!(matches!(&page.items[k - 7].prim, Prim::Text { .. }));
}

#[test]
fn a_short_dimension_puts_its_value_beside_the_line() {
    let style = Style::office();
    let dim = |length: f64| {
        let d = Drawing {
            notes: vec![noted(
                "d",
                Note::Dim {
                    a: DVec2::new(0.0, 0.0),
                    b: DVec2::new(length, 0.0),
                    offset: 4.0,
                    text: "2 1/2\"".into(),
                    note: String::new(),
                    drives: None,
                },
            )],
            ..Drawing::default()
        };
        let mut page = blank(36.0, 24.0);
        to_page(&d, SCALE, AT, &style, &mut page);
        page
    };
    // 2 1/2" is 7.5 pt: no room for the box, nor for two arrowheads inside.
    let short = dim(2.5);
    let (min, _) = short.items.iter().find_map(fill_box).expect("the box");
    let line_y = pt(0.0, 12.0).y;
    assert!(
        min.y > line_y,
        "the box is past the line, away from the thing"
    );
    let tips: Vec<&Vec<DVec2>> = short
        .items
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Fill {
                rings, mask: false, ..
            } => Some(&rings[0]),
            _ => None,
        })
        .collect();
    assert_eq!(tips.len(), 2);
    assert!(
        close(tips[0][0], pt(0.0, 12.0)) && tips[0][1].x < tips[0][0].x,
        "pointing in"
    );
    assert!(close(tips[1][0], pt(7.5, 12.0)) && tips[1][1].x > tips[1][0].x);
    // 20" is 60 pt: the box is on the line.
    let long = dim(20.0);
    let (min, max) = long.items.iter().find_map(fill_box).expect("the box");
    assert!(close((min + max) / 2.0, pt(30.0, 12.0)));
}

#[test]
fn ticks_when_the_style_asks_for_them() {
    let style = Style {
        dim_end: DimEnd::Tick,
        ..Style::office()
    };
    let d = Drawing {
        notes: vec![noted(
            "d",
            Note::Dim {
                a: DVec2::ZERO,
                b: DVec2::new(20.0, 0.0),
                offset: 4.0,
                text: "20\"".into(),
                note: String::new(),
                drives: None,
            },
        )],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &style, &mut page);
    assert!(
        !page
            .items
            .iter()
            .any(|i| matches!(&i.prim, Prim::Fill { mask: false, .. }))
    );
    let slashes = page
        .items
        .iter()
        .filter(|i| matches!(&i.prim, Prim::Line(p, q) if ((*q - *p).length() / MM_PER_PT - style.tick).abs() < 1e-6))
        .count();
    assert_eq!(slashes, 2);
}

#[test]
fn a_title_is_a_numbered_bubble_bold_text_on_a_rule() {
    let page = sheet();
    let k = index_of(
        &page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == "7"),
    );
    // The rule: from the bubble's right edge, 24 pt under the floor line, to under the
    // frame's right edge (the title is as wide as it says: 74" is 222 pt; its text is
    // shorter here).
    let rule = &page.items[k - 3];
    assert!(
        is_line(rule, pt(27.0, -24.0), pt(222.0, -24.0)),
        "{:?}",
        rule.prim
    );
    assert!((rule.pen.width - 0.709 * MM_PER_PT).abs() < 1e-9);
    assert_eq!(rule.pen.color, Rgb([0x1e, 0x1e, 0x1e]));
    // The bubble: 27 pt across, its left edge under the frame's, over paper.
    assert!(fill_box(&page.items[k - 2]).is_some());
    let Prim::Circle { center, radius } = &page.items[k - 1].prim else {
        panic!("the bubble");
    };
    assert!(close(*center, pt(13.5, -24.0)));
    assert!((radius / MM_PER_PT - 13.5).abs() < 1e-9);
    // The number, bold and centred in it.
    let Prim::Text {
        at,
        height,
        align: Align::Center,
        style,
        ..
    } = &page.items[k].prim
    else {
        panic!("the number");
    };
    assert!(style.bold);
    assert!((at.x - center.x).abs() < 1e-9 && (at.y + height / 2.0 - center.y).abs() < 1e-9);
    // The title: bold 13.5 pt, 13 pt right of the bubble, its baseline 4 pt over the rule.
    let Prim::Text {
        at,
        height,
        align: Align::Left,
        style,
        text,
        ..
    } = &page.items[k + 1].prim
    else {
        panic!("the title");
    };
    assert_eq!(text, "Rooms - Room 2 - View 3");
    assert!(style.bold);
    assert!(close(*at, pt(40.0, -20.0)));
    assert!((height - 13.5 * MM_PER_PT * drift_draft::font::cap_ratio()).abs() < 1e-9);
    // No scale was given, so none is drawn: the key's diamond is next.
    assert!(matches!(&page.items[k + 2].prim, Prim::Polyline { .. }));
}

#[test]
fn a_title_with_a_scale_says_it_under_the_rule_and_a_long_one_has_a_longer_rule() {
    let style = Style::office();
    let d = Drawing {
        notes: vec![noted(
            "t",
            Note::Title {
                at: DVec2::ZERO,
                number: "12".into(),
                title: "A Room With A Long Name - View 1".into(),
                scale: "1/2\" = 1'-0\"".into(),
                width: 20.0,
            },
        )],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &style, &mut page);
    let all = texts(&page);
    let title = all
        .iter()
        .find(|t| t.0.starts_with("A Room"))
        .expect("title");
    let scale = all.iter().find(|t| t.0.starts_with("1/2")).expect("scale");
    assert!((scale.1.x - title.1.x).abs() < 1e-9);
    assert!(((pt(0.0, -24.0).y - scale.1.y) / MM_PER_PT - style.scale_drop).abs() < 1e-9);
    let Prim::Line(_, end) = &page.items[0].prim else {
        panic!("the rule")
    };
    let text_end = title.1.x + page::styled_width(title.0, title.2, TextStyle::BOLD);
    assert!(end.x > text_end, "the rule runs under all of the title");
}

#[test]
fn a_key_is_a_diamond_round_a_circle_with_a_number_at_each_point() {
    let page = sheet();
    let c = AT + DVec2::new(140.0, 50.0) * (MM_PER_IN / SCALE);
    let k = index_of(
        &page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == "204"),
    );
    let Prim::Polyline {
        points,
        closed: true,
    } = &page.items[k - 3].prim
    else {
        panic!("the diamond");
    };
    assert_eq!(points.len(), 4);
    for p in points {
        assert!((((*p - c).length()) / MM_PER_PT - 35.23 / 2.0).abs() < 1e-9);
        assert!(
            (p.x - c.x).abs() < 1e-9 || (p.y - c.y).abs() < 1e-9,
            "points up, down and across"
        );
    }
    assert!((page.items[k - 3].pen.width - MM_PER_PT).abs() < 1e-9);
    assert!(
        fill_box(&page.items[k - 2]).is_some(),
        "the circle knocks out the plan"
    );
    let Prim::Circle { center, radius } = &page.items[k - 1].prim else {
        panic!("the circle");
    };
    assert!(close(*center, c) && (radius / MM_PER_PT - 24.9 / 2.0).abs() < 1e-9);
    // The view looking north (90°) has its number over the key; east, to the right.
    let all = texts(&page);
    let number = |n: &str| {
        let t = all.iter().rev().find(|t| t.0 == n).expect("a number");
        DVec2::new(t.1.x, t.1.y + t.2 / 2.0) - c
    };
    let out = 23.0 * MM_PER_PT;
    assert!(close(number("1"), DVec2::new(0.0, out)));
    assert!(close(number("2"), DVec2::new(out, 0.0)));
    assert!(close(number("3"), DVec2::new(0.0, -out)));
    assert!(close(number("4"), DVec2::new(-out, 0.0)));
}

#[test]
fn text_notes_are_placed_by_their_anchor_and_framed_where_they_are() {
    let style = Style::office();
    let text = |anchor, frame, upright| {
        let d = Drawing {
            notes: vec![noted(
                "t",
                Note::Text {
                    at: DVec2::new(24.0, 24.0),
                    text: "EQ".into(),
                    look: TextLook::Note,
                    anchor,
                    frame,
                    upright,
                },
            )],
            ..Drawing::default()
        };
        let mut page = blank(36.0, 24.0);
        to_page(&d, SCALE, AT, &style, &mut page);
        page
    };
    let at = pt(72.0, 72.0);
    let cap = 8.0 * MM_PER_PT * drift_draft::font::cap_ratio();
    let w = page::styled_width("EQ", cap, TextStyle::REGULAR);
    // The text's start, middle or end is at the point, half a capital under it.
    for (anchor, align) in [
        (Anchor::Start, Align::Left),
        (Anchor::Middle, Align::Center),
        (Anchor::End, Align::Right),
    ] {
        let page = text(anchor, Frame::None, false);
        assert_eq!(page.items.len(), 1);
        let t = texts(&page)[0];
        assert!(close(t.1, at + DVec2::new(0.0, -cap / 2.0)), "{anchor:?}");
        assert_eq!(t.3, align);
    }
    // Ending at the point, its box is to the left of it.
    let page = text(Anchor::End, Frame::Box, false);
    let (min, max) = page.items.iter().find_map(fill_box).expect("the box");
    assert!(close((min + max) / 2.0, at - DVec2::new(w / 2.0, 0.0)));
    // A box goes round the text wherever the anchor puts it.
    let page = text(Anchor::Start, Frame::Box, false);
    let (min, max) = page.items.iter().find_map(fill_box).expect("the box");
    assert!(close((min + max) / 2.0, at + DVec2::new(w / 2.0, 0.0)));
    assert!(((max.y - min.y) / MM_PER_PT - 13.6).abs() < 1e-6);
    // Upright: reading upward, its middle still at the point.
    let page = text(Anchor::Middle, Frame::Box, true);
    let (min, max) = page.items.iter().find_map(fill_box).expect("the box");
    assert!(close((min + max) / 2.0, at));
    assert!(
        ((max.x - min.x) / MM_PER_PT - 13.6).abs() < 1e-6,
        "the box is turned too"
    );
    let Some(Prim::Text {
        at: base,
        angle,
        align: Align::Center,
        ..
    }) = page.items.last().map(|i| &i.prim)
    else {
        panic!()
    };
    assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert!(close(*base, at + DVec2::new(cap / 2.0, 0.0)));
    // Starting at the point and upright, it runs up from it: its box is above the point.
    let page = text(Anchor::Start, Frame::Box, true);
    let (min, max) = page.items.iter().find_map(fill_box).expect("the box");
    assert!(close((min + max) / 2.0, at + DVec2::new(0.0, w / 2.0)));
    // A circle is the view number's bubble.
    let page = text(Anchor::Middle, Frame::Circle, false);
    assert!(page.items.iter().any(
        |i| matches!(&i.prim, Prim::Circle { center, radius } if close(*center, at) && (radius / MM_PER_PT - 13.5).abs() < 1e-9)
    ));
}

#[test]
fn a_notes_extent_is_what_it_covers_of_the_view() {
    let style = Style::office();
    let tag = Note::Tag {
        at: DVec2::new(16.0, 24.0),
        to: None,
        text: "T-11".into(),
    };
    let [min, max] = note_extent(&tag, SCALE, &style).expect("a tag covers something");
    let size = tag_size_pt("T-11", &style) / 3.0;
    assert!(close((min + max) / 2.0, DVec2::new(16.0, 24.0)));
    assert!(close(max - min, size), "{} against {size}", max - min);
    // At a smaller scale the same tag covers more of the room.
    let [min, max] = note_extent(&tag, 48.0, &style).expect("a tag");
    assert!(close(max - min, size * 2.0));
    // A leader reaches its point.
    let led = Note::Tag {
        at: DVec2::new(16.0, 24.0),
        to: Some(DVec2::new(40.0, 2.0)),
        text: "T-11".into(),
    };
    let [min, max] = note_extent(&led, SCALE, &style).expect("a tag");
    assert!(min.y <= 2.0 + 1e-9 && max.x >= 40.0 - 1e-9);
}

#[test]
fn fills_come_before_what_is_drawn_over_them() {
    let page = sheet();
    // The wainscot's paper, then its joints, then the door's paper over them, then the
    // door's own lines, the frame, and the notes last.
    let wainscot = index_of(&page, |i| fill_box(i).is_some());
    let first_joint = index_of(&page, |i| i.layer == "Joints");
    let last_joint = page
        .items
        .iter()
        .rposition(|i| i.layer == "Joints")
        .expect("joints");
    let door = index_of(&page, |i| {
        fill_box(i)
            .is_some_and(|(min, max)| close(min, pt(108.0, 0.0)) && close(max, pt(216.0, 294.0)))
    });
    let door_line = index_of(&page, |i| is_line(i, pt(114.0, 240.0), pt(210.0, 240.0)));
    let frame = index_of(&page, |i| i.layer == "Cut");
    let first_note = index_of(&page, |i| i.layer == NOTES_LAYER);
    assert!(wainscot < first_joint);
    assert!(last_joint < door, "the door hides the joints behind it");
    assert!(door < door_line && door_line < frame && frame < first_note);
    // Every paper fill of a shape is followed at once by its own outline.
    for (k, item) in page.items.iter().enumerate().take(first_note) {
        if fill_box(item).is_some() {
            assert!(matches!(
                &page.items[k + 1].prim,
                Prim::Polyline { closed: true, .. }
            ));
            assert_eq!(page.items[k + 1].layer, item.layer);
        }
    }
    // Each tag's paper is over the joints and under its own text.
    let tag = index_of(
        &page,
        |i| matches!(&i.prim, Prim::Text { text, .. } if text == "T-11"),
    );
    assert!(last_joint < tag - 2);
}

/// Where in an SVG the path filling the box `min`..`max` (page mm) with white starts.
fn svg_white_box(svg: &str, page_height: f64, min: DVec2, max: DVec2) -> Option<usize> {
    let num = |v: f64| {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    let corner = format!("M{} {}", num(min.x), num(page_height - min.y));
    let _ = max;
    svg.match_indices("<path").map(|(i, _)| i).find(|&i| {
        let end = svg[i..].find("/>").map_or(svg.len(), |e| i + e);
        let path = &svg[i..end];
        path.contains(r##"fill="#ffffff""##) && path.contains(&corner)
    })
}

#[test]
fn the_svg_keeps_paper_over_what_it_hides() {
    let page = sheet();
    let out = svg(&page);
    assert!(out.starts_with("<?xml"));
    assert!(
        out.contains(r#"width="914.4mm" height="609.6mm""#),
        "36 × 24 inches"
    );
    // The door's paper comes after every joint it covers and before the door's own lines.
    let door = svg_white_box(&out, page.size.y, pt(108.0, 0.0), pt(216.0, 294.0))
        .expect("the door's paper is a white path");
    let joint_width = format!(r#"stroke-width="{:.4}"#, 0.177 * MM_PER_PT);
    let joint_width = joint_width.trim_end_matches('0');
    let joints: Vec<usize> = out.match_indices(joint_width).map(|(i, _)| i).collect();
    assert!(
        !joints.is_empty(),
        "joints are drawn in their pen: {joint_width}"
    );
    assert!(
        joints.iter().all(|&j| j < door),
        "no joint is written after the door's paper"
    );
    // The tag's paper is after the joints too, and its text after that.
    let tag = out.find(">T-11<").expect("the tag's text");
    let boxes: Vec<usize> = out
        .match_indices(r##"fill="#ffffff""##)
        .map(|(i, _)| i)
        .filter(|&i| i < tag)
        .collect();
    let under = *boxes.last().expect("paper under the tag");
    assert!(joints.iter().all(|&j| j < under));
    // Text is text.
    for said in [
        "T-8",
        "WC-4",
        "PT-10",
        "HW-4",
        "(VIF)",
        "Rooms - Room 2 - View 3",
        "204",
    ] {
        assert!(out.contains(&format!(">{said}<")), "{said}");
    }
    assert!(out.contains(r#"font-weight="700""#));
}

#[test]
fn the_pdf_is_one_page_of_the_sheets_size_with_its_text_and_its_fills_first() {
    let page = sheet();
    let bytes = pdf(std::slice::from_ref(&page), "Room elevations");
    assert!(bytes.starts_with(b"%PDF-"));
    let plain = String::from_utf8_lossy(&bytes).into_owned();
    assert_eq!(
        plain.matches("/Type /Page ").count() + plain.matches("/Type /Page\n").count(),
        1
    );
    assert!(plain.contains("/Count 1"));
    // 36 × 24 inches is 2592 × 1728 pt.
    assert!(
        plain.contains("/MediaBox [0 0 2592 1728]"),
        "{}",
        &plain[..plain.len().min(600)]
    );
    assert!(plain.contains("(Room elevations)"));
    // Its text can be searched for.
    let text = drift_io::pdf::searchable(&bytes);
    for said in [
        "T-8",
        "T-11",
        "WC-4",
        "PT-10",
        "HW-4",
        "VIF",
        "Rooms - Room 2 - View 3",
        "204",
    ] {
        assert!(
            text.contains(&format!("({said})")) || text.contains(&format!("({said}\\)")),
            "{said}"
        );
    }
    // In the page's content, the door's paper is painted after the last joint and before the
    // frame, and the frame before the first text.
    let content = String::from_utf8_lossy(&drift_io::pdf::inflated(&bytes)).into_owned();
    let last_joint = content.rfind("0.177 w").expect("joints in their pen");
    let white: Vec<usize> = content.match_indices("1 1 1 rg").map(|(i, _)| i).collect();
    let frame = content.find("0.992 w").expect("the frame in its pen");
    let first_text = content.find("BT").expect("text");
    assert!(
        white
            .first()
            .is_some_and(|&w| w < content.find("0.177 w").unwrap_or(0))
    );
    assert!(
        white.iter().any(|&w| w > last_joint && w < frame),
        "the door over the joints"
    );
    assert!(last_joint < frame && frame < first_text);
    // Two pages make two.
    let two = pdf(&[page.clone(), page], "Two");
    assert!(String::from_utf8_lossy(&two).contains("/Count 2"));
}

/// Writes the sample sheet where `ROOMS_SHEET_OUT` says, to be looked at.
#[test]
fn writes_the_sample_sheet_when_asked() {
    let Ok(dir) = std::env::var("ROOMS_SHEET_OUT") else {
        return;
    };
    let page = sheet();
    let dir = std::path::Path::new(&dir);
    std::fs::write(dir.join("room.svg"), svg(&page)).expect("the svg is written");
    std::fs::write(dir.join("room.pdf"), pdf(&[page], "Room elevations")).expect("the pdf");
    let page = odds();
    std::fs::write(dir.join("odds.svg"), svg(&page)).expect("the svg is written");
    std::fs::write(dir.join("odds.pdf"), pdf(&[page], "Odds")).expect("the pdf");
}

/// The things the room's elevation has none of: a hidden outline, notes of several lines,
/// dimensions every way round and one too short for its value, text every way.
fn odds() -> page::Drawing {
    let dim = |a: (f64, f64), b: (f64, f64), offset: f64, text: &str, note: &str| Note::Dim {
        a: DVec2::new(a.0, a.1),
        b: DVec2::new(b.0, b.1),
        offset,
        text: text.to_owned(),
        note: note.to_owned(),
        drives: None,
    };
    let text = |at: (f64, f64), text: &str, anchor, frame, upright| Note::Text {
        at: DVec2::new(at.0, at.1),
        text: text.to_owned(),
        look: TextLook::Note,
        anchor,
        frame,
        upright,
    };
    let d = Drawing {
        shapes: vec![
            area(
                rect(0.0, 0.0, 60.0, 60.0),
                Fill::Tone("#C0C0C0".into()),
                Some(Pen::Cut),
            ),
            area(rect(6.0, 6.0, 54.0, 54.0), Fill::Paper, Some(Pen::Object)),
            area(rect(12.0, 30.0, 36.0, 48.0), Fill::None, Some(Pen::Hidden)),
            area(circle((45.0, 15.0), 6.0), Fill::None, Some(Pen::Hidden)),
        ],
        notes: vec![
            noted("a", dim((0.0, 0.0), (60.0, 0.0), -6.0, "60\"", "")),
            noted(
                "b",
                dim((60.0, 0.0), (60.0, 60.0), -6.0, "60\"", "J. BOX O.C."),
            ),
            noted("c", dim((60.0, 60.0), (0.0, 60.0), -6.0, "EQ", "")),
            noted("d", dim((0.0, 60.0), (0.0, 0.0), -6.0, "59 7/8\"", "(VIF)")),
            noted("e", dim((12.0, 30.0), (14.5, 30.0), -4.0, "2 1/2\"", "")),
            noted("f", dim((12.0, 30.0), (36.0, 48.0), 3.0, "30\"", "")),
            noted(
                "g",
                Note::Tag {
                    at: DVec2::new(90.0, 45.0),
                    to: Some(DVec2::new(51.0, 15.0)),
                    text: "CENTER ON\nFAUCET\n(VIF)".to_owned(),
                },
            ),
            noted(
                "h",
                text((80.0, 20.0), "START", Anchor::Start, Frame::None, false),
            ),
            noted(
                "i",
                text((80.0, 14.0), "MIDDLE", Anchor::Middle, Frame::Box, false),
            ),
            noted(
                "j",
                text((80.0, 6.0), "END\nOF IT", Anchor::End, Frame::Box, false),
            ),
            noted(
                "k",
                text((100.0, 10.0), "UPRIGHT", Anchor::Start, Frame::Box, true),
            ),
            noted(
                "l",
                text((110.0, 20.0), "12", Anchor::Middle, Frame::Circle, false),
            ),
        ],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &Style::office(), &mut page);
    page
}

/// One note alone on a page.
fn page_of(note: Note) -> page::Drawing {
    let d = Drawing {
        notes: vec![noted("n", note)],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &Style::office(), &mut page);
    page
}

fn lines_of(page: &page::Drawing) -> Vec<(DVec2, DVec2)> {
    page.items
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Line(a, b) => Some((*a, *b)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_title_with_no_width_has_the_usual_rule_from_its_bubble() {
    let page = page_of(Note::Title {
        at: DVec2::ZERO,
        number: "1".into(),
        title: "Plan".into(),
        scale: String::new(),
        width: 0.0,
    });
    // 3.5" of rule from the bubble's right edge.
    assert!(is_line(
        &page.items[0],
        pt(27.0, -24.0),
        pt(27.0 + 252.6, -24.0)
    ));
}

#[test]
fn a_dimensions_offset_is_to_the_left_of_a_to_b() {
    let dim = |a: (f64, f64), b: (f64, f64), offset: f64| {
        page_of(Note::Dim {
            a: DVec2::new(a.0, a.1),
            b: DVec2::new(b.0, b.1),
            offset,
            text: String::new(),
            note: String::new(),
            drives: None,
        })
    };
    // The line itself is the third line: after the two witness lines.
    let line = |page: &page::Drawing| lines_of(page)[2];
    // Left to right, the left is up; right to left, down.
    let (p, q) = line(&dim((0.0, 10.0), (40.0, 10.0), 4.0));
    assert!((p.y - pt(0.0, 42.0).y).abs() < 1e-9 && (q.y - p.y).abs() < 1e-9);
    let (p, _) = line(&dim((40.0, 10.0), (0.0, 10.0), 4.0));
    assert!((p.y - pt(0.0, 18.0).y).abs() < 1e-9);
    // Upward, the left is to the left (smaller x); a negative offset is to the right.
    let (p, _) = line(&dim((10.0, 0.0), (10.0, 40.0), 4.0));
    assert!((p.x - pt(18.0, 0.0).x).abs() < 1e-9);
    let page = dim((10.0, 0.0), (10.0, 40.0), -4.0);
    let (p, _) = line(&page);
    assert!((p.x - pt(42.0, 0.0).x).abs() < 1e-9);
    // Its witness lines run from the points measured to 3 pt past the line, on its side.
    let w = lines_of(&page);
    assert!(close(w[0].0, pt(30.0, 0.0)) && close(w[0].1, pt(45.0, 0.0)));
    assert!(close(w[1].0, pt(30.0, 120.0)) && close(w[1].1, pt(45.0, 120.0)));
}

#[test]
fn a_tag_of_several_lines_is_a_taller_box_as_wide_as_its_widest() {
    let style = Style::office();
    let page = page_of(Note::Tag {
        at: DVec2::new(20.0, 20.0),
        to: None,
        text: "CENTER ON\nFAUCET\n(VIF)".into(),
    });
    let (min, max) = page.items.iter().find_map(fill_box).expect("the box");
    let c = pt(60.0, 60.0);
    assert!(close((min + max) / 2.0, c));
    // Three lines 9.6 pt apart: 8 + 2 × 9.6 + 5.6.
    assert!(((max.y - min.y) / MM_PER_PT - 32.8).abs() < 1e-6);
    let cap = 8.0 * MM_PER_PT * drift_draft::font::cap_ratio();
    let widest = page::styled_width("CENTER ON", cap, TextStyle::REGULAR);
    assert!(((max.x - min.x) - widest - 6.5 * MM_PER_PT).abs() < 1e-6);
    // Each line is its own text, centred, first at the top, the middle one's capitals
    // about the box's middle.
    let all = texts(&page);
    let said: Vec<&str> = all.iter().map(|t| t.0).collect();
    assert_eq!(said, ["CENTER ON", "FAUCET", "(VIF)"]);
    assert!(
        all.iter()
            .all(|t| t.3 == Align::Center && (t.1.x - c.x).abs() < 1e-9)
    );
    assert!((all[1].1.y + cap / 2.0 - c.y).abs() < 1e-9);
    assert!(((all[0].1.y - all[1].1.y) / MM_PER_PT - 9.6).abs() < 1e-9);
    assert!(((all[1].1.y - all[2].1.y) / MM_PER_PT - 9.6).abs() < 1e-9);
    // Nothing has a line break in it, and the size says the same as what is drawn.
    assert!(all.iter().all(|t| !t.0.contains('\n')));
    let size = tag_size_pt("CENTER ON\nFAUCET\n(VIF)", &style);
    assert!((size.y - 32.8).abs() < 1e-9);
    assert!((size.x * MM_PER_PT - (max.x - min.x)).abs() < 1e-6);
}

#[test]
fn a_text_note_of_several_lines_is_stacked_about_its_point() {
    let page = page_of(Note::Text {
        at: DVec2::new(20.0, 20.0),
        text: "GENERAL\nNOTES".into(),
        look: TextLook::Note,
        anchor: Anchor::End,
        frame: Frame::Box,
        upright: false,
    });
    let c = pt(60.0, 60.0);
    let cap = 8.0 * MM_PER_PT * drift_draft::font::cap_ratio();
    let all = texts(&page);
    assert_eq!(all.len(), 2);
    // Both end at the point; one is 4.8 pt over the middle and one under.
    assert!(
        all.iter()
            .all(|t| t.3 == Align::Right && (t.1.x - c.x).abs() < 1e-9)
    );
    assert!(((all[0].1.y + cap / 2.0 - c.y) / MM_PER_PT - 4.8).abs() < 1e-9);
    assert!(((all[1].1.y + cap / 2.0 - c.y) / MM_PER_PT + 4.8).abs() < 1e-9);
    let (min, max) = page.items.iter().find_map(fill_box).expect("the box");
    assert!(((max.y - min.y) / MM_PER_PT - (8.0 + 9.6 + 5.6)).abs() < 1e-6);
    assert!((max.x - c.x - 3.25 * MM_PER_PT).abs() < 1e-6);
}

#[test]
fn a_leader_leaves_the_box_on_the_way_to_its_point_whichever_way_that_is() {
    let style = Style::office();
    let at = DVec2::new(40.0, 40.0);
    let half = tag_size_pt("HW-4", &style) * MM_PER_PT / 2.0;
    let c = pt(120.0, 120.0);
    for to in [
        (40.0, 10.0),
        (40.0, 70.0),
        (5.0, 40.0),
        (75.0, 40.0),
        (70.0, 60.0),
    ] {
        let to = DVec2::new(to.0, to.1);
        let page = page_of(Note::Tag {
            at,
            to: Some(to),
            text: "HW-4".into(),
        });
        let tip = AT + to * (MM_PER_IN / SCALE);
        let (from, end) = lines_of(&page)[0];
        // It starts on the box's edge, on the line from the middle to the point.
        let d = from - c;
        let on_edge = ((d.x.abs() - half.x).abs() < 1e-6 && d.y.abs() <= half.y + 1e-6)
            || ((d.y.abs() - half.y).abs() < 1e-6 && d.x.abs() <= half.x + 1e-6);
        assert!(on_edge, "{to:?}: {d:?}");
        assert!(d.perp_dot(tip - c).abs() < 1e-6 && d.dot(tip - c) > 0.0);
        // It stops inside the arrowhead, whose point is on the thing.
        assert!((end - tip).length() < 4.43 * MM_PER_PT);
        let Prim::Fill { rings, .. } = &page.items[1].prim else {
            panic!("the arrowhead")
        };
        assert!(close(rings[0][0], tip));
    }
    // A point inside the box has no leader.
    let page = page_of(Note::Tag {
        at,
        to: Some(at + DVec2::new(0.5, 0.5)),
        text: "HW-4".into(),
    });
    assert!(lines_of(&page).is_empty());
    assert_eq!(page.items.len(), 3);
}

fn hidden(rings: Vec<Vec<DVec2>>, closed: bool) -> page::Drawing {
    let d = Drawing {
        shapes: vec![Shape {
            rings,
            closed,
            fill: Fill::None,
            pen: Some(Pen::Hidden),
            of: None,
        }],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &Style::office(), &mut page);
    page
}

#[test]
fn a_hidden_line_is_cut_into_the_styles_dashes() {
    // 20" is 60 pt: dashes of 2.8 pt every 5.6 pt, the first at the start.
    let page = hidden(vec![vec![DVec2::ZERO, DVec2::new(20.0, 0.0)]], false);
    let dashes = lines_of(&page);
    assert_eq!(dashes.len(), 11);
    for (i, (a, b)) in dashes.iter().enumerate() {
        let from = 5.6 * i as f64;
        assert!(close(*a, pt(from, 0.0)), "{i}");
        assert!(close(*b, pt((from + 2.8).min(60.0), 0.0)), "{i}");
    }
    let item = &page.items[0];
    assert_eq!(item.layer, "Hidden");
    assert_eq!(item.pen.line_type, LineType::Continuous);
    assert!((item.pen.width - 0.283 * MM_PER_PT).abs() < 1e-12);
    // The pattern runs on round a corner: a 4 pt square's outline is 16 pt, and the
    // dash from 5.6 to 8.4 turns the corner at 8.
    let s = 4.0 / 3.0;
    let page = hidden(vec![rect(0.0, 0.0, s, s)], true);
    let total: f64 = page
        .items
        .iter()
        .map(|i| match &i.prim {
            Prim::Line(a, b) => (*b - *a).length(),
            Prim::Polyline {
                points,
                closed: false,
            } => points.windows(2).map(|w| (w[1] - w[0]).length()).sum(),
            other => panic!("{other:?}"),
        })
        .sum();
    // Dashes at 0, 5.6 and 11.2: three of 2.8 pt.
    assert_eq!(page.items.len(), 3);
    assert!((total / MM_PER_PT - 8.4).abs() < 1e-6, "{total}");
    let Prim::Polyline { points, .. } = &page.items[1].prim else {
        panic!("the dash round the corner")
    };
    assert!(close(points[0], pt(4.0, 1.6)));
    assert!(close(points[1], pt(4.0, 4.0)));
    assert!(close(points[2], pt(3.6, 4.0)));
}

#[test]
fn a_hidden_line_is_dashed_in_the_svg_and_the_pdf() {
    let page = hidden(vec![vec![DVec2::ZERO, DVec2::new(20.0, 0.0)]], false);
    assert_eq!(svg(&page).matches("<path").count(), 11);
    let content =
        String::from_utf8_lossy(&drift_io::pdf::inflated(&pdf(&[page], "t"))).into_owned();
    assert_eq!(content.matches(" l S\n").count(), 11, "{content}");
    // Solid strokes: the dashes are the items themselves.
    assert_eq!(
        content.matches("[] 0 d").count(),
        content.matches(" 0 d\n").count()
    );
}

#[test]
fn a_style_whose_hidden_pen_has_no_dashes_still_dashes_hidden_lines() {
    let mut style = Style::office();
    style.hidden.dash = None;
    let d = Drawing {
        shapes: vec![line((0.0, 0.0), (20.0, 0.0), Pen::Hidden)],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &style, &mut page);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].pen.line_type, LineType::Hidden);
    // Dashes that are no pattern, or far too many, fall back the same way.
    style.hidden.dash = Some([0.0, -1.0]);
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &style, &mut page);
    assert_eq!(page.items[0].pen.line_type, LineType::Hidden);
    style.hidden.dash = Some([1e-4, 1e-4]);
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &style, &mut page);
    assert_eq!(page.items.len(), 1);
}

#[test]
fn an_area_with_a_hole_is_filled_round_it() {
    let d = Drawing {
        shapes: vec![Shape {
            rings: vec![rect(0.0, 0.0, 40.0, 40.0), rect(10.0, 10.0, 30.0, 30.0)],
            closed: true,
            fill: Fill::Tone("#c0c0c0".into()),
            pen: Some(Pen::Cut),
            of: None,
        }],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &Style::office(), &mut page);
    // One fill of both rings, then each ring's outline.
    assert_eq!(page.items.len(), 3);
    let Prim::Fill {
        rings,
        triangles,
        mask: false,
    } = &page.items[0].prim
    else {
        panic!("the fill")
    };
    assert_eq!(rings.len(), 2);
    assert_eq!(page.items[0].pen.color, Rgb([0xc0, 0xc0, 0xc0]));
    // The triangles cover the area less the hole: 120² − 60² square points.
    let area: f64 = triangles
        .iter()
        .map(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() / 2.0)
        .sum();
    assert!(
        (area / (MM_PER_PT * MM_PER_PT) - 10_800.0).abs() < 1.0,
        "{area}"
    );
    assert!(matches!(
        &page.items[1].prim,
        Prim::Polyline { closed: true, .. }
    ));
    assert!(matches!(
        &page.items[2].prim,
        Prim::Polyline { closed: true, .. }
    ));
    // Even-odd in both outputs, so the hole stays open.
    assert!(svg(&page).contains("fill-rule=\"evenodd\""));
}

#[test]
fn a_ring_with_a_bad_point_is_left_out_whole_and_the_rest_drawn() {
    let bad = vec![
        DVec2::ZERO,
        DVec2::new(f64::NAN, 5.0),
        DVec2::new(10.0, 10.0),
        DVec2::new(0.0, 10.0),
    ];
    let d = Drawing {
        shapes: vec![Shape {
            rings: vec![rect(0.0, 0.0, 40.0, 40.0), bad],
            closed: true,
            fill: Fill::Paper,
            pen: Some(Pen::Object),
            of: None,
        }],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &Style::office(), &mut page);
    assert_eq!(page.items.len(), 2);
    let Prim::Fill { rings, .. } = &page.items[0].prim else {
        panic!("the fill")
    };
    assert_eq!(rings.len(), 1);
    assert!(
        page.items
            .iter()
            .all(|i| i.bounds().min.is_finite() && i.bounds().max.is_finite())
    );
}

#[test]
fn numbers_too_big_for_a_page_draw_nothing() {
    let style = Style::office();
    let far = DVec2::new(1e308, 1e308);
    let d = Drawing {
        shapes: vec![area(
            vec![DVec2::ZERO, far, -far],
            Fill::Paper,
            Some(Pen::Cut),
        )],
        notes: vec![
            noted(
                "a",
                Note::Tag {
                    at: far,
                    to: None,
                    text: "T-1".into(),
                },
            ),
            noted(
                "b",
                Note::Dim {
                    a: DVec2::ZERO,
                    b: DVec2::X,
                    offset: 1e308,
                    text: "1\"".into(),
                    note: String::new(),
                    drives: None,
                },
            ),
            noted(
                "c",
                Note::Title {
                    at: far,
                    number: "1".into(),
                    title: "T".into(),
                    scale: String::new(),
                    width: 1.0,
                },
            ),
        ],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, 1e-3, AT, &style, &mut page);
    assert!(page.items.is_empty(), "{:?}", page.items);
    // A scale so small an inch has no size on the page.
    to_page(&room_elevation(), 1e-320, AT, &style, &mut page);
    to_page(&room_elevation(), 1e300, AT, &style, &mut page);
    assert!(
        page.items
            .iter()
            .all(|i| i.bounds().min.is_finite() && i.bounds().max.is_finite())
    );
}

#[test]
fn a_second_drawing_on_the_page_goes_over_the_first_in_both_outputs() {
    // A grey wall, then (a second view, placed over it) a paper box with a line round it.
    let style = Style::office();
    let first = Drawing {
        shapes: vec![area(
            rect(0.0, 0.0, 40.0, 40.0),
            Fill::Tone("#808080".into()),
            Some(Pen::Cut),
        )],
        notes: vec![noted(
            "t",
            Note::Tag {
                at: DVec2::new(5.0, 5.0),
                to: None,
                text: "A".into(),
            },
        )],
        ..Drawing::default()
    };
    let second = Drawing {
        shapes: vec![area(
            rect(0.0, 0.0, 20.0, 20.0),
            Fill::Paper,
            Some(Pen::Cut),
        )],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&first, SCALE, AT, &style, &mut page);
    let before = page.items.len();
    to_page(&second, SCALE, AT, &style, &mut page);
    assert!(matches!(
        &page.items[before].prim,
        Prim::Fill { mask: true, .. }
    ));
    // In the SVG the second view's paper comes after the first view's tag text.
    let out = svg(&page);
    let tag = out.find(">A<").expect("the tag's text");
    let paper = svg_white_box(
        &out,
        page.size.y,
        AT,
        AT + DVec2::splat(20.0 * MM_PER_IN / SCALE),
    )
    .expect("the second view's paper");
    assert!(paper > tag);
}

#[test]
fn an_open_shape_is_never_filled_and_a_fill_needs_no_pen() {
    let open = Shape {
        rings: vec![rect(0.0, 0.0, 10.0, 10.0)],
        closed: false,
        fill: Fill::Paper,
        pen: Some(Pen::Fine),
        of: None,
    };
    let d = Drawing {
        shapes: vec![open, area(rect(0.0, 0.0, 10.0, 10.0), Fill::Paper, None)],
        ..Drawing::default()
    };
    let mut page = blank(36.0, 24.0);
    to_page(&d, SCALE, AT, &Style::office(), &mut page);
    assert_eq!(page.items.len(), 2);
    assert!(
        matches!(&page.items[0].prim, Prim::Polyline { closed: false, points } if points.len() == 4)
    );
    assert_eq!(page.items[0].layer, "Fine");
    assert!(matches!(&page.items[1].prim, Prim::Fill { mask: true, .. }));
    assert_eq!(page.items[1].layer, FILLS_LAYER);
}
