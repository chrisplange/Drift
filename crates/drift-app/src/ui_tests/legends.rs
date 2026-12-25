//! Legends on sheets: placing one, what it draws, its words, its order, and the rows it leaves out.

use drift_core::{
    Bounds, Fill, FillKind, Hatch, Layer, LayerId, LineType, PaperTable, Rgb, SheetAnnotation,
    SheetAnnotationId, Shows, TableSource,
};
use drift_draft::page::{Drawing, Prim};
use drift_draft::sheet::SheetField;
use egui_kittest::kittest::Queryable;

use super::sheet_annotations::{TALL, double_click};
use super::sheet_tables::{depth, on_paper, undo};
use super::sheets_panel::right_click;
use super::*;
use crate::app::sheet_draw::PaperTool;
use crate::commands::Command;
use crate::sheet_notes::tests::{Plan, plan};
use crate::sheet_tables;

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// A square of 200 mm of the plan from `at`, filled with `kind`, on a layer of its own.
fn filled(p: &mut Plan, at: DVec2, kind: FillKind, name: &str) -> LayerId {
    let doc = &mut p.ed.doc;
    let layer = doc.add_layer(Layer::new(name));
    let c = [V(0.0, 0.0), V(200.0, 0.0), V(200.0, 200.0), V(0.0, 200.0)];
    let c = c.map(|q| doc.add_point(at + q));
    let sides = (0..4).map(|k| doc.add_line(c[k], c[(k + 1) % 4]).unwrap());
    let sides: Vec<_> = sides.collect();
    let mut f = Fill::new(sides, at + 20.0, kind);
    let id = doc.add_fill(f.clone());
    (f.layer, f.order) = (layer, doc.fill(id).unwrap().order);
    doc.set_fill(id, f);
    layer
}

/// The plan with a hatch and a solid in its view, and a legend of them.
fn hatched(p: &mut Plan) -> SheetAnnotationId {
    filled(
        p,
        V(0.0, 100.0),
        FillKind::Hatch(Hatch::new("ANSI31")),
        "Brick",
    );
    filled(p, V(400.0, 100.0), FillKind::Solid, "Tint");
    put(p, TableSource::Patterns)
}

fn put(p: &mut Plan, source: TableSource) -> SheetAnnotationId {
    let a = SheetAnnotation::Table(PaperTable::new(source, V(30.0, 285.0)));
    p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap()
}

/// The app showing the plan's sheet, with room for all of the Inspector.
fn on_sheet(p: &Plan) -> Option<Harness<'static, DriftApp>> {
    let mut h = harness_sized(1280.0, TALL)?;
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    Some(h)
}

fn table(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> PaperTable {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Table(t)) => t.clone(),
        other => panic!("a table: {other:?}"),
    }
}

/// The cell `(row, column)` of the table as it is drawn.
fn cell(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId, at: (usize, usize)) -> Bounds {
    let t = table(h, p, id);
    let doc = &h.state().drawing.editor.doc;
    let on = crate::sheet_notes::SheetFields::at(doc, doc.sheet(p.sheet).unwrap(), p.sheet)
        .with_facts(h.state().drawing.view.facts.clone());
    sheet_tables::boxes(&on, &t).cells[at.0][at.1]
}

fn page(h: &mut Harness<'_, DriftApp>) -> Drawing {
    h.run();
    h.run();
    h.state()
        .drawing
        .preview_cache
        .as_ref()
        .expect("a page")
        .2
        .clone()
}

fn words(h: &mut Harness<'_, DriftApp>) -> Vec<String> {
    let texts = crate::sheet_notes::tests::texts(&page(h)).into_iter();
    texts.map(|t| t.0).collect()
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
}

fn pick(h: &mut Harness<'_, DriftApp>, id: SheetAnnotationId) {
    h.state_mut().pick_sheet_annotations([id].into());
    h.run();
    h.run();
}

/// The lines of `d` with both ends in `b`.
fn lines_in(d: &Drawing, b: Bounds) -> Vec<(drift_draft::page::Pen, DVec2, DVec2)> {
    let has = |p: DVec2| p.cmpge(b.min - 1e-6).all() && p.cmple(b.max + 1e-6).all();
    let lines = d.items.iter().filter_map(|i| match i.prim {
        Prim::Line(a, z) if has(a) && has(z) => Some((i.pen, a, z)),
        _ => None,
    });
    lines.collect()
}

