//! Filled areas on a sheet's own paper: the Fill tool there, what they print, picking and
//! styling them, and Arrange among a sheet's things.

use std::collections::BTreeSet;

use drift_core::{
    FillKind, FillStyle, Hatch, PaperPen, PaperShape, SheetAnnotation, SheetAnnotationId,
};
use drift_draft::page::{Drawing, Prim};
use egui::accesskit::Role;

use super::*;
use crate::app::sheet_draw::PaperTool;
use crate::sheet_notes::tests::{Plan, plan};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet (a 1:10 view whose frame is from (100, 100) to
/// (300, 200) on the paper), with what `add` put on it.
fn on_sheet(add: impl FnOnce(&mut Plan)) -> Option<(Harness<'static, DriftApp>, Plan)> {
    let mut h = harness()?;
    let mut p = plan();
    add(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    Some((h, p))
}

fn put(p: &mut Plan, a: SheetAnnotation) -> SheetAnnotationId {
    p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap()
}

fn region(shape: PaperShape, kind: FillKind) -> SheetAnnotation {
    SheetAnnotation::Region {
        shape,
        fill: FillStyle {
            kind,
            ..FillStyle::default()
        },
        outline: None,
    }
}

/// An L with its notch at the upper right: (150, 120) to (250, 180), notched from (200, 150).
fn ell() -> PaperShape {
    PaperShape::Polyline {
        points: vec![
            V(150.0, 120.0),
            V(250.0, 120.0),
            V(250.0, 150.0),
            V(200.0, 150.0),
            V(200.0, 180.0),
            V(150.0, 180.0),
        ],
        closed: true,
    }
}

fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let d = (p - app.drawing.view.preview.center) * f64::from(app.drawing.view.preview.zoom);
    rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
}

fn click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    click(h, at);
}

/// Drag from `from` to `to` on the paper; `stop` before letting go.
fn drag_paper(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2, stop: bool) {
    let (from, to) = (on_paper(h, from), on_paper(h, to));
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    if !stop {
        button(h, to, false);
        h.run();
    }
}

