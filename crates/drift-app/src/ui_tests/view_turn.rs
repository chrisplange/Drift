//! Views turned by quarter turns on a sheet: what they print, and working with one.

use std::f64::consts::{FRAC_PI_2, PI};

use drift_core::{
    Anchor, Annotation, Bounds, Constraint, EntityId, Fill, FillKind, Hatch, Leader, OrdinateAxis,
    PlacedView, QuarterTurn, SheetAnnotation, SheetAnnotationId, SketchText, SpotKind,
};
use drift_draft::page::{Drawing, Item, Prim};
use egui_kittest::kittest::Queryable;

use super::sheet_annotations::{V, click, depth, double_click, drag, on_paper, on_sheet, text_of};
use super::sheets_panel::right_click;
use super::*;
use crate::sheet_notes::tests::{Plan, plan};

const LEFT: QuarterTurn = QuarterTurn::Left;
/// The middle of the plan's view on its sheet.
const MIDDLE: DVec2 = DVec2::new(200.0, 150.0);

/// The plan's page with its view turned by `turn`.
fn page(p: &mut Plan, turn: QuarterTurn) -> Drawing {
    let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
    s.viewports[0].turn = turn;
    p.ed.doc.set_sheet(p.sheet, s);
    p.page(p.sheet)
}

fn placed(h: &Harness<'_, DriftApp>, p: &Plan) -> PlacedView {
    let doc = &h.state().drawing.editor.doc;
    doc.placed_views(doc.sheet(p.sheet).unwrap()).remove(0)
}

/// Points that say where all of a primitive lies.
fn points(prim: &Prim) -> Vec<DVec2> {
    let round = |c: DVec2, r: f64, a: f64| c + DVec2::from_angle(a) * r;
    match prim {
        Prim::Picture(p) => p.outline(),
        Prim::Line(a, b) => vec![*a, *b],
        Prim::Polyline { points, .. } => points.clone(),
        Prim::Circle { center, radius } => vec![*center, *center + DVec2::X * *radius],
        Prim::Arc {
            center,
            radius,
            start,
            sweep,
        } => vec![
            round(*center, *radius, *start),
            round(*center, *radius, start + sweep / 3.0),
            round(*center, *radius, start + sweep),
        ],
        Prim::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            let up = major.normalize().perp() * *minor;
            [*start, start + sweep / 3.0, start + sweep]
                .map(|t| *center + *major * t.cos() + up * t.sin())
                .to_vec()
        }
        Prim::Bezier { p } => p.to_vec(),
        Prim::Fill { rings, .. } => rings.concat(),
        Prim::Text {
            at, height, angle, ..
        } => vec![*at, round(*at, *height, *angle)],
        Prim::Insert { .. } | Prim::Hatch(_) => panic!("none on a sheet"),
    }
}

/// What the page draws but the view's own white paper.
fn drawn(d: &Drawing) -> Vec<&Item> {
    let paper = |i: &&Item| !matches!(i.prim, Prim::Fill { mask: true, .. });
    d.items.iter().filter(paper).collect()
}

#[test]
fn a_turned_view_draws_its_horizontal_line_vertical_inside_its_frame() {
    let mut p = plan();
    let d = page(&mut p, LEFT);
    let lines: Vec<&Item> = drawn(&d);
    assert_eq!(lines.len(), 1);
    let Prim::Line(a, b) = lines[0].prim else {
        panic!("a line");
    };
    assert_eq!((a, b), (V(200.0, 100.0), V(200.0, 200.0)));
    let doc = &p.ed.doc;
    let v = doc.placed_views(doc.sheet(p.sheet).unwrap()).remove(0);
    let frame = Bounds {
        min: V(150.0, 50.0),
        max: V(250.0, 250.0),
    };
    assert_eq!(v.frame.bounds(), frame);
    // One that runs out of the crop is cut at the frame.
    let ends = [V(-900.0, 100.0), V(2000.0, 100.0)].map(|q| p.ed.doc.add_point(q));
    p.ed.doc.add_line(ends[0], ends[1]).unwrap();
    let d = page(&mut p, LEFT);
    for i in drawn(&d) {
        let inside = |q: &DVec2| q.cmpge(frame.min - 0.01).all() && q.cmple(frame.max + 0.01).all();
        let ends = points(&i.prim);
        assert!(ends.iter().all(inside), "{ends:?}");
    }
}