fn inside(b: Bounds) -> Bounds {
    Bounds {
        min: b.min + 0.5,
        max: b.max - 0.5,
    }
}

#[test]
fn a_swatch_cell_draws_its_hatch_inside_its_box() {
    let mut p = plan();
    let id = hatched(&mut p);
    let Some(mut h) = on_sheet(&p) else { return };
    let d = page(&mut h);
    let own = inside(cell(&h, &p, id, (0, 0)));
    let hatch = lines_in(&d, own);
    assert!(hatch.len() >= 3, "{} lines", hatch.len());
    for (_, a, z) in &hatch {
        let slope = (z.y - a.y) / (z.x - a.x);
        assert!((slope - 1.0).abs() < 1e-6, "ANSI31 is at 45 degrees");
    }
    // None reaches into the cell beside it.
    let strays = d.items.iter().filter(|i| match i.prim {
        Prim::Line(a, z) => {
            let sloped = (a.x - z.x).abs() > 1e-6 && (a.y - z.y).abs() > 1e-6;
            let cells = Bounds {
                min: own.min - V(20.0, 0.0),
                max: own.max + V(60.0, 0.0),
            };
            let near = |p: DVec2| p.cmpge(cells.min).all() && p.cmple(cells.max).all();
            sloped && (near(a) || near(z)) && !(near(a) && near(z))
        }
        _ => false,
    });
    assert_eq!(strays.count(), 0);
    let solid = inside(cell(&h, &p, id, (1, 0)));
    assert!(d.items.iter().any(|i| match &i.prim {
        Prim::Fill {
            rings, mask: false, ..
        } => {
            let mut points = rings.iter().flatten();
            points.all(|q| q.cmpge(solid.min).all() && q.cmple(solid.max).all())
        }
        _ => false,
    }));
    assert!(
        !d.items
            .iter()
            .any(|i| matches!(i.prim, Prim::Hatch(_) | Prim::Insert { .. }))
    );
    save_png("drift_ui_legend.png", &mut h);
}

#[test]
fn hiding_a_layer_in_the_view_drops_its_row_from_the_legend() {
    let mut p = plan();
    hatched(&mut p);
    let tint = p.ed.doc.layers().find(|(_, l)| l.name == "Tint").unwrap().0;
    let Some(mut h) = on_sheet(&p) else { return };
    assert!(words(&mut h).iter().any(|w| w == "Solid"));
    let ed = &mut h.state_mut().drawing.editor;
    let mut v = ed.doc.view(p.view).unwrap().clone();
    v.hidden_layers.insert(tint);
    ed.doc.begin();
    ed.doc.set_view(p.view, v);
    ed.commit("Hide layer");
    assert!(!words(&mut h).iter().any(|w| w == "Solid"));
    undo(&mut h);
    assert!(words(&mut h).iter().any(|w| w == "Solid"));
}

#[test]
fn a_description_typed_on_one_sheet_is_said_on_the_others() {
    let mut p = plan();
    let id = hatched(&mut p);
    let mut there = PaperTable::new(TableSource::Patterns, V(30.0, 280.0));
    there.shows = Shows::Sheets;
    p.ed.doc
        .add_sheet_annotation(p.other, SheetAnnotation::Table(there))
        .unwrap();
    let Some(mut h) = on_sheet(&p) else { return };
    let from = depth(&h);
    let at = on_paper(&h, cell(&h, &p, id, (0, 1)).center());
    double_click(&mut h, at);
    let edit = h
        .state()
        .drawing
        .view
        .field_edit
        .as_ref()
        .map(|e| (e.field, e.text.clone()));
    let (field, text) = edit.expect("typing");
    assert_eq!(field, SheetField::LegendText(id, 0));
    assert!(!text.is_empty(), "it starts as what is there");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    for t in ["Bri", "ck {name}"] {
        h.event(Event::Text(t.into()));
        h.run();
    }
    h.key_press(Key::Tab);
    h.run();
    let field = h.state().drawing.view.field_edit.as_ref().map(|e| e.field);
    assert_eq!(field, Some(SheetField::LegendText(id, 1)), "Tab goes on");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(
        depth(&h),
        from + 1,
        "one step, and none for the one left as it was"
    );
    assert!(words(&mut h).iter().any(|w| w == "Brick A-101"));
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    assert!(words(&mut h).iter().any(|w| w == "Brick A-102"));
    undo(&mut h);
    assert!(h.state().drawing.editor.doc.all_legend_words().is_empty());
}

