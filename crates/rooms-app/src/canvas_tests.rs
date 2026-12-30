//! Tests of the canvas: the transforms, how notes are laid out, what a pick finds and in what
//! order, and a rendered elevation saved as a PNG under `target/tmp/rooms/`.

use super::*;
use egui_kittest::Harness;
use rooms_draw::ir::{Anchor, Drawing, Fill, Frame, Note, Noted, Pen, Shape, TextLook};
use rooms_model::{FaceId, ItemId, OpeningId, Side, WallId};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn canvas() -> Rect {
    Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0))
}

fn rect_ring(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<DVec2> {
    vec![v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)]
}

fn area(ring: Vec<DVec2>, fill: Fill, pen: Option<Pen>, of: Option<Ref>) -> Shape {
    Shape {
        rings: vec![ring],
        closed: true,
        fill,
        pen,
        of,
    }
}

fn face() -> FaceId {
    FaceId {
        wall: WallId(1),
        side: Side::Left,
    }
}

fn band(name: &'static str) -> Ref {
    Ref::Band(face(), name)
}

fn noted(key: &str, note: Note, of: Option<Ref>) -> Noted {
    Noted {
        key: key.to_owned(),
        note,
        of,
    }
}

/// One paper point is one pixel: sizes on screen read straight off the style.
fn one_to_one() -> (View2d, f64) {
    (
        View2d {
            center: v(0.0, 0.0),
            px_per_inch: 3.0,
        },
        24.0,
    )
}

// ---- transforms ----------------------------------------------------------------------------

#[test]
fn model_y_is_up_and_screen_y_is_down() {
    let view = View2d {
        center: v(10.0, 20.0),
        px_per_inch: 4.0,
    };
    let r = canvas();
    assert_eq!(view.to_screen(r, v(10.0, 20.0)), r.center());
    let p = view.to_screen(r, v(11.0, 22.0));
    assert_eq!(p, r.center() + Vec2::new(4.0, -8.0));
}

#[test]
fn to_model_undoes_to_screen() {
    let view = View2d {
        center: v(-31.5, 77.25),
        px_per_inch: 5.3,
    };
    let r = canvas();
    for p in [v(0.0, 0.0), v(45.0, 107.0), v(-300.5, 12.125)] {
        let back = view.to_model(r, view.to_screen(r, p));
        assert!((back - p).length() < 1e-3, "{p} came back as {back}");
    }
}

#[test]
fn zoom_keeps_the_point_under_the_pointer() {
    let mut view = View2d {
        center: v(20.0, 50.0),
        px_per_inch: 4.0,
    };
    let r = canvas();
    let pointer = Pos2::new(310.0, 420.0);
    let held = view.to_model(r, pointer);
    view.zoom_about(r, pointer, 1.7);
    assert!((view.px_per_inch - 6.8).abs() < 1e-9);
    assert!((view.to_model(r, pointer) - held).length() < 1e-9);
    assert!(
        view.center != v(20.0, 50.0),
        "zooming off-centre moves the centre"
    );
}

#[test]
fn zoom_is_bounded_and_ignores_nonsense() {
    let mut view = View2d::default();
    let before = view;
    for f in [0.0, -2.0, f64::NAN, f64::INFINITY] {
        view.zoom_about(canvas(), Pos2::new(200.0, 200.0), f);
        assert_eq!(view, before);
    }
    for _ in 0..200 {
        view.zoom_about(canvas(), Pos2::new(200.0, 200.0), 10.0);
    }
    assert_eq!(view.px_per_inch, View2d::MAX_ZOOM);
    assert!(view.center.is_finite());
    // A view with a zoom of nothing still maps points to somewhere finite.
    let broken = View2d {
        center: v(0.0, 0.0),
        px_per_inch: 0.0,
    };
    assert!(broken.to_model(canvas(), Pos2::new(1.0, 1.0)).is_finite());
    let nan = View2d {
        center: v(0.0, 0.0),
        px_per_inch: f64::NAN,
    };
    assert!(nan.to_screen(canvas(), v(3.0, 4.0)).x.is_finite());
}

#[test]
fn pan_follows_the_pointer() {
    let mut view = View2d {
        center: v(0.0, 0.0),
        px_per_inch: 2.0,
    };
    let r = canvas();
    let before = view.to_screen(r, v(5.0, 5.0));
    view.pan(Vec2::new(30.0, -12.0));
    assert_eq!(
        view.to_screen(r, v(5.0, 5.0)),
        before + Vec2::new(30.0, -12.0)
    );
}

#[test]
fn fit_shows_the_bounds_whole_and_centred() {
    let r = canvas();
    // Taller than wide for this canvas: the height limits it.
    let view = View2d::fit(r, v(0.0, 0.0), v(45.0, 107.0), 40.0);
    assert!((view.px_per_inch - 520.0 / 107.0).abs() < 1e-9);
    let (lo, hi) = (
        view.to_screen(r, v(0.0, 0.0)),
        view.to_screen(r, v(45.0, 107.0)),
    );
    assert!((lo.y - (r.bottom() - 40.0)).abs() < 1e-3 && (hi.y - (r.top() + 40.0)).abs() < 1e-3);
    assert!(((lo.x + hi.x) * 0.5 - r.center().x).abs() < 1e-3);
    // Wider than tall: the width does.
    let wide = View2d::fit(r, v(0.0, 0.0), v(720.0, 10.0), 40.0);
    assert!((wide.px_per_inch - 1.0).abs() < 1e-9);
    // Nothing to fit is not a division by zero.
    let none = View2d::fit(r, v(3.0, 3.0), v(3.0, 3.0), 40.0);
    assert!(none.px_per_inch.is_finite() && none.px_per_inch > 0.0);
    assert_eq!(none.center, v(3.0, 3.0));
    let nan = View2d::fit(r, v(f64::NAN, 0.0), v(1.0, 1.0), 40.0);
    assert!(nan.center.is_finite());
}

#[test]
fn the_screen_is_the_sheet_zoomed() {
    // At 1/2" = 1'-0" an inch of the room is 3 points of paper.
    let view = View2d {
        center: v(0.0, 0.0),
        px_per_inch: 3.0,
    };
    assert!((view.px_per_pt(24.0) - 1.0).abs() < 1e-6);
    assert!(
        (View2d {
            px_per_inch: 6.0,
            ..view
        }
        .px_per_pt(24.0)
            - 2.0)
            .abs()
            < 1e-6
    );
    assert!(view.px_per_pt(0.0).is_finite() && view.px_per_pt(f64::NAN) > 0.0);
}

// ---- text runs -----------------------------------------------------------------------------

#[test]
fn a_length_is_split_at_its_fraction() {
    assert_eq!(
        pieces("34 1/2\""),
        vec![
            ("34 ", false),
            ("1", true),
            ("/", false),
            ("2", true),
            ("\"", false)
        ]
    );
    assert_eq!(
        pieces("3/8\""),
        vec![("3", true), ("/", false), ("8", true), ("\"", false)]
    );
    assert_eq!(pieces("4'-6 1/2\"").iter().filter(|p| p.1).count(), 2);
    for plain in [
        "90\"", "EQ", "T-11", "N/A", "12/", "/2", "A1/2", "1/2B", "", "é 5",
    ] {
        assert!(
            pieces(plain).iter().all(|p| !p.1),
            "{plain:?} has no fraction"
        );
        let joined: String = pieces(plain).iter().map(|p| p.0).collect();
        assert_eq!(joined, plain);
    }
}

// ---- notes laid out ------------------------------------------------------------------------

/// A measure that makes every character 5 px at size 8.
fn fixed(text: &str, size: f32, _stacked: bool) -> f32 {
    text.chars().count() as f32 * size * 0.625
}

fn zone_of(laid: &Laid) -> Rect {
    laid.zones.last().expect("a zone").rect
}

#[test]
fn a_tag_box_is_its_text_and_the_measured_padding() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let s = Style::office();
    let tag = Note::Tag {
        at: v(10.0, 10.0),
        to: None,
        text: "T-11".into(),
    };
    let laid = layout_note(&tag, &map, &s, &fixed);
    let r = zone_of(&laid);
    // 4 characters of 5 px, 3.25 each side; 8 pt text and 5.6: the sheet's 13.6.
    assert!((r.width() - 26.5).abs() < 1e-3, "{r:?}");
    assert!((r.height() - 13.6).abs() < 1e-3, "{r:?}");
    assert_eq!(r.center(), view.to_screen(canvas(), v(10.0, 10.0)));
    assert!(laid.lines.is_empty(), "no leader without a `to`");
    // Zoomed in twice, it is twice the size: sized on paper.
    let closer = View2d {
        px_per_inch: 6.0,
        ..view
    };
    let big = zone_of(&layout_note(
        &tag,
        &Map::new(canvas(), &closer, scale),
        &s,
        &fixed,
    ));
    assert!((big.height() - 27.2).abs() < 1e-3);
}

