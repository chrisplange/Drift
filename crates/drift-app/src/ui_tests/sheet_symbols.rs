//! Symbols on a sheet's paper: a north arrow, a scale bar that reads a view, a break line and
//! a block of the drawing.

use drift_core::{
    Appearance, BlockId, BlockItem, Fill, FillKind, LineKind, PaperSymbol, Rgb, Shape,
    SheetAnnotation, SheetAnnotationId,
};
use drift_draft::page::{Drawing, Prim};

use super::*;
use crate::app::sheet_draw::{ON_THE_SHEET, PaperTool};
use crate::commands::Command;
use crate::sheet_notes::tests::{Plan, plan};
use crate::sheet_symbols::SymbolPick;

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet: a 1:10 view whose frame is from (100, 100) to
/// (300, 200) on the paper, with what `add` put in it.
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

fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let d = (p - app.drawing.view.preview.center) * f64::from(app.drawing.view.preview.zoom);
    rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

fn click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    h.hover_at(at);
    // (Clear of any click before, so it isn't taken for a double-click.)
    for _ in 0..4 {
        h.step();
    }
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
}

fn drag_paper(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2) {
    let (from, to) = (on_paper(h, from), on_paper(h, to));
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    button(h, to, false);
    h.run();
}

fn symbols(
    h: &Harness<'_, DriftApp>,
    p: &Plan,
) -> Vec<(SheetAnnotationId, PaperSymbol, DVec2, f64)> {
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    sheet
        .annotations
        .iter()
        .filter_map(|(id, a)| match a {
            SheetAnnotation::Symbol { what, at, angle } => Some((*id, *what, *at, *angle)),
            _ => None,
        })
        .collect()
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn page(h: &mut Harness<'_, DriftApp>) -> Drawing {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    d.clone()
}

/// The words of the sheet's own annotations on the page.
fn words(d: &Drawing) -> Vec<String> {
    crate::sheet_notes::tests::texts(d)
        .into_iter()
        .map(|(t, ..)| t)
        .collect()
}

fn put(p: &mut Plan, what: PaperSymbol, at: DVec2) -> SheetAnnotationId {
    let a = SheetAnnotation::Symbol {
        what,
        at,
        angle: 0.0,
    };
    p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap()
}

/// A 10 mm square, filled red, its base point at its lower left.
fn square(p: &mut Plan) -> BlockId {
    let c = [V(0.0, 0.0), V(10.0, 0.0), V(10.0, 10.0), V(0.0, 10.0)];
    let items = (0..4)
        .map(|k| BlockItem {
            shape: Shape::Line {
                a: c[k],
                b: c[(k + 1) % 4],
            },
            style: LineKind::Solid,
            appearance: Appearance::default(),
            under: false,
            hidden: false,
        })
        .collect();
    let mut fill = Fill::new(Vec::new(), V(5.0, 5.0), FillKind::Solid);
    fill.color = Some(Rgb([200, 0, 0]));
    fill.opacity = 1.0;
    p.ed.doc.add_block(drift_core::Block {
        name: "Square".into(),
        items,
        // (A second with no colour of its own.)
        fills: vec![
            fill.clone(),
            Fill {
                color: None,
                ..fill
            },
        ],
        ..Default::default()
    })
}

#[test]
fn a_scale_bar_follows_its_views_scale() {
    let Some((mut h, p)) = on_sheet(|_| {}) else {
        return;
    };
    // From the rail's Symbol button, beside the view.
    h.get_by_label("Symbol").click();
    h.run();
    h.get_by_label("Scale bar").click();
    h.run();
    assert_eq!(
        h.state().paper_tool(),
        Some(PaperTool::Symbol(SymbolPick::ScaleBar))
    );
    click_paper(&mut h, V(110.0, 80.0));
    let all = symbols(&h, &p);
    let [(id, PaperSymbol::ScaleBar { port, length }, at, _)] = all[..] else {
        panic!("{all:?}");
    };
    assert_eq!((port, length), (p.port, 60.0));
    assert!(at.distance(V(110.0, 80.0)) < 0.5, "{at}");
    // 60 mm at 1:10 is 600 mm: 200 a division.
    let d = page(&mut h);
    assert_eq!(words(&d), ["0", "200", "400", "600 mm"]);
    save_png("drift_ui_sheet_scale_bar.png", &mut h);
    let before = symbols(&h, &p);
    let ed = &mut h.state_mut().drawing.editor;
    let mut view = ed.doc.view(p.view).unwrap().clone();
    view.scale = 20.0;
    ed.doc.begin();
    ed.doc.set_view(p.view, view);
    ed.commit("Scale");
    let d = page(&mut h);
    // 1200 mm now, by 200 (a mark that would touch the next is left off).
    let now = words(&d);
    assert_eq!(now[..2], ["0", "200"]);
    assert_eq!(now.last().unwrap(), "1200 mm");
    assert_eq!(symbols(&h, &p), before, "itself as it was");
    let _ = id;
}

#[test]
fn a_block_placed_as_a_symbol_prints_at_paper_size() {
    let mut ids = Vec::new();
    let Some((mut h, _)) = on_sheet(|p| {
        let block = square(p);
        for (scale, x) in [(1.0, 20.0), (2.0, 40.0)] {
            ids.push(put(p, PaperSymbol::Block { block, scale }, V(x, 20.0)));
        }
        // The first layer hidden, and with a fill colour: nothing to a symbol.
        let first = drift_core::LayerId::DEFAULT;
        let mut layer = p.ed.doc.layer(first).unwrap().clone();
        layer.visible = false;
        layer.fill_color = Some(Rgb([0, 200, 0]));
        p.ed.doc.set_layer(first, layer);
    }) else {
        return;
    };
    let d = page(&mut h);
    let line = |a: DVec2, b: DVec2| {
        d.items.iter().any(|i| {
            matches!(i.prim, Prim::Line(p, q)
                if p.distance(a) < 1e-9 && q.distance(b) < 1e-9)
        })
    };
    assert!(line(V(20.0, 20.0), V(30.0, 20.0)), "10 mm at scale 1");
    assert!(line(V(40.0, 20.0), V(60.0, 20.0)), "20 mm at scale 2");
    let fills: Vec<_> = d
        .items
        .iter()
        .filter(|i| i.layer == "ANNOTATIONS" && matches!(i.prim, Prim::Fill { .. }))
        .map(|i| i.pen.color)
        .collect();
    let (red, grey) = (Rgb([200, 0, 0]), crate::output::DEFAULT_FILL);
    assert_eq!(fills, [red, grey, red, grey], "never the layer's green");
    assert!(
        !d.items
            .iter()
            .any(|i| matches!(i.prim, Prim::Insert { .. }))
    );
    // Picked by its lines, not its middle, so what is under it can be.
    click_paper(&mut h, V(50.0, 30.0));
    assert!(h.state().picked_sheet_annotations().is_empty());
    click_paper(&mut h, V(50.0, 20.0));
    assert_eq!(h.state().picked_sheet_annotations(), [ids[1]].into());
    save_png("drift_ui_sheet_block_symbol.png", &mut h);
}

#[test]
fn placing_a_symbol_keeps_to_the_sheets_rules() {
    let mut block = None;
    let Some((mut h, p)) = on_sheet(|p| block = Some(square(p))) else {
        return;
    };
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, Command::SheetSymbol(SymbolPick::NorthArrow));
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    let said: Option<String> = h.ctx.data(|d| d.get_temp(crate::overlay::toast_text_id()));
    assert_eq!(said.as_deref(), Some(ON_THE_SHEET));
    let hint = |h: &Harness<'_, DriftApp>| h.state().sheet_step_hint().unwrap_or_default();
    assert_eq!(
        hint(&h),
        "North arrow: click where it goes · Esc for Select"
    );
    let before = depth(&h);
    for (k, at) in [V(40.0, 40.0), V(60.0, 40.0)].into_iter().enumerate() {
        click_paper(&mut h, at);
        assert_eq!(symbols(&h, &p).len(), k + 1);
        assert_eq!(depth(&h), before + k + 1);
        assert!(h.state().paper_tool().is_some(), "kept in hand");
    }
    // A double-click on a view: one, and the view isn't entered.
    let at = on_paper(&h, V(200.0, 175.0));
    super::sheet_annotations::double_click(&mut h, at);
    h.run();
    assert!(!h.state().in_view());
    assert_eq!(symbols(&h, &p).len(), 3);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().paper_tool(), None);
    // A break line: two clicks.
    h.state_mut()
        .run_command(&ctx, Command::SheetSymbol(SymbolPick::BreakLine));
    h.run();
    click_paper(&mut h, V(40.0, 240.0));
    assert_eq!(
        hint(&h),
        "Click where it ends · Shift: 45° steps · Esc cancels"
    );
    assert_eq!(symbols(&h, &p).len(), 3);
    click_paper(&mut h, V(40.0, 270.0));
    let all = symbols(&h, &p);
    let (_, PaperSymbol::BreakLine { length }, _, angle) = all[3] else {
        panic!("{all:?}");
    };
    assert!((length - 30.0).abs() < 0.5 && (angle - 90.0).abs() < 1.0);
    h.key_press(Key::Escape);
    h.run();
    // A block clicked in the Blocks panel goes on the paper; undone away while in hand, its
    // tool is put down.
    let block = block.unwrap();
    h.state_mut().start_placing_type(block, 0);
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().drawing.editor.place_block, None);
    click_paper(&mut h, V(340.0, 40.0));
    let all = symbols(&h, &p);
    assert!(
        matches!(all[4].1, PaperSymbol::Block { block: b, scale } if b == block && scale == 1.0)
    );
    assert_eq!(h.state().drawing.editor.doc.instances().count(), 0);
    assert!(h.state().paper_tool().is_some());
    let ed = &mut h.state_mut().drawing.editor;
    ed.delete_block(block).unwrap();
    h.run();
    assert_eq!(h.state().paper_tool(), None);
    assert_eq!(symbols(&h, &p).len(), 4, "its symbol with it");
}