#[test]
fn a_row_is_hidden_and_shown_again_from_its_menu() {
    let mut p = plan();
    let id = hatched(&mut p);
    let Some(mut h) = on_sheet(&p) else { return };
    pick(&mut h, id);
    let from = depth(&h);
    let at = on_paper(&h, cell(&h, &p, id, (1, 0)).center());
    right_click(&mut h, at);
    h.get_by_label("Hide row").click();
    h.run();
    h.run();
    assert!(!words(&mut h).iter().any(|w| w == "Solid"));
    assert_eq!(depth(&h), from + 1);
    let at = on_paper(&h, cell(&h, &p, id, (0, 0)).center());
    right_click(&mut h, at);
    h.get_by_label("Show all rows").click();
    h.run();
    h.run();
    assert!(words(&mut h).iter().any(|w| w == "Solid"));
    assert_eq!(depth(&h), from + 2);
}

#[test]
fn the_inspector_says_hides_and_reorders_a_legends_rows() {
    let mut p = plan();
    let id = hatched(&mut p);
    let Some(mut h) = on_sheet(&p) else { return };
    pick(&mut h, id);
    let from = depth(&h);
    // Typed there: one step for the run.
    let at = h.get_by_label("What legends say of Solid").rect().center();
    click(&mut h, at);
    for t in ["New ", "wall"] {
        h.event(Event::Text(t.into()));
        h.run();
    }
    assert!(words(&mut h).iter().any(|w| w == "New wall"));
    assert_eq!(depth(&h), from + 1);
    save_png("drift_ui_legend_inspector.png", &mut h);
    // Dragged above the other.
    let grip = |h: &Harness<'_, DriftApp>, says: &str| {
        h.get_by_label(&format!("Drag {says} to reorder"))
            .rect()
            .center()
    };
    let first = h
        .state()
        .drawing
        .view
        .facts
        .legend(TableSource::Patterns, Shows::Sheet)[0]
        .says
        .clone();
    let (a, b) = (grip(&h, "Solid"), grip(&h, &first));
    h.hover_at(a);
    h.run();
    button(&h, a, true);
    h.run();
    for k in 1..=4 {
        h.hover_at(a + (b + egui::vec2(0.0, -12.0) - a) * (k as f32 / 4.0));
        h.run();
    }
    button(&h, b + egui::vec2(0.0, -12.0), false);
    h.run();
    h.run();
    let said = words(&mut h);
    let at = |w: &str| {
        let start: String = w.chars().take(12).collect();
        said.iter()
            .position(|s| s.starts_with(&start))
            .unwrap_or_else(|| panic!("{w} in {said:?}"))
    };
    assert!(at("New wall") < at(&first), "{said:?}");
    assert_eq!(depth(&h), from + 2);
    let usual = h.get_by_label("Usual order").rect().center();
    click(&mut h, usual);
    assert!(table(&h, &p, id).legend.order.is_empty());
    // All of them hidden, and shown.
    let all = h.get_by_label("Show all").rect().center();
    click(&mut h, all);
    assert_eq!(table(&h, &p, id).legend.hidden.len(), 2);
    let all = h.get_by_label("Show all").rect().center();
    click(&mut h, all);
    assert!(table(&h, &p, id).legend.hidden.is_empty());
}

#[test]
fn placing_a_legend_stays_on_the_sheet() {
    let mut p = plan();
    filled(&mut p, V(0.0, 100.0), FillKind::Solid, "Tint");
    let Some(mut h) = on_sheet(&p) else { return };
    let ctx = h.ctx.clone();
    let command = Command::SheetTable(TableSource::Layers);
    h.state_mut().run_command(&ctx, command);
    h.run();
    assert_eq!(
        h.state().paper_tool(),
        Some(PaperTool::Table(TableSource::Layers))
    );
    let at = on_paper(&h, V(30.0, 280.0));
    click(&mut h, at);
    assert_eq!(h.state().current_sheet(), Some(p.sheet));
    assert_eq!(h.state().paper_tool(), None);
    let said = words(&mut h);
    assert!(said.iter().any(|w| w == "Layer legend") && said.iter().any(|w| w == "Tint"));
}