#[test]
fn a_leader_runs_from_the_box_edge_to_the_thing() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let tag = Note::Tag {
        at: v(0.0, 0.0),
        to: Some(v(20.0, 0.0)),
        text: "HW-4".into(),
    };
    let laid = layout_note(&tag, &map, &Style::office(), &fixed);
    let ([from, to], part) = laid.lines[0].clone();
    assert_eq!(part, Part::Leader);
    let r = zone_of(&laid);
    assert!((from.x - r.right()).abs() < 1e-3 && (from.y - r.center().y).abs() < 1e-3);
    assert_eq!(to, view.to_screen(canvas(), v(20.0, 0.0)));
    // An arrowhead: a triangle with its tip on the thing.
    let heads: Vec<_> = laid
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Poly { pts, .. } if pts.len() == 3 => Some(pts.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0][0], to);
    assert!((heads[0][1].x - (to.x - 4.43)).abs() < 1e-3, "4.43 pt long");
    assert!(
        (heads[0][1].y - heads[0][2].y).abs() - 1.56 < 1e-3,
        "1.56 pt wide"
    );
    // Pointing into its own box: no leader.
    let inside = Note::Tag {
        at: v(0.0, 0.0),
        to: Some(v(0.5, 0.0)),
        text: "HW-4".into(),
    };
    assert!(
        layout_note(&inside, &map, &Style::office(), &fixed)
            .lines
            .is_empty()
    );
}

fn dim(a: DVec2, b: DVec2, offset: f64, text: &str, note: &str) -> Note {
    Note::Dim {
        a,
        b,
        offset,
        text: text.into(),
        note: note.into(),
        drives: None,
    }
}

#[test]
fn a_dimension_box_sits_on_its_line() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let s = Style::office();
    // Up the wall from the floor to 34", its line 6" to the left of a → b: to the west.
    let laid = layout_note(
        &dim(v(10.0, 0.0), v(10.0, 34.0), 6.0, "34\"", ""),
        &map,
        &s,
        &fixed,
    );
    let r = zone_of(&laid);
    assert_eq!(r.center(), view.to_screen(canvas(), v(4.0, 17.0)));
    assert!((r.height() - 12.9).abs() < 1e-3, "the sheet's 12.9: {r:?}");
    assert!(
        (r.width() - 22.0).abs() < 1e-3,
        "3 characters and 3.5 each side: {r:?}"
    );
    assert_eq!(
        laid.zones.last().map(|z| z.part.clone()),
        Some(Part::DimText("34\"".into()))
    );
    // Two witness lines, running 3 pt past the dimension line, and the line itself.
    assert_eq!(laid.lines.len(), 3);
    let ([from, to], _) = laid.lines[0];
    assert_eq!(from, view.to_screen(canvas(), v(10.0, 0.0)));
    assert!((to.x - (view.to_screen(canvas(), v(4.0, 0.0)).x - 3.0)).abs() < 1e-3);
    // With a second line the box is the sheet's 22.5 high.
    let two = layout_note(
        &dim(v(0.0, 0.0), v(30.0, 0.0), 6.0, "15\"", "(VIF)"),
        &map,
        &s,
        &fixed,
    );
    assert!((zone_of(&two).height() - 22.5).abs() < 1e-3);
    assert_eq!(
        zone_of(&two).center(),
        view.to_screen(canvas(), v(15.0, 6.0))
    );
}

#[test]
fn a_dimension_too_short_for_its_box_has_it_beside_the_line() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let s = Style::office();
    // 2" is 6 px on screen: no room for a 22 px box.
    let laid = layout_note(
        &dim(v(0.0, 0.0), v(2.0, 0.0), 4.0, "2\"", ""),
        &map,
        &s,
        &fixed,
    );
    let r = zone_of(&laid);
    let line_y = view.to_screen(canvas(), v(0.0, 4.0)).y;
    assert!(
        r.bottom() < line_y - 2.9,
        "above the line, clear of it: {r:?} / {line_y}"
    );
    assert!((r.center().x - view.to_screen(canvas(), v(1.0, 0.0)).x).abs() < 1e-3);
    // Offset the other way, it goes to the other side.
    let below = layout_note(
        &dim(v(0.0, 0.0), v(2.0, 0.0), -4.0, "2\"", ""),
        &map,
        &s,
        &fixed,
    );
    assert!(zone_of(&below).top() > view.to_screen(canvas(), v(0.0, -4.0)).y + 2.9);
}

#[test]
fn bad_notes_lay_out_as_nothing() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let s = Style::office();
    let nan = f64::NAN;
    for note in [
        dim(v(1.0, 1.0), v(1.0, 1.0), 5.0, "0\"", ""),
        dim(v(nan, 1.0), v(1.0, 9.0), 5.0, "x", ""),
        dim(v(0.0, 1.0), v(1.0, 9.0), nan, "x", ""),
        Note::Tag {
            at: v(nan, 0.0),
            to: None,
            text: "T-1".into(),
        },
        Note::Title {
            at: v(0.0, nan),
            number: "1".into(),
            title: "x".into(),
            scale: String::new(),
            width: 4.0,
        },
        Note::Key {
            at: v(nan, nan),
            looks: vec![(0, "1".into())],
            sheet: "2".into(),
        },
        Note::Text {
            at: v(0.0, 0.0),
            text: "  ".into(),
            look: TextLook::Note,
            anchor: Anchor::Start,
            frame: Frame::None,
            upright: false,
        },
    ] {
        let laid = layout_note(&note, &map, &s, &fixed);
        assert!(laid.prims.is_empty() && laid.zones.is_empty(), "{note:?}");
    }
}

#[test]
fn a_title_hangs_below_the_floor_line() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let title = Note::Title {
        at: v(0.0, 0.0),
        number: "3".into(),
        title: "Room - View 3".into(),
        scale: String::new(),
        width: 45.0,
    };
    let laid = layout_note(&title, &map, &Style::office(), &fixed);
    let at = view.to_screen(canvas(), v(0.0, 0.0));
    let bubble = laid.prims.iter().find_map(|p| match p {
        Prim::Circle { c, r, .. } => Some((*c, *r)),
        _ => None,
    });
    let (c, r) = bubble.expect("a bubble");
    assert!((r - 13.5).abs() < 1e-3, "27 pt across");
    assert!((c.x - (at.x + 13.5)).abs() < 1e-3 && (c.y - (at.y + 24.0)).abs() < 1e-3);
    let rule = laid.prims.iter().find_map(|p| match p {
        Prim::Line { pts, .. } => Some((pts[0], pts[1])),
        _ => None,
    });
    let (from, to) = rule.expect("a rule");
    assert!((from.x - (at.x + 27.0)).abs() < 1e-3 && (from.y - (at.y + 24.0)).abs() < 1e-3);
    // The view is 45" = 135 px wide, but the title's text runs further: the rule goes under it.
    let text_end = at.x + 27.0 + 13.0 + fixed("Room - View 3", 13.5, false);
    assert!(to.x >= text_end && to.x > at.x + 135.0, "{to:?}");
    assert_eq!(laid.zones[0].part, Part::Title);
}

#[test]
fn upright_text_runs_up_the_page() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let text = |upright| Note::Text {
        at: v(0.0, 0.0),
        text: "CORRIDOR".into(),
        look: TextLook::Note,
        anchor: Anchor::Start,
        frame: Frame::None,
        upright,
    };
    let s = Style::office();
    let flat = zone_of(&layout_note(&text(false), &map, &s, &fixed));
    let up = zone_of(&layout_note(&text(true), &map, &s, &fixed));
    let at = view.to_screen(canvas(), v(0.0, 0.0));
    assert!((flat.left() - at.x).abs() < 1e-3 && (flat.center().y - at.y).abs() < 1e-3);
    assert!((flat.width() - 40.0).abs() < 1e-3 && (flat.height() - 8.0).abs() < 1e-3);
    assert!((up.bottom() - at.y).abs() < 1e-3 && (up.center().x - at.x).abs() < 1e-3);
    assert!((up.height() - 40.0).abs() < 1e-3 && (up.width() - 8.0).abs() < 1e-3);
}