#[test]
fn a_scale_bar_needs_a_view() {
    let Some((mut h, p)) = on_sheet(|_| {}) else {
        return;
    };
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, Command::SheetSymbol(SymbolPick::ScaleBar));
    h.run();
    assert_eq!(h.state().paper_tool(), None);
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("Place a view first"));
}

#[test]
fn a_symbols_grip_turns_and_sizes_it() {
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        let block = square(p);
        ids.push(put(
            p,
            PaperSymbol::NorthArrow { size: 20.0 },
            V(50.0, 50.0),
        ));
        ids.push(put(
            p,
            PaperSymbol::BreakLine { length: 40.0 },
            V(20.0, 240.0),
        ));
        ids.push(put(
            p,
            PaperSymbol::Block { block, scale: 1.0 },
            V(330.0, 30.0),
        ));
    }) else {
        return;
    };
    let mut grip = |k: usize, from: DVec2, to: DVec2| {
        h.state_mut().pick_sheet_annotations([ids[k]].into());
        h.run();
        let before = depth(&h);
        drag_paper(&mut h, from, to);
        assert_eq!(depth(&h), before + 1, "one step");
        let label = h.state().drawing.editor.history.undo_label();
        assert_eq!(label, Some("Edit sheet symbol"));
        symbols(&h, &p)[k]
    };
    // The arrow by its top: to the right, and longer.
    let (_, what, at, angle) = grip(0, V(50.0, 60.0), V(70.0, 50.0));
    assert!(matches!(what, PaperSymbol::NorthArrow { size } if (size - 40.0).abs() < 1.0));
    assert_eq!(at, V(50.0, 50.0), "about its middle");
    assert!((angle + 90.0).abs() < 1.5, "{angle}");
    // The break line by its start: its end stays.
    let (_, what, at, angle) = grip(1, V(20.0, 240.0), V(60.0, 220.0));
    let PaperSymbol::BreakLine { length } = what else {
        panic!("{what:?}");
    };
    let end = at + drift_core::blocks::exact_rotor(angle) * length;
    assert!(end.distance(V(60.0, 240.0)) < 1e-6, "{end}");
    assert!((length - 20.0).abs() < 0.5);
    // The block by its far corner: twice as big, about its base point.
    let (_, what, at, angle) = grip(2, V(340.0, 40.0), V(350.0, 50.0));
    assert!(matches!(what, PaperSymbol::Block { scale, .. } if (scale - 2.0).abs() < 0.05));
    assert_eq!(at, V(330.0, 30.0));
    assert!(angle.abs() < 1.5);
}