/// Every kind of thing a view draws, a quarter, a half and three quarters round: where the level
/// view has it, turned about the middle of the frame.
#[test]
fn everything_in_a_turned_view_is_the_level_one_turned() {
    let mut p = plan();
    let doc = &mut p.ed.doc;
    let c = doc.add_point(V(300.0, 200.0));
    let [s, e] = [V(400.0, 200.0), V(300.0, 300.0)].map(|q| doc.add_point(q));
    doc.add_arc(c, s, e).unwrap();
    let far = doc.add_point(V(900.0, -200.0));
    let ends = [V(1050.0, -150.0), V(890.0, -170.0)].map(|q| doc.add_point(q));
    doc.add_ellipse(far, ends[0], ends[1]).unwrap();
    let q = [
        V(-300.0, -300.0),
        V(-200.0, -100.0),
        V(0.0, -350.0),
        V(100.0, -250.0),
    ];
    let q = q.map(|q| doc.add_point(q));
    doc.add_bezier(q[0], q[1], q[2], q[3]).unwrap();
    let c = [
        V(-300.0, 100.0),
        V(0.0, 100.0),
        V(0.0, 250.0),
        V(-300.0, 250.0),
    ];
    let c = c.map(|q| doc.add_point(q));
    let sides = (0..4).map(|k| doc.add_line(c[k], c[(k + 1) % 4]).unwrap());
    let sides: Vec<EntityId> = sides.collect();
    let mut hatch = Hatch::new("ANSI31");
    hatch.angle = 20.0;
    doc.add_fill(Fill::new(sides, V(-200.0, 150.0), FillKind::Hatch(hatch)));
    let mut text = SketchText::new("Two\nlines", V(500.0, 350.0), 40.0);
    text.angle = 30.0;
    doc.add_text(text);
    let level = page(&mut p, QuarterTurn::None);
    let level = drawn(&level);
    assert!(level.len() > 15);
    for turn in [LEFT, QuarterTurn::Half, QuarterTurn::Right] {
        let turned = page(&mut p, turn);
        let turned = drawn(&turned);
        assert_eq!(turned.len(), level.len());
        for (a, b) in level.iter().zip(&turned) {
            assert_eq!((&a.layer, a.pen), (&b.layer, b.pen));
            let (was, now) = (points(&a.prim), points(&b.prim));
            assert_eq!(was.len(), now.len());
            for (was, now) in was.into_iter().zip(now) {
                let to = MIDDLE + turn.apply(was - MIDDLE);
                assert!(
                    to.distance(now) < 1e-6,
                    "{turn:?} {:?}: {:?}",
                    a.prim,
                    b.prim
                );
            }
        }
    }
}