#[test]
fn a_key_has_a_number_beside_each_point_that_looks() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let key = Note::Key {
        at: v(0.0, 0.0),
        looks: vec![(90, "1".into()), (0, "2".into())],
        sheet: "204".into(),
    };
    let laid = layout_note(&key, &map, &Style::office(), &fixed);
    let c = view.to_screen(canvas(), v(0.0, 0.0));
    // Looking north (90°) is up the screen.
    assert_eq!(laid.zones[0].part, Part::Key(Some(90)));
    assert!((laid.zones[0].rect.center() - (c + Vec2::new(0.0, -23.0))).length() < 1e-3);
    assert!((laid.zones[1].rect.center() - (c + Vec2::new(23.0, 0.0))).length() < 1e-3);
    assert_eq!(laid.zones[2].part, Part::Key(None));
    assert!((laid.zones[2].rect.width() - 35.23).abs() < 1e-3);
}

// ---- picking -------------------------------------------------------------------------------

/// A wall 60" wide: a tiled band to 45" with joints, a lavatory in front of it, an unfilled
/// frame, a dimension to the lavatory's rim and a tag on the tile.
fn pick_drawing() -> Drawing {
    let joints = Shape {
        rings: (1..15)
            .map(|i| vec![v(0.0, f64::from(i) * 3.0), v(60.0, f64::from(i) * 3.0)])
            .collect(),
        closed: false,
        fill: Fill::None,
        pen: Some(Pen::Joint),
        of: Some(band("wainscot")),
    };
    Drawing {
        shapes: vec![
            area(
                rect_ring(0.0, 45.0, 60.0, 100.0),
                Fill::Paper,
                Some(Pen::Fine),
                Some(band("field")),
            ),
            area(
                rect_ring(0.0, 0.0, 60.0, 45.0),
                Fill::Paper,
                Some(Pen::Fine),
                Some(band("wainscot")),
            ),
            joints,
            area(
                rect_ring(20.0, 29.0, 40.0, 50.0),
                Fill::Paper,
                Some(Pen::Object),
                Some(Ref::Item(ItemId(7))),
            ),
            area(
                rect_ring(0.0, 0.0, 60.0, 100.0),
                Fill::None,
                Some(Pen::Cut),
                None,
            ),
        ],
        notes: vec![
            noted(
                "dim:i7:z",
                dim(v(46.0, 0.0), v(46.0, 34.0), -4.0, "34\"", ""),
                Some(Ref::Item(ItemId(7))),
            ),
            noted(
                "tag:wainscot",
                Note::Tag {
                    at: v(10.0, 20.0),
                    to: None,
                    text: "T-11".into(),
                },
                Some(band("wainscot")),
            ),
        ],
        min: v(0.0, 0.0),
        max: v(60.0, 100.0),
    }
}

fn pick(drawing: &Drawing, view: &View2d, at: DVec2, nudge: Vec2) -> Vec<Hit> {
    let pos = view.to_screen(canvas(), at) + nudge;
    hit(canvas(), view, drawing, &Style::office(), 24.0, pos)
}

fn kinds(hits: &[Hit]) -> Vec<(Option<Ref>, Part)> {
    hits.iter()
        .map(|h| (h.of.clone(), h.part.clone()))
        .collect()
}

fn pick_view() -> View2d {
    View2d {
        center: v(30.0, 50.0),
        px_per_inch: 5.0,
    }
}

#[test]
fn areas_are_found_front_to_back() {
    let d = pick_drawing();
    let hits = pick(&d, &pick_view(), v(30.0, 40.0), Vec2::ZERO);
    assert_eq!(
        kinds(&hits),
        vec![
            (Some(Ref::Item(ItemId(7))), Part::Area),
            (Some(band("wainscot")), Part::Area)
        ]
    );
    // Off the lavatory, the tile alone; a joint 2 px away is not a line to pick.
    let hits = pick(&d, &pick_view(), v(52.0, 15.0), Vec2::new(0.0, 2.0));
    assert_eq!(kinds(&hits), vec![(Some(band("wainscot")), Part::Area)]);
    // Off the drawing, nothing.
    assert!(pick(&d, &pick_view(), v(-20.0, 50.0), Vec2::ZERO).is_empty());
}

#[test]
fn a_line_within_reach_comes_before_the_area_under_it() {
    let d = pick_drawing();
    let view = pick_view();
    // 3 px left of the lavatory's left edge, over tile.
    let hits = pick(&d, &view, v(20.0, 35.0), Vec2::new(-3.0, 0.0));
    assert_eq!(hits[0].of, Some(Ref::Item(ItemId(7))));
    assert_eq!(hits[0].part, Part::Line);
    assert!((hits[0].distance - 3.0).abs() < 1e-3);
    assert_eq!(kinds(&hits)[1], (Some(band("wainscot")), Part::Area));
    // 3 px inside it: the edge, then its own area, then what is behind.
    let hits = pick(&d, &view, v(20.0, 35.0), Vec2::new(3.0, 0.0));
    assert_eq!(
        kinds(&hits),
        vec![
            (Some(Ref::Item(ItemId(7))), Part::Line),
            (Some(Ref::Item(ItemId(7))), Part::Area),
            (Some(band("wainscot")), Part::Area),
        ]
    );
    // 5 px away is out of reach.
    let hits = pick(&d, &view, v(20.0, 35.0), Vec2::new(-5.0, 0.0));
    assert_eq!(kinds(&hits), vec![(Some(band("wainscot")), Part::Area)]);
}

#[test]
fn the_nearer_of_two_lines_comes_first() {
    let d = pick_drawing();
    let view = pick_view();
    // Between the lavatory's top (50") and... the band edge at 45" is behind it; put the
    // pointer left of the lavatory, 1 px above the 45" line: the band edges (both bands share
    // it) at 1 px, the lavatory's corner further.
    let hits = pick(&d, &view, v(19.5, 45.0), Vec2::new(0.0, -1.0));
    assert_eq!(hits[0].part, Part::Line);
    assert!(matches!(hits[0].of, Some(Ref::Band(..))));
    assert!((hits[0].distance - 1.0).abs() < 1e-3);
    let item = hits
        .iter()
        .position(|h| h.of == Some(Ref::Item(ItemId(7))))
        .expect("the item");
    assert_eq!(hits[item].part, Part::Line);
    assert!(hits[item].distance > hits[0].distance);
    // As close, the one drawn later (the wainscot, in front of the field) is first.
    assert_eq!(hits[0].of, Some(band("wainscot")));
    assert_eq!(hits[1].of, Some(band("field")));
    let d: Vec<f32> = hits
        .iter()
        .filter(|h| h.part == Part::Line)
        .map(|h| h.distance)
        .collect();
    assert!(
        d.windows(2).all(|w| w[0] <= w[1]),
        "lines nearest first: {d:?}"
    );
}

#[test]
fn a_line_hidden_behind_a_filled_area_is_not_found() {
    let d = pick_drawing();
    // The bands meet at 45", which runs behind the lavatory (29" to 50").
    let hits = pick(&d, &pick_view(), v(30.0, 45.0), Vec2::new(0.0, 1.0));
    assert_eq!(kinds(&hits)[0], (Some(Ref::Item(ItemId(7))), Part::Area));
    assert!(hits.iter().all(|h| h.part != Part::Line), "{hits:?}");
}

#[test]
fn a_note_box_comes_before_everything_under_it() {
    let d = pick_drawing();
    let view = pick_view();
    // The dimension's line is 4" right of x = 46 (offset to the right of a → b going up).
    let hits = pick(&d, &view, v(50.0, 17.0), Vec2::ZERO);
    assert_eq!(hits[0].note.as_deref(), Some("dim:i7:z"));
    assert_eq!(hits[0].part, Part::DimText("34\"".into()));
    assert_eq!(hits[0].of, Some(Ref::Item(ItemId(7))));
    let r = hits[0].rect.expect("its box");
    assert!(r.contains(view.to_screen(canvas(), v(50.0, 17.0))));
    assert_eq!(hits.last().map(|h| h.part.clone()), Some(Part::Area));
    // On its line away from the box: the line, as a line.
    let hits = pick(&d, &view, v(50.0, 6.0), Vec2::new(2.0, 0.0));
    assert_eq!(hits[0].part, Part::DimLine);
    assert_eq!(hits[0].note.as_deref(), Some("dim:i7:z"));
    assert!((hits[0].distance - 2.0).abs() < 1e-3);
    // The tag.
    let hits = pick(&d, &view, v(10.0, 20.0), Vec2::new(3.0, 2.0));
    assert_eq!(hits[0].part, Part::Tag);
    assert_eq!(hits[0].note.as_deref(), Some("tag:wainscot"));
    assert_eq!(kinds(&hits)[1], (Some(band("wainscot")), Part::Area));
}