fn annotation(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> SheetAnnotation {
    let doc = &h.state().drawing.editor.doc;
    doc.sheet_annotation(p.sheet, id).expect("there").clone()
}

fn regions(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<(PaperShape, FillStyle, Option<PaperPen>)> {
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    sheet
        .annotations
        .values()
        .filter_map(|a| match a {
            SheetAnnotation::Region {
                shape,
                fill,
                outline,
            } => Some((shape.clone(), fill.clone(), *outline)),
            _ => None,
        })
        .collect()
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn picked(h: &Harness<'_, DriftApp>) -> BTreeSet<SheetAnnotationId> {
    h.state().picked_sheet_annotations()
}

fn page(h: &mut Harness<'_, DriftApp>) -> Drawing {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    d.clone()
}

/// Where the fill whose ring is the corners of `shape` is on the page, with whether it is a
/// mask and its triangles.
fn fill_on(d: &Drawing, shape: &PaperShape) -> Option<(usize, bool, Vec<[DVec2; 3]>)> {
    let corners = shape.grips();
    d.items.iter().enumerate().find_map(|(k, i)| match &i.prim {
        Prim::Fill {
            rings,
            triangles,
            mask,
        } if rings.len() == 1
            && rings[0].len() == corners.len()
            && corners
                .iter()
                .all(|c| rings[0].iter().any(|r| r.distance(*c) < 1e-6)) =>
        {
            Some((k, *mask, triangles.clone()))
        }
        _ => None,
    })
}

fn arrange_key(h: &mut Harness<'_, DriftApp>, key: Key, all_the_way: bool) {
    let shift = if all_the_way {
        EguiModifiers::SHIFT
    } else {
        EguiModifiers::NONE
    };
    h.key_press_modifiers(EguiModifiers::COMMAND | shift, key);
    h.run();
}

#[test]
fn a_masking_region_on_a_sheet_hides_the_view_under_it() {
    let Some((mut h, _)) = on_sheet(|p| {
        put(p, region(ell(), FillKind::Paper));
    }) else {
        return;
    };
    let d = page(&mut h);
    let (at, mask, triangles) = fill_on(&d, &ell()).expect("the mask on the page");
    assert!(mask);
    // Over all of the view: its line runs through it, drawn before.
    let line = d
        .items
        .iter()
        .position(|i| {
            matches!(i.prim, Prim::Line(a, b)
                if a.distance(V(150.0, 150.0)) < 1e-6 && b.distance(V(250.0, 150.0)) < 1e-6)
        })
        .expect("the view's line");
    assert!(line < at);
    // It is an L: nothing covers its notch.
    assert!(!triangles.is_empty());
    let area: f64 = triangles
        .iter()
        .map(|[a, b, c]| (*b - *a).perp_dot(*c - *a).abs() / 2.0)
        .sum();
    assert!((area - (100.0 * 30.0 + 50.0 * 30.0)).abs() < 1e-2, "{area}");
    for [a, b, c] in triangles {
        let middle = (a + b + c) / 3.0;
        assert!(!(middle.x > 200.01 && middle.y > 150.01), "{middle}");
    }
    save_png("drift_ui_sheet_mask.png", &mut h);
}

#[test]
fn to_front_puts_one_sheet_region_over_another() {
    let (low, high) = (
        PaperShape::rectangle(V(20.0, 20.0), V(60.0, 50.0)),
        PaperShape::rectangle(V(40.0, 30.0), V(80.0, 60.0)),
    );
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        ids.push(put(p, region(low.clone(), FillKind::Solid)));
        ids.push(put(p, region(high.clone(), FillKind::Solid)));
    }) else {
        return;
    };
    let over = |h: &mut Harness<'_, DriftApp>| {
        let d = page(h);
        fill_on(&d, &low).unwrap().0 > fill_on(&d, &high).unwrap().0
    };
    let both = V(50.0, 40.0);
    assert!(!over(&mut h));
    click_paper(&mut h, both);
    assert_eq!(picked(&h), [ids[1]].into(), "the later is on top");
    click_paper(&mut h, V(25.0, 25.0));
    assert_eq!(picked(&h), [ids[0]].into());
    let before = depth(&h);
    arrange_key(&mut h, Key::CloseBracket, true);
    assert_eq!(depth(&h), before + 1);
    assert!(over(&mut h));
    click_paper(&mut h, both);
    assert_eq!(
        picked(&h),
        [ids[0]].into(),
        "what is seen is what is picked"
    );
    h.state_mut().undo();
    h.run();
    assert!(!over(&mut h), "one undo puts it back");
    // Up again with its button in the Inspector, and Send to back: as they were made.
    h.get_by_label("Bring to front").click();
    h.run();
    assert!(over(&mut h));
    let order = |h: &Harness<'_, DriftApp>| {
        let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
        sheet.order.clone()
    };
    assert!(!order(&h).is_empty());
    arrange_key(&mut h, Key::OpenBracket, true);
    assert!(!over(&mut h));
    assert!(order(&h).is_empty());
    // There already: said, and no step.
    let before = depth(&h);
    arrange_key(&mut h, Key::OpenBracket, true);
    assert_eq!(depth(&h), before);
    let said = h.state().status.as_ref().unwrap().text.clone();
    assert_eq!(said, "Already at the back of the sheet");
}