/// For an Illustrator file a hatch on a sheet is one area with its pattern, cut to the view's
/// frame: drawn, it is the lines any other page has, however the view is turned.
#[test]
fn a_whole_hatch_on_a_sheet_draws_the_lines_it_stands_for() {
    let mut p = plan();
    let doc = &mut p.ed.doc;
    // (Reaching out of the view on two sides, with a round hole.)
    let c = [
        V(-300.0, 100.0),
        V(4000.0, 100.0),
        V(4000.0, 3000.0),
        V(-300.0, 3000.0),
    ];
    let c = c.map(|q| doc.add_point(q));
    let sides = (0..4).map(|k| doc.add_line(c[k], c[(k + 1) % 4]).unwrap());
    let sides: Vec<EntityId> = sides.collect();
    let middle = doc.add_point(V(300.0, 300.0));
    doc.add_circle(middle, 90.0).unwrap();
    let mut hatch = Hatch::new("ANSI33");
    hatch.angle = 20.0;
    hatch.origin = V(35.0, -20.0);
    doc.add_fill(Fill::new(sides, V(-200.0, 150.0), FillKind::Hatch(hatch)));
    for turn in QuarterTurn::ALL {
        page(&mut p, turn);
        let lines = p.page(p.sheet);
        let whole = p.page_with(
            p.sheet,
            &drift_edit::fills::PatternLibrary::default().kept_whole(),
        );
        let hatches = |d: &Drawing| {
            let of = |i: &&Item| matches!(i.prim, Prim::Hatch(_));
            d.items.iter().filter(of).count()
        };
        assert_eq!((hatches(&lines), hatches(&whole)), (0, 1));
        // How long its lines are, and the middle of them all.
        let drawn = |d: &Drawing| {
            let mut sum = (0.0, DVec2::ZERO);
            for i in drift_draft::page::without_hatches(&d.items).filter(|i| i.hatch) {
                let Prim::Line(a, b) = i.prim else {
                    panic!("{:?}", i.prim)
                };
                sum.0 += a.distance(b);
                sum.1 += (a + b) / 2.0 * a.distance(b);
            }
            (sum.0, sum.1 / sum.0)
        };
        let ((a, at), (b, bt)) = (drawn(&lines), drawn(&whole));
        assert!(a > 1000.0 && (a - b).abs() < 1e-3 * a, "{turn:?}: {a} {b}");
        assert!(at.distance(bt) < 0.02, "{turn:?}: {at} {bt}");
    }
}

/// The model's own dimensions and marks in a turned view: every text reads from the bottom or the
/// right, and what stays level does.
#[test]
fn no_text_in_a_turned_view_reads_upside_down() {
    let mut p = plan();
    let doc = &mut p.ed.doc;
    let up = doc.add_point(V(0.0, 400.0));
    let wall = doc.add_line(p.a, up).unwrap();
    let c = doc.add_point(V(500.0, 200.0));
    let [s, e] = [V(600.0, 200.0), V(500.0, 300.0)].map(|q| doc.add_point(q));
    let arc = doc.add_arc(c, s, e).unwrap();
    let (a, b) = (p.a, s);
    let value = 1.0;
    for c in [
        Constraint::Distance {
            a: p.a,
            b: p.b,
            value,
        },
        Constraint::HorizontalDistance { a, b, value },
        Constraint::VerticalDistance { a, b, value },
        Constraint::Radius { curve: arc, value },
        Constraint::Angle {
            a: p.line,
            b: wall,
            degrees: 90.0,
        },
    ] {
        let c = drift_solver::measure(doc, &c).map_or(c, |v| c.with_value(v));
        doc.add_constraint(c).unwrap();
    }
    for axis in [OrdinateAxis::X, OrdinateAxis::Y] {
        doc.add_annotation(Annotation::Ordinate {
            origin: p.a,
            point: s,
            axis,
            at: -150.0,
        })
        .unwrap();
    }
    let level = SpotKind::Level { datum: None };
    doc.add_annotation(Annotation::Spot {
        at: Anchor::Point(s),
        what: level,
        label: V(10.0, 0.0),
        prefix: String::new(),
        suffix: String::new(),
        text: String::new(),
    })
    .unwrap();
    let note = Annotation::Note {
        text: "Oak".into(),
        at: V(200.0, 100.0),
        leaders: vec![Leader::to(Anchor::Point(up))],
        style: Default::default(),
    };
    doc.add_annotation(note).unwrap();
    for turn in QuarterTurn::ALL {
        let d = page(&mut p, turn);
        let mut texts = 0;
        for i in &d.items {
            let Prim::Text { angle, text, .. } = &i.prim else {
                continue;
            };
            texts += 1;
            let a = (angle + PI).rem_euclid(2.0 * PI) - PI;
            assert!(
                a > -FRAC_PI_2 + 1e-3 && a <= FRAC_PI_2 + 1e-3,
                "{turn:?} {text}: {a}"
            );
            if text == "Oak" {
                assert_eq!(a, 0.0, "a note stays level");
            }
        }
        assert!(texts >= 9, "{texts}");
    }
}