#[test]
fn a_hole_is_not_part_of_its_area_and_unfilled_areas_are_picked_too() {
    let casing = Shape {
        rings: vec![
            rect_ring(10.0, 0.0, 50.0, 90.0),
            rect_ring(12.0, 0.0, 48.0, 88.0),
        ],
        closed: true,
        fill: Fill::Paper,
        pen: Some(Pen::Object),
        of: Some(Ref::Opening(OpeningId(2))),
    };
    let room = area(
        rect_ring(-20.0, -20.0, 80.0, 120.0),
        Fill::None,
        None,
        Some(band("field")),
    );
    let d = Drawing {
        shapes: vec![room, casing],
        notes: vec![],
        min: v(0.0, 0.0),
        max: v(60.0, 100.0),
    };
    let view = pick_view();
    // In the casing's 2" width.
    let hits = pick(&d, &view, v(11.0, 40.0), Vec2::ZERO);
    assert_eq!(
        kinds(&hits)[0],
        (Some(Ref::Opening(OpeningId(2))), Part::Area)
    );
    // Through the opening: only what is behind, though it has no fill.
    let hits = pick(&d, &view, v(30.0, 40.0), Vec2::ZERO);
    assert_eq!(kinds(&hits), vec![(Some(band("field")), Part::Area)]);
    // The hole's own edge is a line of the casing.
    let hits = pick(&d, &view, v(48.0, 40.0), Vec2::new(-2.0, 0.0));
    assert_eq!(
        kinds(&hits)[0],
        (Some(Ref::Opening(OpeningId(2))), Part::Line)
    );
}

#[test]
fn picking_survives_bad_geometry() {
    let nan = f64::NAN;
    let d = Drawing {
        shapes: vec![
            area(
                vec![v(nan, 0.0), v(1.0, nan)],
                Fill::Paper,
                Some(Pen::Cut),
                Some(band("field")),
            ),
            area(vec![], Fill::Paper, Some(Pen::Cut), Some(band("field"))),
            Shape {
                rings: vec![],
                closed: false,
                fill: Fill::None,
                pen: Some(Pen::Fine),
                of: Some(band("base")),
            },
            area(
                vec![v(5.0, 5.0)],
                Fill::Tone("nonsense".into()),
                Some(Pen::Hidden),
                Some(band("base")),
            ),
        ],
        notes: vec![noted("d", dim(v(nan, nan), v(0.0, 0.0), nan, "", ""), None)],
        min: v(nan, nan),
        max: v(nan, nan),
    };
    assert!(
        hit(
            canvas(),
            &View2d::default(),
            &d,
            &Style::office(),
            0.0,
            Pos2::new(1.0, 1.0)
        )
        .len()
            <= 1
    );
    assert!(
        hit(
            canvas(),
            &View2d::default(),
            &d,
            &Style::office(),
            f64::NAN,
            Pos2::new(f32::NAN, 1.0)
        )
        .is_empty()
    );
}

// ---- fills ---------------------------------------------------------------------------------

fn mesh_area(mesh: &egui::Mesh) -> f32 {
    mesh.indices
        .chunks(3)
        .map(|t| {
            let (a, b, c) = (
                mesh.vertices[t[0] as usize].pos,
                mesh.vertices[t[1] as usize].pos,
                mesh.vertices[t[2] as usize].pos,
            );
            ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() * 0.5
        })
        .sum()
}

#[test]
fn a_concave_area_with_a_hole_is_filled_as_itself() {
    let p = |x: f32, y: f32| Pos2::new(x, y);
    // An L: a 100 square less its 60 x 60 top right corner.
    let l = vec![
        p(0.0, 0.0),
        p(40.0, 0.0),
        p(40.0, 60.0),
        p(100.0, 60.0),
        p(100.0, 100.0),
        p(0.0, 100.0),
    ];
    let mesh = fill_mesh(std::slice::from_ref(&l), Color32::RED).expect("a mesh");
    assert!(
        (mesh_area(&mesh) - 6400.0).abs() < 1.0,
        "{}",
        mesh_area(&mesh)
    );
    // With a 10 x 10 hole in its foot.
    let hole = vec![p(10.0, 70.0), p(20.0, 70.0), p(20.0, 80.0), p(10.0, 80.0)];
    let mesh = fill_mesh(&[l, hole], Color32::RED).expect("a mesh");
    assert!(
        (mesh_area(&mesh) - 6300.0).abs() < 1.0,
        "{}",
        mesh_area(&mesh)
    );
    // A square is two triangles, without the tessellator.
    let square = vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
    let mesh = fill_mesh(&[square], Color32::RED).expect("a mesh");
    assert_eq!(mesh.indices.len(), 6);
    assert!((mesh_area(&mesh) - 100.0).abs() < 1e-3);
    // Not an area at all.
    assert!(fill_mesh(&[vec![p(0.0, 0.0), p(1.0, 1.0)]], Color32::RED).is_none());
    assert!(fill_mesh(&[], Color32::RED).is_none());
}

#[test]
fn thin_pens_are_a_pixel_wide_and_lighter() {
    let black = Color32::BLACK;
    let heavy = screen_pen(2.2, black, 1.0);
    assert_eq!((heavy.width, heavy.color), (2.0, black));
    let thin = screen_pen(0.3, black, 1.0);
    assert_eq!(thin.width, 1.0, "never under a pixel");
    assert!(
        thin.color.r() > 80,
        "a pen under a pixel is lighter: {:?}",
        thin.color
    );
    let fine = screen_pen(0.7, black, 1.0);
    assert!(fine.color.r() < thin.color.r() && fine.color.r() > 0);
    // On a 2x screen a pixel is half a point.
    assert_eq!(screen_pen(0.3, black, 2.0).width, 0.5);
    // Whole pixels, placed on them.
    assert_eq!(snap(Pos2::new(10.3, 20.8), 1.0, 1.0), Pos2::new(10.5, 20.5));
    assert_eq!(snap(Pos2::new(10.3, 20.8), 2.0, 1.0), Pos2::new(10.0, 21.0));
}

#[test]
fn tones_are_read_or_grey() {
    assert_eq!(tone("#C0C0C0"), Color32::from_rgb(192, 192, 192));
    assert_eq!(tone("7f7F7f"), Color32::from_rgb(127, 127, 127));
    for bad in ["", "#12", "#GGGGGG", "#1234567", "#é0000"] {
        assert_eq!(tone(bad), Color32::from_gray(200), "{bad:?}");
    }
}

// ---- rendered ------------------------------------------------------------------------------

/// A half-round arch on a rectangle, counter-clockwise from the bottom left.
fn arched(x0: f64, x1: f64, y0: f64, spring: f64) -> Vec<DVec2> {
    let (c, r) = ((x0 + x1) * 0.5, (x1 - x0) * 0.5);
    let mut ring = vec![v(x0, y0), v(x1, y0)];
    for i in 0..=32 {
        let a = std::f64::consts::PI * f64::from(i) / 32.0;
        ring.push(v(c + r * a.cos(), spring + r * a.sin()));
    }
    ring
}

fn circle(c: DVec2, r: f64) -> Vec<DVec2> {
    (0..32)
        .map(|i| c + DVec2::from_angle(f64::from(i) * std::f64::consts::TAU / 32.0) * r)
        .collect()
}

const GRAB_BAR: Ref = Ref::Item(ItemId(3));
const LAVATORY: Ref = Ref::Item(ItemId(1));
const DOOR: Ref = Ref::Opening(OpeningId(1));