/// A layer's line is as the view has it, and prints in the view's own colours.
#[test]
fn a_swatch_prints_as_its_view_does() {
    let mut p = plan();
    let red = Rgb([200, 0, 0]);
    let layer = filled(&mut p, V(0.0, 100.0), FillKind::Solid, "Tint");
    let mut l = p.ed.doc.layer(layer).unwrap().clone();
    (l.color, l.line_type) = (Some(red), LineType::Phantom);
    p.ed.doc.set_layer(layer, l);
    let sides = p.ed.doc.fills().next().unwrap().1.boundary.clone();
    for s in sides {
        p.ed.doc.set_entity_layer(s, layer).unwrap();
    }
    let id = put(&mut p, TableSource::Layers);
    let Some(mut h) = on_sheet(&p) else { return };
    let row = |h: &mut Harness<'_, DriftApp>| {
        let d = page(h);
        let lines = lines_in(&d, inside(cell(h, &p, id, (0, 0))));
        assert_eq!(lines.len(), 1);
        lines[0].0
    };
    let pen = row(&mut h);
    assert_eq!((pen.color, pen.line_type), (red, LineType::Phantom));
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut s = doc.sheet(p.sheet).unwrap().clone();
    s.colours = drift_core::SheetColours::Colour;
    s.viewports[0].colours = Some(drift_core::SheetColours::BlackWhite);
    doc.set_sheet(p.sheet, s);
    assert_eq!(row(&mut h).color, Rgb([0; 3]));
}

/// A block's row draws the type as it is, at its size in the view or smaller, in its layer's looks.
#[test]
fn a_block_swatch_draws_the_type_on_its_layer() {
    use drift_core::{Appearance, Block, BlockItem, Instance, LineKind, Shape, ValueSet};
    let mut p = plan();
    let green = Rgb([0, 120, 0]);
    let doc = &mut p.ed.doc;
    let mut layer = Layer::new("Furniture");
    layer.color = Some(green);
    let layer = doc.add_layer(layer);
    let circle = |radius| BlockItem {
        shape: Shape::Circle {
            center: V(500.0, 0.0),
            radius,
        },
        style: LineKind::Solid,
        appearance: Appearance::default(),
        under: false,
        hidden: false,
    };
    let fill = Fill::new(Vec::new(), V(500.0, 0.0), FillKind::Solid);
    let queen = ValueSet {
        name: "Queen".into(),
        items: vec![circle(20.0)],
        fills: vec![fill.clone()],
        ..ValueSet::default()
    };
    let king = ValueSet {
        name: "King".into(),
        items: vec![circle(400.0)],
        ..ValueSet::default()
    };
    let block = doc.add_block(Block {
        name: "Bed".into(),
        items: vec![circle(50.0)],
        sets: [(1, queen), (2, king)].into_iter().collect(),
        ..Block::default()
    });
    for set in [1, 2] {
        let copy = Instance {
            set,
            layer,
            ..Instance::new(block, V(0.0, 0.0))
        };
        // (A new one goes on the current layer.)
        let id = doc.add_instance(copy).unwrap();
        doc.set_instance(id, copy).unwrap();
    }
    let id = put(&mut p, TableSource::BlockTypes);
    let Some(mut h) = on_sheet(&p) else { return };
    let d = page(&mut h);
    let said = words(&mut h);
    assert!(said.iter().any(|w| w == "Bed \u{b7} Queen"), "{said:?}");
    let circles = |row| {
        let b = cell(&h, &p, id, (row, 0));
        let its = d.items.iter().filter_map(|i| match i.prim {
            Prim::Circle { center, radius } if center.distance(b.center()) < 1e-6 => {
                Some((i.pen.color, radius))
            }
            _ => None,
        });
        (its.collect::<Vec<_>>(), b.size().min_element())
    };
    let (queen, _) = circles(0);
    assert_eq!(queen.len(), 1);
    assert!(
        queen[0].0 == green && (queen[0].1 - 2.0).abs() < 1e-9,
        "as at 1:10: {queen:?}"
    );
    let (king, room) = circles(1);
    assert!(king[0].1 < room / 2.0, "made to fit");
    // Its fill has the layer's colour, not grey.
    let b = cell(&h, &p, id, (0, 0));
    let fills = d.items.iter().filter(|i| match &i.prim {
        Prim::Fill {
            rings, mask: false, ..
        } => {
            let mut points = rings.iter().flatten();
            points.all(|q| q.cmpge(b.min).all() && q.cmple(b.max).all())
        }
        _ => false,
    });
    let want = drift_draft::page::on_paper(green, 0.35);
    assert_eq!(fills.map(|i| i.pen.color).collect::<Vec<_>>(), [want]);
}