#[test]
fn a_symbol_is_picked_moved_copied_and_deleted_with_notes() {
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        ids.push(put(
            p,
            PaperSymbol::NorthArrow { size: 20.0 },
            V(50.0, 50.0),
        ));
        let note = SheetAnnotation::note("NOTE", V(50.0, 80.0));
        ids.push(p.ed.doc.add_sheet_annotation(p.sheet, note).unwrap());
    }) else {
        return;
    };
    // Anywhere in its box.
    click_paper(&mut h, V(43.0, 57.0));
    assert_eq!(h.state().picked_sheet_annotations(), [ids[0]].into());
    drag_paper(&mut h, V(45.0, 50.0), V(65.0, 45.0));
    let at = symbols(&h, &p)[0].2;
    assert!(at.distance(V(70.0, 45.0)) < 0.5, "{at}");
    let label = h.state().drawing.editor.history.undo_label();
    assert_eq!(label, Some("Move sheet symbol"));
    h.state_mut()
        .pick_sheet_annotations(ids.iter().copied().collect());
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().copy_on_sheet(&ctx, false);
    h.state_mut().paste_on_sheet(&ctx, None, true);
    h.run();
    let sheet = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheet(p.sheet).unwrap().annotations.len()
    };
    assert_eq!(sheet(&h), 4);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(sheet(&h), 2);
}