/// One wall of a small toilet room as the office draws it, made by hand: 96" wide, 107" high;
/// a 12" base course, 3 x 6 tile to 45" and a toned field above; an arched 36" door with a 2"
/// casing; a lavatory with a faucet, a mirror and a light over it; a grab bar; blocking shown
/// hidden; tags, dimensions, a title and an elevation key.
fn elevation() -> Drawing {
    let (w, h) = (96.0, 107.0);
    let mut shapes = vec![
        area(
            rect_ring(0.0, 45.0, w, h),
            Fill::Tone("#EFEBE1".into()),
            Some(Pen::Fine),
            Some(band("field")),
        ),
        area(
            rect_ring(0.0, 12.0, w, 45.0),
            Fill::Paper,
            Some(Pen::Fine),
            Some(band("wainscot")),
        ),
        area(
            rect_ring(0.0, 0.0, w, 12.0),
            Fill::Paper,
            Some(Pen::Fine),
            Some(band("base")),
        ),
    ];
    // Running bond: courses of 3", joints every 6", every other course half a tile along.
    let mut joints = Vec::new();
    for course in 0..11 {
        let y = 12.0 + f64::from(course) * 3.0;
        if course > 0 {
            joints.push(vec![v(0.0, y), v(w, y)]);
        }
        let mut x = if course % 2 == 0 { 6.0 } else { 3.0 };
        while x < w {
            joints.push(vec![v(x, y), v(x, y + 3.0)]);
            x += 6.0;
        }
    }
    shapes.push(Shape {
        rings: joints,
        closed: false,
        fill: Fill::None,
        pen: Some(Pen::Joint),
        of: Some(band("wainscot")),
    });
    // Blocking behind the tile, hidden.
    shapes.push(area(
        rect_ring(4.0, 30.0, 50.0, 38.0),
        Fill::None,
        Some(Pen::Hidden),
        None,
    ));
    // The door: its leaf, then the casing round it as an area with the opening as its hole.
    shapes.push(area(
        arched(56.0, 92.0, 0.0, 80.0),
        Fill::Paper,
        Some(Pen::Fine),
        Some(DOOR),
    ));
    shapes.push(Shape {
        rings: vec![
            vec![v(56.0, 80.0), v(92.0, 80.0)],
            circle(v(88.25, 39.0), 1.5),
            circle(v(88.25, 43.0), 1.5),
        ],
        closed: false,
        fill: Fill::None,
        pen: Some(Pen::Fine),
        of: Some(DOOR),
    });
    shapes.push(Shape {
        rings: vec![arched(54.0, 94.0, 0.0, 80.0), arched(56.0, 92.0, 0.0, 80.0)],
        closed: true,
        fill: Fill::Tone("#D9D4C7".into()),
        pen: Some(Pen::Object),
        of: Some(DOOR),
    });
    // Mirror and light.
    shapes.push(area(
        rect_ring(15.0, 48.0, 39.0, 84.0),
        Fill::Tone("#DCE6EA".into()),
        Some(Pen::Object),
        Some(Ref::Item(ItemId(2))),
    ));
    shapes.push(area(
        rect_ring(16.5, 49.5, 37.5, 82.5),
        Fill::None,
        Some(Pen::Fine),
        Some(Ref::Item(ItemId(2))),
    ));
    shapes.push(area(
        rect_ring(9.0, 87.875, 45.0, 92.125),
        Fill::Paper,
        Some(Pen::Object),
        Some(Ref::Item(ItemId(4))),
    ));
    for i in 0..6 {
        shapes.push(area(
            circle(v(12.25 + 5.9 * f64::from(i), 90.0), 1.625),
            Fill::Paper,
            Some(Pen::Fine),
            Some(Ref::Item(ItemId(4))),
        ));
    }
    // Lavatory and faucet.
    shapes.push(area(
        rect_ring(17.0, 29.0, 37.0, 34.0),
        Fill::Paper,
        Some(Pen::Fine),
        Some(LAVATORY),
    ));
    shapes.push(area(
        circle(v(27.0, 41.5), 1.2),
        Fill::Paper,
        Some(Pen::Fine),
        Some(LAVATORY),
    ));
    shapes.push(area(
        circle(v(27.0, 41.5), 0.95),
        Fill::None,
        Some(Pen::Fine),
        Some(LAVATORY),
    ));
    // Grab bar: flanges and bar.
    shapes.push(area(
        rect_ring(41.0, 34.0, 53.0, 35.0),
        Fill::Paper,
        Some(Pen::Object),
        Some(GRAB_BAR),
    ));
    shapes.push(area(
        circle(v(41.0, 34.5), 1.0),
        Fill::Paper,
        Some(Pen::Object),
        Some(GRAB_BAR),
    ));
    shapes.push(area(
        circle(v(53.0, 34.5), 1.0),
        Fill::Paper,
        Some(Pen::Object),
        Some(GRAB_BAR),
    ));
    // The frame.
    shapes.push(area(
        rect_ring(0.0, 0.0, w, h),
        Fill::None,
        Some(Pen::Cut),
        None,
    ));

    let tag = |key: &str, at: DVec2, to: Option<DVec2>, text: &str, of: Ref| {
        noted(
            key,
            Note::Tag {
                at,
                to,
                text: text.into(),
            },
            Some(of),
        )
    };
    let notes = vec![
        tag("tag:base", v(8.0, 6.0), None, "T-8", band("base")),
        tag("tag:wainscot", v(8.0, 22.5), None, "T-11", band("wainscot")),
        tag("tag:field", v(8.0, 70.0), None, "WC-4", band("field")),
        tag(
            "tag:bar",
            v(47.0, 52.0),
            Some(v(47.0, 35.0)),
            "HW-4",
            GRAB_BAR,
        ),
        tag("tag:door", v(74.0, 60.0), None, "PT-10", DOOR),
        tag(
            "tag:light",
            v(51.0, 99.0),
            Some(v(44.0, 92.2)),
            "D-15",
            Ref::Item(ItemId(4)),
        ),
        noted(
            "dim:lav:z",
            dim(v(17.0, 0.0), v(17.0, 34.0), 5.0, "34\"", ""),
            Some(LAVATORY),
        ),
        noted(
            "dim:faucet:z",
            dim(v(17.0, 34.0), v(17.0, 41.5), 5.0, "7 1/2\"", ""),
            Some(LAVATORY),
        ),
        noted(
            "dim:bar:z",
            dim(v(50.0, 0.0), v(50.0, 34.5), 0.0, "34 1/2\"", ""),
            Some(GRAB_BAR),
        ),
        noted(
            "dim:bar:len",
            dim(v(41.0, 34.5), v(53.0, 34.5), -8.0, "12\"", "(VIF)"),
            Some(GRAB_BAR),
        ),
        noted(
            "dim:eq:1",
            dim(v(0.0, 107.0), v(27.0, 107.0), 6.0, "EQ", ""),
            Some(Ref::Item(ItemId(4))),
        ),
        noted(
            "dim:eq:2",
            dim(v(27.0, 107.0), v(54.0, 107.0), 6.0, "EQ", ""),
            Some(Ref::Item(ItemId(4))),
        ),
        noted(
            "dim:jbox",
            dim(v(w, 0.0), v(w, 90.0), -7.0, "90\"", "J. BOX O.C."),
            Some(Ref::Item(ItemId(4))),
        ),
        noted(
            "title",
            Note::Title {
                at: v(0.0, 0.0),
                number: "3".into(),
                title: "Suite - Room 2 - View 3".into(),
                scale: "1/2\" = 1'-0\"".into(),
                width: w,
            },
            None,
        ),
        noted(
            "key",
            Note::Key {
                at: v(128.0, 60.0),
                looks: vec![
                    (90, "1".into()),
                    (0, "2".into()),
                    (270, "3".into()),
                    (180, "4".into()),
                ],
                sheet: "204".into(),
            },
            None,
        ),
        noted(
            "note:up",
            Note::Text {
                at: v(-4.0, 53.5),
                text: "ALIGN TILE WITH CASING".into(),
                look: TextLook::Small,
                anchor: Anchor::Middle,
                frame: Frame::None,
                upright: true,
            },
            None,
        ),
        noted(
            "note:box",
            Note::Text {
                at: v(128.0, 20.0),
                text: "BLOCKING\nBY OTHERS".into(),
                look: TextLook::Note,
                anchor: Anchor::Middle,
                frame: Frame::Box,
                upright: false,
            },
            None,
        ),
        noted(
            "note:circle",
            Note::Text {
                at: v(128.0, 95.0),
                text: "7".into(),
                look: TextLook::Title,
                anchor: Anchor::Middle,
                frame: Frame::Circle,
                upright: false,
            },
            None,
        ),
    ];
    Drawing {
        shapes,
        notes,
        min: v(0.0, 0.0),
        max: v(w, h),
    }
}

/// A rendered frame: its pixels, and how to find one.
struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    ppp: f32,
}

impl Picture {
    /// The colour at a position in points.
    fn at(&self, pos: Pos2) -> [u8; 3] {
        self.pixel((pos.x * self.ppp) as u32, (pos.y * self.ppp) as u32)
    }

    fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let (x, y) = (x.min(self.width - 1), y.min(self.height - 1));
        let i = ((y * self.width + x) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }

    /// How many pixels within `r` points of `pos` satisfy `is`.
    fn count_near(&self, pos: Pos2, r: f32, mut is: impl FnMut([u8; 3]) -> bool) -> usize {
        let (cx, cy) = ((pos.x * self.ppp) as i64, (pos.y * self.ppp) as i64);
        let r = (r * self.ppp) as i64;
        let mut n = 0;
        for y in (cy - r).max(0)..=(cy + r).min(i64::from(self.height) - 1) {
            for x in (cx - r).max(0)..=(cx + r).min(i64::from(self.width) - 1) {
                if is(self.pixel(x as u32, y as u32)) {
                    n += 1;
                }
            }
        }
        n
    }

    /// The darkest pixel within `r` points of `pos`, as its red.
    fn darkest_near(&self, pos: Pos2, r: f32) -> u8 {
        let mut darkest = 255;
        let _ = self.count_near(pos, r, |c| {
            darkest = darkest.min(c[0]);
            false
        });
        darkest
    }
}

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
}

fn accent(c: [u8; 3]) -> bool {
    c[2] > 200 && c[0] < 90 && c[1] > 90 && c[1] < 170
}

const SIZE: [f32; 2] = [1200.0, 900.0];

fn shown() -> (Rect, View2d) {
    let rect = Rect::from_min_size(Pos2::ZERO, SIZE.into());
    (
        rect,
        View2d::fit(rect, v(-14.0, -18.0), v(142.0, 120.0), 10.0),
    )
}

fn render(name: &str, ppp: f32, view: View2d, marks: Marks) -> Option<Picture> {
    if !crate::test_gpu::available() {
        return None;
    }
    let drawing = elevation();
    let style = Style::office();
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_pixels_per_point(ppp)
        .wgpu_setup(crate::test_gpu::setup())
        .build_ui(move |ui| {
            let rect = ui.ctx().content_rect();
            let painter = ui.painter_at(rect);
            paint_paper(&painter, rect);
            paint(&painter, rect, &view, &drawing, &style, 24.0, &marks);
        });
    harness.run();
    let image = harness.render().expect("render");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/rooms");
    std::fs::create_dir_all(&dir).expect("create target/tmp/rooms");
    let path = dir.join(name);
    image.save(&path).expect("save png");
    eprintln!("wrote {}", path.display());
    Some(Picture {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
        ppp,
    })
}

#[test]
fn an_elevation_is_drawn_as_the_office_draws_it() {
    let (rect, view) = shown();
    let Some(pic) = render("canvas_elevation.png", 1.0, view, Marks::default()) else {
        return;
    };
    let at = |x: f64, y: f64| view.to_screen(rect, v(x, y));
    let paper = rgb(PAPER);
    // Outside the wall: paper. The base course: paper. The field: its tone.
    assert!(close(pic.at(at(-8.0, 100.0)), paper));
    assert!(close(pic.at(at(30.0, 5.0)), paper));
    assert!(
        close(pic.at(at(48.0, 75.0)), [0xEF, 0xEB, 0xE1]),
        "{:?}",
        pic.at(at(48.0, 75.0))
    );
    // The casing is an arch with the opening as its hole: its 2" width is toned (at the jamb
    // and at the crown), and the leaf shows through the hole, to the top of the arch.
    let casing = [0xD9, 0xD4, 0xC7];
    assert!(
        close(pic.at(at(55.0, 40.0)), casing),
        "{:?}",
        pic.at(at(55.0, 40.0))
    );
    assert!(
        close(pic.at(at(74.0, 99.0)), casing),
        "{:?}",
        pic.at(at(74.0, 99.0))
    );
    assert!(
        close(pic.at(at(70.0, 30.0)), paper),
        "{:?}",
        pic.at(at(70.0, 30.0))
    );
    assert!(
        close(pic.at(at(74.0, 95.0)), paper),
        "{:?}",
        pic.at(at(74.0, 95.0))
    );
    // Beside the arch, outside its curve, the field again: the arch is not its bounding box.
    assert!(
        close(pic.at(at(55.5, 99.0)), [0xEF, 0xEB, 0xE1]),
        "{:?}",
        pic.at(at(55.5, 99.0))
    );
    // The door hides the tile joints; the lavatory hides them too.
    assert_eq!(pic.count_near(at(74.0, 28.5), 6.0, |c| !close(c, paper)), 0);
    assert!(
        pic.count_near(at(46.0, 20.0), 6.0, |c| !close(c, paper)) > 10,
        "joints in the tile"
    );
    // The frame is the heaviest line, a tile joint the lightest.
    let frame = pic.darkest_near(at(96.0, 103.0), 2.0);
    let joint = pic.darkest_near(at(30.0, 21.0), 1.5);
    assert!(frame < 40, "the frame is black: {frame}");
    assert!(
        joint > 110 && joint < 235,
        "a joint is thin and grey: {joint}"
    );
    let across = |x: f64, y: f64| pic.count_near(at(x, y), 0.0, |c| c[0] < 140);
    let frame_px = (-4..=4)
        .filter(|d| {
            across(0.0, 103.0) > 0 && pic.at(at(0.0, 103.0) + Vec2::new(*d as f32, 0.0))[0] < 140
        })
        .count();
    assert!(
        (2..=3).contains(&frame_px),
        "the frame is 2 px wide at this zoom: {frame_px}"
    );
    // The hidden blocking is dashed: along its top edge there is ink and there are gaps.
    let (mut ink, mut gaps) = (0, 0);
    for i in 0..120 {
        let p = at(6.0 + f64::from(i) * 0.1, 38.0);
        if pic.darkest_near(p, 1.0) < 170 {
            ink += 1
        } else {
            gaps += 1
        }
    }
    assert!(ink > 20 && gaps > 20, "dashes: {ink} on, {gaps} off");
    // A tag's box hides the joints behind it and holds dark text.
    let tag = at(8.0, 22.5);
    let pt = view.px_per_pt(24.0);
    assert!(
        close(pic.at(tag + Vec2::new(0.0, 3.0 - 6.8 * pt)), paper),
        "clear above the text"
    );
    assert!(
        pic.darkest_near(tag + Vec2::new(0.0, -6.8 * pt), 1.5) < 200,
        "the box's top edge"
    );
    assert!(
        pic.count_near(tag, 5.0, |c| c[0] < 110) > 8,
        "text in the tag"
    );
}

#[test]
fn what_is_hovered_and_selected_is_drawn_in_the_accent_colour() {
    let (rect, view) = shown();
    let marks = Marks {
        hovered: Some(Target::Of(DOOR)),
        selected: vec![Target::Of(band("base")), Target::Note("dim:lav:z".into())],
    };
    let Some(pic) = render("canvas_marked.png", 1.0, view, marks) else {
        return;
    };
    let Some(plain) = render("canvas_plain.png", 1.0, view, Marks::default()) else {
        return;
    };
    let at = |x: f64, y: f64| view.to_screen(rect, v(x, y));
    // The hovered door's casing is outlined; unmarked, nothing there is.
    assert!(pic.count_near(at(54.0, 50.0), 3.0, accent) >= 6);
    assert_eq!(plain.count_near(at(54.0, 50.0), 3.0, accent), 0);
    // The selected band is tinted and outlined; the one above it is as it was.
    assert_ne!(pic.at(at(30.0, 5.0)), plain.at(at(30.0, 5.0)));
    assert!(
        pic.at(at(30.0, 5.0))[2] > pic.at(at(30.0, 5.0))[0],
        "tinted toward the accent"
    );
    assert!(pic.count_near(at(30.0, 0.0), 3.0, accent) >= 6);
    assert_eq!(pic.at(at(48.0, 75.0)), plain.at(at(48.0, 75.0)));
    // The selected dimension: its line, by key. The other dimension of the same thing is not.
    assert!(pic.count_near(at(12.0, 8.0), 3.0, accent) >= 4);
    assert_eq!(pic.count_near(at(50.0, 8.0), 3.0, accent), 0);
}

#[test]
fn a_dense_screen_draws_the_same_picture_finer() {
    let (rect, view) = shown();
    let Some(pic) = render("canvas_elevation_2x.png", 2.0, view, Marks::default()) else {
        return;
    };
    assert_eq!((pic.width, pic.height), (2400, 1800));
    let at = |x: f64, y: f64| view.to_screen(rect, v(x, y));
    assert!(close(pic.at(at(48.0, 75.0)), [0xEF, 0xEB, 0xE1]));
    assert!(pic.darkest_near(at(96.0, 103.0), 2.0) < 40);
}