#[test]
fn h_on_a_sheet_draws_a_fill_on_the_paper_and_stays_on_the_sheet() {
    let Some((mut h, p)) = on_sheet(|_| {}) else {
        return;
    };
    let hint = |h: &Harness<'_, DriftApp>| h.state().sheet_step_hint().unwrap_or_default();
    let before = depth(&h);
    h.key_press(Key::H);
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Fill));
    let said: Option<String> = h.ctx.data(|d| d.get_temp(crate::overlay::toast_text_id()));
    assert_eq!(said.as_deref(), Some("Drawing on sheet"));
    assert_eq!(
        hint(&h),
        "Fill: drag a rectangle, or click corners · H: solid · Esc for Select"
    );
    // A drag: a rectangle from where the button went down.
    drag_paper(&mut h, V(20.0, 30.0), V(60.0, 70.0), false);
    let all = regions(&h, &p);
    assert_eq!(all.len(), 1);
    assert!(all[0].0.is_rectangle());
    let corners = all[0].0.grips();
    assert!(corners[0].distance(V(20.0, 30.0)) < 0.5, "{corners:?}");
    assert!(corners[2].distance(V(60.0, 70.0)) < 0.5, "{corners:?}");
    assert!(matches!(&all[0].1.kind, FillKind::Hatch(h) if h.pattern == "ANSI31"));
    assert_eq!(depth(&h), before + 1);
    // Given up with Esc: nothing, and the tool is kept.
    drag_paper(&mut h, V(20.0, 80.0), V(60.0, 95.0), true);
    h.key_press(Key::Escape);
    h.run();
    let at = on_paper(&h, V(60.0, 95.0));
    button(&h, at, false);
    h.run();
    assert_eq!(regions(&h, &p).len(), 1);
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Fill));
    // Clicks: a polygon, closed on its start. H on the way switches to solid and keeps the
    // corners.
    let corners = [
        V(320.0, 30.0),
        V(380.0, 30.0),
        V(380.0, 60.0),
        V(330.0, 80.0),
    ];
    for (k, c) in corners.into_iter().enumerate() {
        click_paper(&mut h, c);
        if k == 1 {
            assert_eq!(
                hint(&h),
                "Click the next corner, or the start to close · Esc cancels"
            );
            h.key_press(Key::H);
            h.run();
            assert_eq!(h.state().status.as_ref().unwrap().text, "Fill: Solid");
        }
    }
    assert_eq!(regions(&h, &p).len(), 1, "not yet");
    click_paper(&mut h, corners[0]);
    let all = regions(&h, &p);
    assert_eq!(all.len(), 2);
    let PaperShape::Polyline {
        points,
        closed: true,
    } = &all[1].0
    else {
        panic!("{:?}", all[1].0);
    };
    assert_eq!(points.len(), 4);
    for (a, b) in points.iter().zip(corners) {
        assert!(a.distance(b) < 0.5, "{a} {b}");
    }
    assert_eq!(all[1].1.kind, FillKind::Solid);
    assert_eq!(depth(&h), before + 2, "one step each");
    // Enter closes one too.
    for c in &corners[..3] {
        click_paper(&mut h, *c - V(0.0, 20.0));
    }
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(regions(&h, &p).len(), 3);
    // Nothing of it is the model's.
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.fills().count(), 0);
    assert_eq!(doc.iter().count(), plan().ed.doc.iter().count());
    save_png("drift_ui_sheet_fills.png", &mut h);
}

#[test]
fn the_arrange_keys_on_a_sheet_leave_the_model_alone() {
    let mut fills = Vec::new();
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        // Two filled squares in the model, and two areas on the sheet.
        for x in [0.0, 5.0] {
            let c = [(0.0, 0.0), (90.0, 0.0), (90.0, 90.0), (0.0, 90.0)]
                .map(|(a, b)| p.ed.doc.add_point(V(300.0 + x + a, 200.0 + x + b)));
            let sides: Vec<_> = (0..4)
                .map(|k| p.ed.doc.add_line(c[k], c[(k + 1) % 4]).unwrap())
                .collect();
            let seed = V(300.0 + x + 45.0, 245.0 + x);
            let f = drift_core::Fill::new(sides, seed, FillKind::Solid);
            fills.push(p.ed.doc.add_fill(f));
        }
        for x in [20.0, 30.0] {
            let shape = PaperShape::rectangle(V(x, 20.0), V(x + 30.0, 50.0));
            ids.push(put(p, region(shape, FillKind::Solid)));
        }
    }) else {
        return;
    };
    let orders = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.fills().map(|(_, f)| f.order).collect::<Vec<_>>()
    };
    let sheet_order = |h: &Harness<'_, DriftApp>| {
        let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
        sheet.drawing_order()
    };
    let pick_model = |h: &mut Harness<'_, DriftApp>| {
        h.state_mut().drawing.editor.selected_fills = [fills[0]].into();
    };
    pick_model(&mut h);
    let (was, before) = (orders(&h), depth(&h));
    arrange_key(&mut h, Key::CloseBracket, true);
    assert_eq!((orders(&h), depth(&h)), (was.clone(), before));
    // With something of the sheet's picked, that moves.
    h.state_mut().pick_sheet_annotations([ids[0]].into());
    h.run();
    pick_model(&mut h);
    arrange_key(&mut h, Key::CloseBracket, false);
    assert_eq!(sheet_order(&h), [ids[1], ids[0]]);
    assert_eq!((orders(&h), depth(&h)), (was.clone(), before + 1));
    // In the middle of a drag it waits: the drag is still one step.
    drag_paper(&mut h, V(25.0, 45.0), V(25.0, 65.0), true);
    arrange_key(&mut h, Key::OpenBracket, true);
    let at = on_paper(&h, V(25.0, 65.0));
    button(&h, at, false);
    h.run();
    assert_eq!(sheet_order(&h), [ids[1], ids[0]]);
    assert_eq!(depth(&h), before + 2);
    // Inside the entered view the keys are the model's.
    let at = on_paper(&h, V(200.0, 110.0));
    super::sheet_annotations::double_click(&mut h, at);
    h.run();
    assert!(h.state().in_view());
    pick_model(&mut h);
    arrange_key(&mut h, Key::CloseBracket, true);
    assert_ne!(orders(&h), was);
    assert_eq!(sheet_order(&h), [ids[1], ids[0]]);
}