/// A dimension through a turned view is laid out on the screen as it prints.
#[test]
fn a_turned_dimension_is_on_screen_where_it_prints() {
    let mut p = plan();
    let id = p.dimension();
    let pages = QuarterTurn::ALL.map(|t| (t, page(&mut p, t), p.ed.doc.clone()));
    let Some((mut h, _)) = on_sheet() else { return };
    for (turn, d, doc) in pages {
        h.state_mut().drawing.editor.doc = doc;
        h.run();
        h.run();
        let texts = crate::sheet_notes::tests::texts(&d);
        let (_, at, _) = texts.iter().find(|t| t.0 == "1000").expect("its value");
        let shown = text_of(&h, p.sheet, id);
        let away = (on_paper(&h, *at) - shown).length();
        let zoom = h.state().drawing.view.preview.zoom;
        assert!(away < 12.0 * zoom, "{turn:?}: {away} px off");
    }
}

fn label(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> DVec2 {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Dimension { label: Some(l), .. }) => *l,
        other => panic!("a placed dimension: {other:?}"),
    }
}

/// Turn the plan's view from the Inspector, by the button called `name`.
fn turn(h: &mut Harness<'_, DriftApp>, name: &str) {
    let at = on_paper(h, V(200.0, 175.0));
    click(h, at);
    h.run();
    let at = h.get_by_label(name).rect().center();
    click(h, at);
    h.run();
    h.run();
}

#[test]
fn a_sheet_dimension_stays_on_its_line_when_its_view_is_turned() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let id = p.dimension();
    h.state_mut().drawing.editor.doc = p.ed.doc.clone();
    h.run();
    let from = depth(&h);
    turn(&mut h, "Turn 90° counterclockwise");
    assert_eq!(depth(&h), from + 1);
    assert_eq!(placed(&h, &p).turn, LEFT);
    assert_eq!(label(&h, &p, id), V(0.0, -10.0));
    // The line runs up the paper at 200: the dimension is 10 to its right.
    let at = text_of(&h, p.sheet, id);
    let mark = on_paper(&h, V(210.0, 150.0));
    let zoom = h.state().drawing.view.preview.zoom;
    assert!(
        (at.y - mark.y).abs() < 3.0 && (at.x - mark.x).abs() < 6.0 * zoom,
        "{at:?} {mark:?}"
    );
    save_png("drift_ui_view_turned.png", &mut h);
    // Dragged by its line 5 mm to the right, it is 15 off.
    let hold = on_paper(&h, V(210.0, 115.0));
    let by = on_paper(&h, V(215.0, 115.0)) - hold;
    h.key_down_modifiers(EguiModifiers::COMMAND, Key::F20);
    drag(&mut h, hold, hold + by);
    let now = label(&h, &p, id);
    assert!(now.x.abs() < 0.2 && (now.y + 15.0).abs() < 0.2, "{now:?}");
    turn(&mut h, "Turn 90° clockwise");
    assert_eq!(placed(&h, &p).turn, QuarterTurn::None);
}