#[test]
fn the_width_guessed_for_picking_is_near_the_width_drawn() {
    if !crate::test_gpu::available() {
        return;
    }
    let mut worst: f32 = 0.0;
    let mut harness = Harness::builder()
        .with_size([200.0, 100.0])
        .wgpu_setup(crate::test_gpu::setup())
        .build_ui(|ui| {
            for text in [
                "T-11",
                "WC-4",
                "HW-13",
                "34 1/2\"",
                "90\"",
                "EQ",
                "(VIF)",
                "J. BOX O.C.",
                "Suite - Room 2 - View 3",
            ] {
                let stacked = text.contains('/');
                let real = text_galley(ui.painter(), text, 16.0, stacked, 0.7, Color32::BLACK)
                    .0
                    .size()
                    .x;
                let guess = estimate_width(text, 16.0, stacked, 0.7);
                worst = worst.max((guess / real - 1.0).abs());
                assert!(
                    (guess / real - 1.0).abs() < 0.25,
                    "{text}: guessed {guess}, drawn {real}"
                );
            }
        });
    harness.run();
    drop(harness);
    assert!(worst > 0.0, "the closure ran");
}

#[test]
fn a_pick_on_the_rendered_elevation_finds_what_is_drawn_there() {
    let (rect, view) = shown();
    let d = elevation();
    let s = Style::office();
    let pick = |x: f64, y: f64| hit(rect, &view, &d, &s, 24.0, view.to_screen(rect, v(x, y)));
    // On the grab bar, over the tile.
    let hits = pick(45.0, 34.5);
    assert_eq!(hits[0].of, Some(GRAB_BAR));
    assert_eq!(
        hits.last().and_then(|h| h.of.clone()),
        Some(band("wainscot"))
    );
    // In the door's opening: the leaf, with the field or tile behind it.
    let hits = pick(74.0, 70.0);
    assert_eq!(kinds(&hits)[0], (Some(DOOR), Part::Area));
    // The junction-box dimension's box, outside the frame to the right.
    let hits = pick(103.0, 45.0);
    assert_eq!(hits[0].part, Part::DimText("90\"".into()));
    assert_eq!(hits[0].note.as_deref(), Some("dim:jbox"));
    // The key's number looking east, and its diamond.
    assert_eq!(pick(128.0, 60.0)[0].part, Part::Key(None));
    let east = view.to_screen(rect, v(128.0, 60.0)) + Vec2::new(23.0 * view.px_per_pt(24.0), 0.0);
    assert_eq!(
        hit(rect, &view, &d, &s, 24.0, east)[0].part,
        Part::Key(Some(0))
    );
    // The title.
    let below = view.to_screen(rect, v(0.0, 0.0)) + Vec2::new(60.0, 20.0 * view.px_per_pt(24.0));
    assert_eq!(hit(rect, &view, &d, &s, 24.0, below)[0].part, Part::Title);
}

// ---- review: conventions, bounds, extremes ---------------------------------------------------

fn text_zone(laid: &Laid) -> Rect {
    laid.zones
        .iter()
        .find(|z| matches!(z.part, Part::DimText(_)))
        .map(|z| z.rect)
        .expect("a dimension's text box")
}

#[test]
fn a_dimension_line_is_to_the_left_of_a_to_b() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let s = Style::office();
    // Left to right along the floor: left of a -> b is up, above on screen.
    let laid = layout_note(
        &dim(v(0.0, 0.0), v(60.0, 0.0), 10.0, "60\"", ""),
        &map,
        &s,
        &fixed,
    );
    let floor = map.at(v(30.0, 0.0));
    let c = text_zone(&laid).center();
    assert!((c.x - floor.x).abs() < 0.01);
    assert!((c.y - (floor.y - 30.0)).abs() < 0.01, "{c:?} {floor:?}");
    // The same the other way round is below.
    let laid = layout_note(
        &dim(v(60.0, 0.0), v(0.0, 0.0), 10.0, "60\"", ""),
        &map,
        &s,
        &fixed,
    );
    assert!((text_zone(&laid).center().y - (floor.y + 30.0)).abs() < 0.01);
    // Up a wall: left of a -> b is to the left on screen. A negative offset is to the right.
    let laid = layout_note(
        &dim(v(0.0, 0.0), v(0.0, 60.0), 10.0, "60\"", ""),
        &map,
        &s,
        &fixed,
    );
    let mid = map.at(v(0.0, 30.0));
    let c = text_zone(&laid).center();
    assert!((c.x - (mid.x - 30.0)).abs() < 0.01 && (c.y - mid.y).abs() < 0.01);
    let laid = layout_note(
        &dim(v(0.0, 0.0), v(0.0, 60.0), -10.0, "60\"", ""),
        &map,
        &s,
        &fixed,
    );
    assert!((text_zone(&laid).center().x - (mid.x + 30.0)).abs() < 0.01);
    // Witness lines run from the thing to 3 pt past the line, away from the thing.
    let reach = laid
        .lines
        .iter()
        .map(|(l, _)| l[0].x.max(l[1].x))
        .fold(f32::MIN, f32::max);
    assert!((reach - (mid.x + 30.0 + 3.0)).abs() < 0.01, "{reach}");
}

#[test]
fn a_plan_dimension_ends_in_ticks() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let s = Style {
        dim_end: DimEnd::Tick,
        ..Style::office()
    };
    let laid = layout_note(
        &dim(v(0.0, 0.0), v(60.0, 0.0), 10.0, "5'-0\"", ""),
        &map,
        &s,
        &fixed,
    );
    // No arrowheads.
    let heads = laid
        .prims
        .iter()
        .filter(|p| matches!(p, Prim::Poly { pts, .. } if pts.len() == 3))
        .count();
    assert_eq!(heads, 0);
    // Two slashes, each the tick's length, rising to the right, centred on the line's ends.
    let (a, b) = (map.at(v(0.0, 10.0)), map.at(v(60.0, 10.0)));
    let slashes: Vec<[Pos2; 2]> = laid
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Line { pts, .. } if pts.len() == 2 => Some([pts[0], pts[1]]),
            _ => None,
        })
        .filter(|l| ((l[1] - l[0]).length() - s.tick as f32).abs() < 0.01)
        .collect();
    assert_eq!(slashes.len(), 2, "{slashes:?}");
    for (slash, end) in slashes.iter().zip([a, b]) {
        let mid = slash[0] + (slash[1] - slash[0]) * 0.5;
        assert!((mid - end).length() < 0.01);
        let d = slash[1] - slash[0];
        assert!(
            (d.x + d.y).abs() < 0.01 && d.x * d.y < 0.0,
            "45 degrees, up to the right: {d:?}"
        );
    }
    // The line runs past each tick.
    let longest = laid
        .lines
        .iter()
        .filter(|(_, part)| *part == Part::DimLine)
        .map(|(l, _)| (l[1] - l[0]).length())
        .fold(0.0, f32::max);
    assert!(
        (longest - (180.0 + 2.0 * s.witness_past as f32)).abs() < 0.01,
        "{longest}"
    );
}

#[test]
fn a_key_diamond_is_an_outline_and_its_circle_is_paper() {
    let (view, scale) = one_to_one();
    let map = Map::new(canvas(), &view, scale);
    let key = Note::Key {
        at: v(0.0, 0.0),
        looks: vec![(90, "1".into())],
        sheet: "204".into(),
    };
    let laid = layout_note(&key, &map, &Style::office(), &fixed);
    assert!(
        laid.prims
            .iter()
            .any(|p| matches!(p, Prim::Poly { pts, fill: None, .. } if pts.len() == 4))
    );
    assert!(
        laid.prims
            .iter()
            .any(|p| matches!(p, Prim::Circle { fill: Some(f), .. } if *f == PAPER))
    );
}

#[test]
fn nothing_is_found_outside_the_canvas() {
    let d = pick_drawing();
    let s = Style::office();
    let view = pick_view();
    let rect = canvas();
    let inside_pos = view.to_screen(rect, v(10.0, 10.0));
    assert!(!hit(rect, &view, &d, &s, 24.0, inside_pos).is_empty());
    // The same drawing in a canvas that ends before that point.
    let small = Rect::from_min_max(rect.min, inside_pos - Vec2::splat(5.0));
    let moved = View2d {
        center: view.to_model(rect, small.center()),
        ..view
    };
    assert!(hit(small, &moved, &d, &s, 24.0, inside_pos).is_empty());
    assert!(hit(rect, &view, &d, &s, 24.0, Pos2::new(f32::NAN, 0.0)).is_empty());
    assert!(hit(Rect::NOTHING, &view, &d, &s, 24.0, inside_pos).is_empty());
}