#[test]
fn a_region_is_picked_inside_and_what_is_over_it_first() {
    let mut ids = Vec::new();
    let Some((mut h, _)) = on_sheet(|p| {
        // Made last, it is still under the line and the note.
        let line = PaperShape::line(V(20.0, 40.0), V(80.0, 40.0));
        ids.push(put(p, SheetAnnotation::line(line, PaperPen::default())));
        ids.push(put(p, SheetAnnotation::note("NOTE", V(50.0, 60.0))));
        let shape = PaperShape::rectangle(V(20.0, 20.0), V(80.0, 80.0));
        ids.push(put(p, region(shape, FillKind::Solid)));
        // A closed line: picked by its edge.
        let shape = PaperShape::rectangle(V(320.0, 20.0), V(380.0, 80.0));
        ids.push(put(p, SheetAnnotation::line(shape, PaperPen::default())));
    }) else {
        return;
    };
    for (at, want) in [
        (V(35.0, 30.0), Some(ids[2])),
        (V(35.0, 40.0), Some(ids[0])),
        (V(50.0, 60.0), Some(ids[1])),
        (V(350.0, 50.0), None),
        (V(320.0, 50.0), Some(ids[3])),
    ] {
        click_paper(&mut h, at);
        assert_eq!(picked(&h), want.into_iter().collect(), "{at}");
    }
    // Moved by a drag from its inside, one step.
    let before = depth(&h);
    drag_paper(&mut h, V(35.0, 30.0), V(45.0, 25.0), false);
    assert_eq!(picked(&h), [ids[2]].into());
    assert_eq!(depth(&h), before + 1);
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Move sheet fill")
    );
}

#[test]
fn a_double_click_on_a_region_over_a_view_enters_the_view() {
    let Some((mut h, _)) = on_sheet(|p| {
        put(p, region(ell(), FillKind::Solid));
    }) else {
        return;
    };
    let at = on_paper(&h, V(170.0, 135.0));
    super::sheet_annotations::double_click(&mut h, at);
    h.run();
    assert!(h.state().in_view());
}

/// The controls of the Inspector called `label`.
fn control(h: &Harness<'_, DriftApp>, label: &str) -> egui::Rect {
    let canvas = h.state().drawing.view.canvas_rect.right();
    h.query_all_by_label(label)
        .map(|n| n.rect())
        .find(|r| r.left() > canvas)
        .unwrap_or_else(|| panic!("{label} in the Inspector"))
}