#[test]
fn a_detail_and_several_views_can_be_turned_from_their_menu() {
    let mut p = plan();
    let doc = &mut p.ed.doc;
    let crop = Bounds::from_center_half_size(V(0.0, 0.0), V(150.0, 100.0));
    let mut v = drift_core::View::new("Detail A", crop, 5.0);
    v.detail = Some(drift_core::Detail::new(p.view, "A"));
    let v = doc.add_view(v);
    let mut s = doc.sheet(p.sheet).unwrap().clone();
    s.viewports
        .push(drift_core::Viewport::new(v, V(360.0, 230.0)));
    doc.set_sheet(p.sheet, s);
    let Some((mut h, _)) = on_sheet() else { return };
    h.state_mut().drawing.editor.doc = p.ed.doc.clone();
    h.run();
    let turns = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let s = doc.sheet(p.sheet).unwrap();
        [s.viewports[0].turn, s.viewports[1].turn]
    };
    let at = on_paper(&h, V(360.0, 230.0));
    click(&mut h, at);
    right_click(&mut h, at);
    // (The Inspector has a button of that name too.)
    let items = h.query_all_by_label("Turn 90° clockwise");
    items.last().expect("in the menu").click();
    h.run();
    h.run();
    assert_eq!(turns(&h), [QuarterTurn::None, QuarterTurn::Right]);
    let from = depth(&h);
    let doc = &h.state().drawing.editor.doc;
    let views = doc.placed_views(doc.sheet(p.sheet).unwrap());
    h.state_mut().pick_views(p.sheet, &views, [0, 1].into(), 0);
    let ctx = h.ctx.clone();
    let command = crate::commands::Command::TurnViews(LEFT);
    h.state_mut().run_command(&ctx, command);
    h.run();
    assert_eq!(turns(&h), [LEFT, QuarterTurn::None]);
    assert_eq!(depth(&h), from + 1);
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("2 views turned 90° counterclockwise"));
}

#[test]
fn a_turned_frames_edge_and_a_pan_leave_the_drawing_with_the_pointer() {
    use crate::app::sheets_ui::{ViewGrip, dragged_view};
    let p = plan();
    let doc = &p.ed.doc;
    let mut v = doc.placed_views(doc.sheet(p.sheet).unwrap()).remove(0);
    for turn in QuarterTurn::ALL {
        v.turn = turn;
        for side in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1)] {
            let to = dragged_view(&v, ViewGrip::Resize(side.0, side.1), V(-7.0, 5.0));
            for w in [V(0.0, 0.0), V(300.0, 40.0)] {
                assert!(
                    to.to_paper(w).distance(v.to_paper(w)) < 1e-9,
                    "{turn:?} {side:?}"
                );
            }
        }
        let to = dragged_view(&v, ViewGrip::Pan, V(-7.0, 5.0));
        let by = to.to_paper(V(0.0, 0.0)) - v.to_paper(V(0.0, 0.0));
        assert!(by.distance(V(-7.0, 5.0)) < 1e-9);
    }
}

/// Entered, the model lies as the view does on the sheet: a line goes where it is clicked, the
/// arrows move the way they point, and a box dragged left takes what it touches.
#[test]
fn working_in_a_turned_view_goes_by_the_screen() {
    let Some((mut h, p)) = on_sheet() else { return };
    turn(&mut h, "Turn 90° counterclockwise");
    let at = on_paper(&h, V(170.0, 180.0));
    double_click(&mut h, at);
    h.run();
    assert!(h.state().in_view());
    let view = placed(&h, &p);
    for w in [V(0.0, 0.0), V(1000.0, 0.0)] {
        let (canvas, paper) = (screen(&h, w), on_paper(&h, view.to_paper(w)));
        assert!((canvas - paper).length() < 0.01, "{canvas:?} {paper:?}");
    }
    save_png("drift_ui_view_turned_in.png", &mut h);
    // The arrow to the right moves the line to the right of the screen: down in the model.
    h.state_mut().drawing.editor.selection = [p.line].into();
    h.run();
    let was = screen(&h, V(500.0, 0.0));
    h.key_press(Key::ArrowRight);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    let [a, b] = [p.a, p.b].map(|e| doc.point(e).unwrap());
    let now = screen(&h, (a + b) * 0.5);
    assert!(
        now.x > was.x + 0.01 && (now.y - was.y).abs() < 0.01,
        "{was:?} {now:?}"
    );
    // A box from its right to its left across the middle of the line: crossing.
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    let across = egui::vec2(40.0, 0.0);
    drag(&mut h, now + across + egui::vec2(0.0, 15.0), now - across);
    assert!(
        h.state().drawing.editor.selection.contains(&p.line),
        "crossing takes it"
    );
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    drag(&mut h, now - across, now + across + egui::vec2(0.0, 15.0));
    assert!(
        h.state().drawing.editor.selection.is_empty(),
        "a window doesn't"
    );
}