#[test]
fn a_scale_bar_moves_with_its_view() {
    let Some((mut h, p)) = on_sheet(|p| {
        let bar = PaperSymbol::ScaleBar {
            port: p.port,
            length: 60.0,
        };
        put(p, bar, V(120.0, 80.0));
    }) else {
        return;
    };
    let frame = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheet(p.sheet).unwrap().viewports[0].at
    };
    let (view, bar) = (frame(&h), symbols(&h, &p)[0].2);
    drag_paper(&mut h, V(200.0, 175.0), V(220.0, 185.0));
    let by = frame(&h) - view;
    assert!(by.length() > 5.0);
    assert!((symbols(&h, &p)[0].2 - bar - by).length() < 1e-9);
}

#[test]
fn deleting_a_block_with_a_symbol_asks_first() {
    let mut block = None;
    let Some((mut h, p)) = on_sheet(|p| {
        let b = square(p);
        put(
            p,
            PaperSymbol::Block {
                block: b,
                scale: 1.0,
            },
            V(20.0, 20.0),
        );
        block = Some(b);
    }) else {
        return;
    };
    // Purge leaves it: it is in use.
    h.state_mut().purge_blocks(0.0);
    assert_eq!(symbols(&h, &p).len(), 1);
    h.state_mut().request_delete_block(block.unwrap(), 0.0);
    h.run();
    assert!(
        h.query_by_label("Its symbol on a sheet goes with it.")
            .is_some()
    );
    assert_eq!(symbols(&h, &p).len(), 1, "asked, not done");
    h.get_by_label("Delete block").click();
    h.run();
    assert!(symbols(&h, &p).is_empty());
    h.state_mut().undo();
    h.run();
    assert_eq!(symbols(&h, &p).len(), 1, "undo brings both back");
}