#[test]
fn a_picked_region_is_styled_in_the_inspector() {
    let a = PaperShape::rectangle(V(20.0, 20.0), V(60.0, 60.0));
    let b = PaperShape::rectangle(V(20.0, 220.0), V(60.0, 260.0));
    let hatch = |x: f64| {
        FillKind::Hatch(Hatch {
            origin: V(x, 0.0),
            ..Hatch::new("ANSI31")
        })
    };
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        ids.push(put(p, region(a.clone(), hatch(1.0))));
        ids.push(put(p, region(b.clone(), hatch(2.0))));
        let line = PaperShape::line(V(320.0, 20.0), V(380.0, 20.0));
        ids.push(put(p, SheetAnnotation::line(line, PaperPen::default())));
    }) else {
        return;
    };
    let pick = |h: &mut Harness<'_, DriftApp>, ids: &[SheetAnnotationId]| {
        h.state_mut()
            .pick_sheet_annotations(ids.iter().copied().collect());
        h.run();
        h.run();
    };
    pick(&mut h, &ids[..1]);
    let before = depth(&h);
    // (On paper a pattern has one size, and no layer to take a colour from.)
    assert!(h.query_by_label("Size").is_none());
    assert!(h.query_by_label("By layer").is_none());
    for (k, (name, mask)) in [("Solid", false), ("Paper", true)].into_iter().enumerate() {
        let at = control(&h, name).center();
        click(&mut h, at);
        assert_eq!(depth(&h), before + 1 + k, "{name}");
        let d = page(&mut h);
        assert_eq!(fill_on(&d, &a).expect(name).1, mask);
    }
    let at = control(&h, "Hatch").center();
    click(&mut h, at);
    let d = page(&mut h);
    assert!(fill_on(&d, &a).is_none(), "lines, not an area");
    // An outline, and its weight.
    let tick = h
        .query_all_by_role(Role::CheckBox)
        .map(|n| n.rect())
        .find(|r| {
            r.contains(control(&h, "Outline").center()) || {
                let label = h.query_all_by_label("Outline").map(|n| n.rect());
                label.into_iter().any(|l| r.intersects(l))
            }
        })
        .expect("the Outline tick");
    click(&mut h, tick.center());
    assert_eq!(regions(&h, &p)[0].2, Some(PaperPen::default()));
    assert_eq!(depth(&h), before + 4);
    let d = page(&mut h);
    assert!(
        d.items.iter().any(
            |i| matches!(&i.prim, Prim::Polyline { points, closed: true } if points.len() == 4)
        )
    );
    // Its weight, too: the page has it.
    let label = control(&h, "Weight");
    let weights: Vec<egui::Rect> = h
        .query_all_by_role(Role::ComboBox)
        .map(|n| n.rect())
        .filter(|r| r.top() > tick.bottom() && r.left() > label.left())
        .collect();
    click(&mut h, weights[0].center());
    h.get_by_label("0.70 mm").click();
    h.run();
    h.run();
    assert_eq!(depth(&h), before + 5);
    let d = page(&mut h);
    assert!(d.items.iter().any(|i| (i.pen.width - 0.7).abs() < 1e-9
        && matches!(&i.prim, Prim::Polyline { closed: true, .. })));
    // Both: they change together, and each hatch starts where it did.
    pick(&mut h, &ids[..2]);
    let before = depth(&h);
    let origins = |h: &Harness<'_, DriftApp>| -> Vec<f64> {
        regions(h, &p)
            .iter()
            .map(|(_, f, _)| match &f.kind {
                FillKind::Hatch(h) => h.origin.x,
                _ => f64::NAN,
            })
            .collect()
    };
    let was = origins(&h);
    assert_eq!(was[1], 2.0);
    let label = control(&h, "Angle");
    let field = h
        .query_all_by_role(Role::SpinButton)
        .map(|n| n.rect())
        .find(|r| (r.center().y - label.center().y).abs() < 8.0)
        .expect("the angle");
    click(&mut h, field.center());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    for c in "30".chars() {
        h.event(Event::Text(c.into()));
        h.run();
    }
    h.key_press(Key::Enter);
    h.run();
    h.run();
    for (_, f, _) in regions(&h, &p) {
        assert!(
            matches!(&f.kind, FillKind::Hatch(h) if h.angle == 30.0),
            "{f:?}"
        );
    }
    assert_eq!(origins(&h), was);
    assert_eq!(depth(&h), before + 1, "typed: one step");
    // With a line: no drafting style, which neither has.
    pick(&mut h, &[ids[0], ids[2]]);
    assert!(h.query_by_label("2 sheet annotations").is_some());
    assert!(h.query_by_label("Drafting style").is_none());
    assert!(h.query_by_label("Bring to front").is_some());
    assert!(matches!(
        annotation(&h, &p, ids[2]),
        SheetAnnotation::Line { .. }
    ));
}