/// Words typed while a block is edited in place are on the page, which is drawn from a copy.
#[test]
fn words_typed_while_a_block_is_edited_are_on_the_page() {
    let mut p = plan();
    hatched(&mut p);
    let a = p.ed.doc.add_point(V(0.0, -300.0));
    let b = p.ed.doc.add_point(V(100.0, -300.0));
    let line = p.ed.doc.add_line(a, b).unwrap();
    p.ed.selection = [line].into();
    p.ed.make_block("Bench").unwrap();
    let Some(mut h) = on_sheet(&p) else { return };
    let ed = &mut h.state_mut().drawing.editor;
    let copy = ed.doc.instances().next().unwrap().0;
    ed.edit_block(copy);
    h.state_mut().show_sheet(Some(p.sheet));
    assert!(words(&mut h).iter().any(|w| w == "Solid"));
    assert!(h.state().drawing.finished_preview.is_some());
    let row = h
        .state()
        .drawing
        .view
        .facts
        .legend(TableSource::Patterns, Shows::Sheet)[1]
        .clone();
    h.state_mut().say_in_legends(&row.keys, "New wall", "test");
    assert!(words(&mut h).iter().any(|w| w == "New wall"));
}

/// Words that begin with what the row is called, typed over it, and a row emptied and typed again:
/// in the Inspector and on the sheet.
#[test]
fn words_that_begin_as_the_name_does_are_typed_whole() {
    let mut p = plan();
    let id = hatched(&mut p);
    let Some(mut h) = on_sheet(&p) else { return };
    pick(&mut h, id);
    let kept = |h: &Harness<'_, DriftApp>| {
        let all = h.state().drawing.editor.doc.all_legend_words();
        all.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>()
    };
    let type_in = |h: &mut Harness<'_, DriftApp>, text: &str| {
        for c in text.chars() {
            h.event(Event::Text(c.into()));
            h.run();
        }
    };
    let field =
        |h: &Harness<'_, DriftApp>| h.get_by_label("What legends say of Solid").rect().center();
    let at = field(&h);
    click(&mut h, at);
    type_in(&mut h, "Solid grey");
    assert_eq!(kept(&h), ["Solid grey"]);
    // Undone while the field has the keyboard, it is empty.
    undo(&mut h);
    assert!(kept(&h).is_empty());
    h.key_press(Key::Escape);
    h.run();
    // On the sheet: emptied, it stays empty to type in.
    let at = on_paper(&h, cell(&h, &p, id, (1, 1)).center());
    double_click(&mut h, at);
    let from = depth(&h);
    let typed = |h: &Harness<'_, DriftApp>| {
        let edit = h.state().drawing.view.field_edit.as_ref();
        edit.map(|e| e.text.clone())
    };
    assert_eq!(typed(&h).as_deref(), Some("Solid"));
    h.key_press(Key::End);
    h.run();
    type_in(&mut h, " wall");
    assert_eq!(typed(&h).as_deref(), Some("Solid wall"));
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.key_press(Key::Backspace);
    h.run();
    h.run();
    assert_eq!(typed(&h).as_deref(), Some(""));
    assert!(kept(&h).is_empty());
    type_in(&mut h, "Brick");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(kept(&h), ["Brick"]);
    assert_eq!(depth(&h), from + 1, "one visit, one step");
}