#[test]
fn a_symbol_is_sized_and_turned_in_the_inspector() {
    use egui::accesskit::Role;
    let Some((mut h, p)) = on_sheet(|p| {
        put(p, PaperSymbol::NorthArrow { size: 20.0 }, V(50.0, 50.0));
    }) else {
        return;
    };
    let id = symbols(&h, &p)[0].0;
    h.state_mut().pick_sheet_annotations([id].into());
    h.run();
    h.run();
    assert!(h.query_by_label("Drafting style").is_none());
    let before = depth(&h);
    for (row, text) in [("Size", "30"), ("Angle", "15")] {
        let label = h.get_by_label(row).rect();
        let field = h
            .query_all_by_role(Role::SpinButton)
            .map(|n| n.rect())
            .find(|r| (r.center().y - label.center().y).abs() < 8.0)
            .expect(row);
        h.hover_at(field.center());
        h.run();
        for pressed in [true, false] {
            button(&h, field.center(), pressed);
            h.run();
        }
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        for c in text.chars() {
            h.event(Event::Text(c.into()));
            h.run();
        }
        h.key_press(Key::Enter);
        h.run();
        h.run();
    }
    let (_, what, _, angle) = symbols(&h, &p)[0];
    assert_eq!(what, PaperSymbol::NorthArrow { size: 30.0 });
    assert_eq!(angle, 15.0);
    assert_eq!(depth(&h), before + 2, "a step for each field");
}

#[test]
fn a_scale_bar_is_pointed_at_a_view_that_has_no_id_yet() {
    let mut other = None;
    let Some((mut h, p)) = on_sheet(|p| {
        // A second view, at 1:5, as an older drawing has one: no id, no number.
        let mut view = p.ed.doc.view(p.view).unwrap().clone();
        view.name = "Detail".into();
        view.scale = 5.0;
        view.size = V(200.0, 200.0);
        let id = p.ed.doc.add_view(view);
        other = Some(id);
        let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let mut port = drift_core::Viewport::new(id, V(360.0, 250.0));
        port.id = None;
        s.viewports.push(port);
        for port in &mut s.viewports {
            port.number = None;
        }
        // (Put in as a file is read, which gives neither.)
        p.ed.doc.insert_sheet(p.sheet, s);
        let bar = PaperSymbol::ScaleBar {
            port: p.port,
            length: 60.0,
        };
        put(p, bar, V(120.0, 80.0));
    }) else {
        return;
    };
    let ports = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let s = doc.sheet(p.sheet).unwrap();
        s.viewports.iter().map(|v| v.id).collect::<Vec<_>>()
    };
    assert_eq!(ports(&h), [Some(p.port), None]);
    let id = symbols(&h, &p)[0].0;
    h.state_mut().pick_sheet_annotations([id].into());
    h.run();
    h.run();
    let before = depth(&h);
    let canvas = h.state().drawing.view.canvas_rect.right();
    h.query_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.rect().left() > canvas)
        .expect("the View menu")
        .click();
    h.run();
    h.get_by_label("2 · Detail").click();
    h.run();
    h.run();
    assert_eq!(depth(&h), before + 1, "one step");
    let new = ports(&h)[1].expect("an id now");
    let (_, what, ..) = symbols(&h, &p)[0];
    assert!(matches!(what, PaperSymbol::ScaleBar { port, .. } if port == new));
    assert_eq!(words(&page(&mut h)).last().unwrap(), "300 mm");
    h.state_mut().undo();
    h.run();
    assert_eq!(ports(&h), [Some(p.port), None]);
}

#[test]
fn a_block_of_fills_alone_is_picked_and_sized_by_what_prints() {
    let mut id = None;
    let Some((mut h, _)) = on_sheet(|p| {
        let block = square(p);
        let mut b = p.ed.doc.block(block).unwrap().clone();
        for item in &mut b.items {
            item.appearance.line_type = Some(drift_core::LineType::None);
        }
        // A long construction line, which doesn't print, counts for nothing.
        b.items.push(BlockItem {
            shape: Shape::Line {
                a: V(0.0, 0.0),
                b: V(5000.0, 0.0),
            },
            style: LineKind::Construction,
            appearance: Appearance::default(),
            under: false,
            hidden: false,
        });
        p.ed.doc.set_block(block, b);
        let side = crate::sheet_symbols::block_side(&p.ed.doc, block);
        assert_eq!(side, Some(10.0));
        id = Some(put(
            p,
            PaperSymbol::Block { block, scale: 2.0 },
            V(20.0, 20.0),
        ));
    }) else {
        return;
    };
    click_paper(&mut h, V(30.0, 20.0));
    assert_eq!(h.state().picked_sheet_annotations(), [id.unwrap()].into());
}