#[test]
fn a_real_size_pattern_reads_at_the_drawing_scale() {
    use crate::app::fill_ui::{rescale_on_paper, style_on_paper};
    let Some((mut h, p)) = on_sheet(|p| {
        let mut style = p.ed.doc.draft_style();
        style.scale = 50.0;
        p.ed.doc.set_draft_style(style);
    }) else {
        return;
    };
    let brick = FillStyle {
        kind: FillKind::Hatch(Hatch {
            model: true,
            origin: V(3.0, 4.0),
            ..Hatch::new("BRICK-RUNNING")
        }),
        ..FillStyle::default()
    };
    h.state_mut().drawing.editor.prefs.fill_style = brick.clone();
    h.key_press(Key::H);
    h.run();
    drag_paper(&mut h, V(20.0, 20.0), V(60.0, 60.0), false);
    let made = regions(&h, &p)[0].1.clone();
    let FillKind::Hatch(hatch) = &made.kind else {
        panic!("{made:?}");
    };
    assert_eq!((hatch.scale, hatch.model), (1.0 / 50.0, false));
    assert_eq!(hatch.origin, DVec2::ZERO, "from the paper's corner");
    // The tool's own setting stays.
    assert_eq!(h.state().drawing.editor.prefs.fill_style, brick);
    // Its courses are where a real one's are at 1:50.
    let patterns = &h.state().hatch_patterns;
    let course = patterns.get("BRICK-RUNNING").unwrap().min_spacing() / 50.0;
    let d = page(&mut h);
    let mut level: Vec<f64> = d
        .items
        .iter()
        .filter_map(|i| match i.prim {
            Prim::Line(a, b) if (a.y - b.y).abs() < 1e-9 && a.x < 61.0 && a.y < 61.0 => Some(a.y),
            _ => None,
        })
        .collect();
    level.sort_by(f64::total_cmp);
    level.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    assert!(level.len() > 5, "{level:?}");
    for w in level.windows(2) {
        assert!((w[1] - w[0] - course).abs() < 1e-6, "{level:?} {course}");
    }
    // Another pattern picked after it is at its own size on paper, and brick again as before.
    let patterns = &h.state().hatch_patterns;
    let with = |name: &str, was: &FillStyle| {
        let mut now = was.clone();
        if let FillKind::Hatch(h) = &mut now.kind {
            h.pattern = name.into();
        }
        rescale_on_paper(was, &mut now, patterns, 50.0);
        now
    };
    let scale = |s: &FillStyle| match &s.kind {
        FillKind::Hatch(h) => h.scale,
        _ => f64::NAN,
    };
    let lines = with("ANSI31", &made);
    assert!((scale(&lines) - 1.0).abs() < 1e-12);
    assert!((scale(&with("BRICK-RUNNING", &lines)) - 0.02).abs() < 1e-12);
    // One at paper size is as it is.
    assert_eq!(scale(&style_on_paper(&FillStyle::default(), 50.0)), 1.0);
}

#[test]
fn a_slow_click_with_fill_is_its_first_corner() {
    let Some((mut h, p)) = on_sheet(|_| {}) else {
        return;
    };
    // (egui takes a press held this long for a drag, though it hasn't moved.)
    h.ctx
        .options_mut(|o| o.input_options.max_click_duration = 0.1);
    h.key_press(Key::H);
    h.run();
    let at = on_paper(&h, V(20.0, 20.0));
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    for _ in 0..4 {
        h.run();
    }
    h.hover_at(at + egui::vec2(1.0, 1.0));
    h.run();
    button(&h, at + egui::vec2(1.0, 1.0), false);
    h.run();
    assert!(regions(&h, &p).is_empty(), "no sliver");
    let draft = h.state().drawing.view.paper_draw.clone().unwrap();
    assert_eq!((draft.points.len(), draft.boxed), (1, None));
}

#[test]
fn a_fill_is_squared_finished_and_reshaped_as_a_line_is() {
    let Some((mut h, p)) = on_sheet(|_| {}) else {
        return;
    };
    h.key_press(Key::H);
    h.run();
    for c in [V(20.0, 20.0), V(60.0, 20.0), V(60.0, 50.0)] {
        click_paper(&mut h, c);
    }
    // A right-click finishes it.
    let at = on_paper(&h, V(40.0, 70.0));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
    let all = regions(&h, &p);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].0.grips().len(), 3);
    // Its corner dragged by the grip, one step.
    h.key_press(Key::Escape);
    h.run();
    let before = depth(&h);
    drag_paper(&mut h, V(60.0, 50.0), V(60.0, 80.0), false);
    let corners = regions(&h, &p)[0].0.grips();
    assert!(corners[2].distance(V(60.0, 80.0)) < 0.5, "{corners:?}");
    assert_eq!(depth(&h), before + 1);
    let label = h.state().drawing.editor.history.undo_label();
    assert_eq!(label, Some("Edit sheet fill"));
}

#[test]
fn arrange_waits_while_a_sheet_note_is_typed() {
    let mut line = None;
    let Some((mut h, p)) = on_sheet(|p| {
        let shape = PaperShape::line(V(20.0, 20.0), V(60.0, 20.0));
        line = Some(put(p, SheetAnnotation::line(shape, PaperPen::default())));
    }) else {
        return;
    };
    let before = depth(&h);
    h.key_press(Key::N);
    h.run();
    click_paper(&mut h, V(40.0, 40.0));
    h.run();
    assert!(h.state().typing_sheet_note());
    arrange_key(&mut h, Key::OpenBracket, false);
    h.key_press(Key::Escape);
    h.run();
    h.run();
    // Left empty, the note is gone with its step, and nothing was arranged.
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    assert_eq!(
        sheet.annotations.keys().copied().collect::<Vec<_>>(),
        [line.unwrap()]
    );
    assert!(sheet.order.is_empty());
    assert_eq!(depth(&h), before);
}