/// A view changed while a block is edited in place: the legend is of the view as it is drawn.
#[test]
fn a_layer_hidden_while_a_block_is_edited_leaves_the_legend() {
    let mut p = plan();
    let id = hatched(&mut p);
    let doc = &mut p.ed.doc;
    let tint = doc.layers().find(|(_, l)| l.name == "Tint").unwrap().0;
    let a = doc.add_point(V(0.0, -300.0));
    let b = doc.add_point(V(100.0, -300.0));
    let line = doc.add_line(a, b).unwrap();
    p.ed.selection = [line].into();
    p.ed.make_block("Bench").unwrap();
    let Some(mut h) = on_sheet(&p) else { return };
    let ed = &mut h.state_mut().drawing.editor;
    let copy = ed.doc.instances().next().unwrap().0;
    ed.edit_block(copy);
    h.state_mut().show_sheet(Some(p.sheet));
    assert!(words(&mut h).iter().any(|w| w == "Solid"));
    let ed = &mut h.state_mut().drawing.editor;
    let mut v = ed.doc.view(p.view).unwrap().clone();
    v.hidden_layers.insert(tint);
    ed.doc.begin();
    ed.doc.set_view(p.view, v);
    ed.commit("Hide layer");
    assert!(!words(&mut h).iter().any(|w| w == "Solid"));
    // One of every sheet follows what is placed on another.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let crop = Bounds {
        min: V(-500.0, -500.0),
        max: V(1500.0, 500.0),
    };
    let whole = ed.doc.add_view(drift_core::View::new("Whole", crop, 10.0));
    let mut s = ed.doc.sheet(p.other).unwrap().clone();
    let port = drift_core::Viewport::new(whole, V(200.0, 150.0));
    s.viewports.push(port);
    ed.doc.set_sheet(p.other, s);
    let Some(SheetAnnotation::Table(mut t)) = ed.doc.sheet_annotation(p.sheet, id).cloned() else {
        panic!("a table");
    };
    t.shows = Shows::Sheets;
    let t = SheetAnnotation::Table(t);
    ed.doc.set_sheet_annotation(p.sheet, id, t).unwrap();
    ed.commit("Place view");
    assert!(words(&mut h).iter().any(|w| w == "Solid"));
    let walks = h
        .state()
        .drawing
        .finished_preview
        .as_ref()
        .unwrap()
        .1
        .legend_walks;
    for _ in 0..5 {
        h.step();
    }
    let now = h
        .state()
        .drawing
        .finished_preview
        .as_ref()
        .unwrap()
        .1
        .legend_walks;
    assert_eq!(walks, now, "nothing to look for at rest");
}

/// A legend held by the pointer over a sheet without one is as tall as it will be.
#[test]
fn a_legend_being_pasted_has_its_rows() {
    let mut p = plan();
    let id = hatched(&mut p);
    let mut other = p.ed.doc.sheet(p.other).unwrap().clone();
    let port = drift_core::Viewport::new(p.view, V(200.0, 150.0));
    other.viewports.push(port);
    p.ed.doc.set_sheet(p.other, other);
    let Some(mut h) = on_sheet(&p) else { return };
    pick(&mut h, id);
    h.event(Event::Copy);
    h.run();
    let clip = h.state().drawing.view.sheet_clipboard.as_ref();
    let text = clip.expect("copied").1.clone();
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    let at = on_paper(&h, V(200.0, 250.0));
    h.hover_at(at);
    h.run();
    h.event(Event::Paste(text));
    h.run();
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_some(), "held");
    let facts = &h.state().drawing.view.facts;
    assert_eq!(facts.legend(TableSource::Patterns, Shows::Sheet).len(), 2);
}

/// A legend is asked for several times a frame, and looked for once.
#[test]
fn a_sheet_at_rest_looks_for_nothing() {
    let mut p = plan();
    let id = hatched(&mut p);
    let Some(mut h) = on_sheet(&p) else { return };
    pick(&mut h, id);
    let walks = h.state().drawing.editor.legend_walks;
    assert!(walks >= 1);
    for _ in 0..10 {
        h.step();
    }
    assert_eq!(h.state().drawing.editor.legend_walks, walks);
}