#[test]
fn a_fit_with_notes_shows_the_title_and_the_dimensions() {
    let d = elevation();
    let s = Style::office();
    let (min, max) = bounds_with_notes(&d, &s, 24.0).expect("bounds");
    // The shapes are inside; the title hangs below the floor, a dimension stands to the right.
    assert!(
        min.x <= d.min.x && min.y < d.min.y - 8.0,
        "{min:?} {:?}",
        d.min
    );
    assert!(max.x > d.max.x && max.y >= d.max.y, "{max:?} {:?}", d.max);
    // At twice the sheet scale the notes cover twice as much of the model.
    let (min2, _) = bounds_with_notes(&d, &s, 48.0).expect("bounds");
    let (drop, drop2) = (d.min.y - min.y, d.min.y - min2.y);
    assert!((drop2 / drop - 2.0).abs() < 0.05, "{drop} {drop2}");
    // Every note's box is on the canvas in the fitted view.
    let rect = canvas();
    let view = View2d::fit_notes(rect, &d, &s, 24.0, 12.0);
    let map = Map::new(rect, &view, 24.0);
    let est = |t: &str, size: f32, st: bool| estimate_width(t, size, st, 0.7);
    for n in &d.notes {
        for z in layout_note(&n.note, &map, &s, &est).zones {
            assert!(
                rect.expand(0.5).contains_rect(z.rect),
                "{}: {:?}",
                n.key,
                z.rect
            );
        }
    }
    // Nothing to fit: the default view, not a panic.
    let empty = Drawing::default();
    assert!(View2d::fit_notes(rect, &empty, &s, 24.0, 12.0).px_per_inch > 0.0);
    let bad = Drawing {
        min: v(f64::NAN, 0.0),
        max: v(f64::INFINITY, 0.0),
        ..Default::default()
    };
    assert_eq!(bounds_with_notes(&bad, &s, 24.0), None);
}

fn render_view(name: &str, view: View2d, drawing: Drawing, style: Style) -> Option<Picture> {
    if !crate::test_gpu::available() {
        return None;
    }
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .wgpu_setup(crate::test_gpu::setup())
        .build_ui(move |ui| {
            let rect = ui.ctx().content_rect();
            let painter = ui.painter_at(rect);
            paint_paper(&painter, rect);
            paint(
                &painter,
                rect,
                &view,
                &drawing,
                &style,
                24.0,
                &Marks::default(),
            );
        });
    harness.run();
    let image = harness.render().expect("render");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/rooms");
    std::fs::create_dir_all(&dir).expect("create target/tmp/rooms");
    image.save(dir.join(name)).expect("save png");
    Some(Picture {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
        ppp: 1.0,
    })
}

#[test]
fn extreme_views_draw_without_trouble() {
    let rect = Rect::from_min_size(Pos2::ZERO, SIZE.into());
    for (i, view) in [
        View2d {
            center: v(40.0, 34.0),
            px_per_inch: 400.0,
        },
        View2d {
            center: v(40.0, 34.0),
            px_per_inch: View2d::MAX_ZOOM,
        },
        View2d {
            center: v(40.0, 34.0),
            px_per_inch: View2d::MIN_ZOOM,
        },
        View2d {
            center: v(f64::NAN, 34.0),
            px_per_inch: 8.0,
        },
        View2d {
            center: v(1e300, -1e300),
            px_per_inch: f64::INFINITY,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let started = std::time::Instant::now();
        let name = format!("canvas_extreme_{i}.png");
        if render_view(&name, view, elevation(), Style::office()).is_none() {
            return;
        }
        eprintln!("view {i}: {:?}", started.elapsed());
        let _ = hit(
            rect,
            &view,
            &elevation(),
            &Style::office(),
            24.0,
            rect.center(),
        );
    }
}

#[test]
fn dashes_are_cut_only_where_they_show_and_stay_put() {
    let stroke = Stroke::new(1.0, Color32::BLACK);
    let ends = |shapes: &[egui::Shape]| -> Vec<[Pos2; 2]> {
        shapes
            .iter()
            .map(|s| match s {
                egui::Shape::LineSegment { points, .. } => *points,
                other => panic!("not a segment: {other:?}"),
            })
            .collect()
    };
    // A line ten million pixels long through a canvas 100 wide: only what shows.
    let path = [Pos2::new(-5.0e6, 10.0), Pos2::new(5.0e6, 10.0)];
    let clip = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 100.0));
    let mut out = Vec::new();
    dashes(&path, 6.0, 4.0, clip, stroke, &mut out);
    assert!((9..=12).contains(&out.len()), "{}", out.len());
    for [a, b] in ends(&out) {
        assert!(a.x < b.x && b.x >= -1.0 && a.x <= 101.0);
        assert!(
            ((b.x - a.x) - 6.0).abs() < 0.6,
            "a dash is a dash long: {a:?} {b:?}"
        );
    }
    // Off the canvas altogether: nothing.
    let mut none = Vec::new();
    dashes(
        &[Pos2::new(0.0, 500.0), Pos2::new(100.0, 500.0)],
        6.0,
        4.0,
        clip,
        stroke,
        &mut none,
    );
    assert!(none.is_empty());
    // A short line whole: dashes at 0, 10, 20, the last cut at the line's end; and the same
    // dashes when the canvas shows only part of it.
    let short = [Pos2::new(10.0, 10.0), Pos2::new(33.0, 10.0)];
    let mut whole = Vec::new();
    dashes(&short, 6.0, 4.0, clip, stroke, &mut whole);
    let whole = ends(&whole);
    assert_eq!(whole.len(), 3);
    assert!((whole[2][0].x - 30.0).abs() < 1e-3 && (whole[2][1].x - 33.0).abs() < 1e-3);
    let part = Rect::from_min_max(Pos2::new(19.0, 0.0), Pos2::new(100.0, 100.0));
    let mut cut = Vec::new();
    dashes(&short, 6.0, 4.0, part, stroke, &mut cut);
    assert_eq!(ends(&cut), whole[1..].to_vec());
    // Round a corner the pattern carries on: 8 along, then the dash's last 2... no: a dash
    // of 6 from 0, a gap to 10; the corner at 8 is in the gap, the next dash 2 past it.
    let bent = [
        Pos2::new(10.0, 10.0),
        Pos2::new(18.0, 10.0),
        Pos2::new(18.0, 30.0),
    ];
    let mut out = Vec::new();
    dashes(&bent, 6.0, 4.0, clip, stroke, &mut out);
    let out = ends(&out);
    assert!(
        (out[1][0] - Pos2::new(18.0, 12.0)).length() < 1e-3,
        "{out:?}"
    );
    // Nonsense lengths draw nothing and do not hang.
    let mut out = Vec::new();
    dashes(&short, 0.0, 0.0, clip, stroke, &mut out);
    dashes(&short, f32::NAN, 4.0, clip, stroke, &mut out);
    dashes(
        &[Pos2::new(f32::NAN, 0.0), Pos2::new(5.0, 5.0)],
        6.0,
        4.0,
        clip,
        stroke,
        &mut out,
    );
    assert!(out.is_empty());
}

#[test]
fn text_is_set_in_steps_and_never_huge() {
    assert_eq!(font_size(9.1), 9.0);
    assert_eq!(font_size(9.2), 9.25);
    assert_eq!(font_size(100.4), 100.0);
    assert_eq!(font_size(5000.0), MAX_TEXT);
    assert!(font_size(f32::NAN) > 0.0 && font_size(0.0) > 0.0);
}

#[test]
fn the_grid_is_a_foot_square_and_fades_out() {
    if !crate::test_gpu::available() {
        return;
    }
    let shot = |px_per_inch: f64| {
        let view = View2d {
            center: v(0.0, 0.0),
            px_per_inch,
        };
        let mut harness = Harness::builder()
            .with_size([240.0, 240.0])
            .wgpu_setup(crate::test_gpu::setup())
            .build_ui(move |ui| {
                let rect = ui.ctx().content_rect();
                let painter = ui.painter_at(rect);
                paint_paper(&painter, rect);
                paint_grid(&painter, rect, &view);
            });
        harness.run();
        let image = harness.render().expect("render");
        Picture {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
            ppp: 1.0,
        }
    };
    // 4 px to the inch: a line every 48 px, through the origin at the middle (120).
    let pic = shot(4.0);
    let row: Vec<u32> = (0..240)
        .filter(|x| pic.pixel(*x, 100) == rgb(GRID))
        .collect();
    assert_eq!(row, vec![24, 72, 120, 168, 216], "one crisp pixel each");
    let column: Vec<u32> = (0..240)
        .filter(|y| pic.pixel(100, *y) == rgb(GRID))
        .collect();
    assert_eq!(column.len(), 5);
    // Zoomed far out: plain paper.
    let pic = shot(0.2);
    assert!((0..240).all(|x| pic.pixel(x, 100) == rgb(PAPER)));
}
