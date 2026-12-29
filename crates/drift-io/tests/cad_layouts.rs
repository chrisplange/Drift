//! Sheets in DWG and DXF R2018: a layout each at its paper's size, with true viewports onto the
//! model. Read back through Drift's own import, and (for what that leaves out) through acadrust.
#![cfg(feature = "dwg")]

use acadrust::entities::Viewport;
use acadrust::objects::{KnownXRecordKind, Layout as CadLayout, ObjectType, XRecordValue};
use acadrust::{CadDocument, EntityType, Handle};
use drift_core::{Bounds, DVec2, Document, LineType, QuarterTurn, Rgb, Units};
use drift_draft::page::{ByBlock, Drawing, LayerInfo, Pen, Prim};
use drift_io::cad::layouts::{Layout, LayoutView, write_layouts};
use drift_io::cad::write_dxf;
use drift_io::dxf::{DxfImport, DxfUnits, add_to_document, read};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn layer(name: &str) -> LayerInfo {
    LayerInfo {
        name: name.into(),
        color: Rgb([200, 30, 40]),
        width: 0.5,
        line_type: LineType::Continuous,
    }
}

/// Two layers with a line each, at 1:50.
fn model() -> Drawing {
    let mut d = Drawing::new(DVec2::ZERO);
    d.line_type_scale = 50.0;
    let pen = Pen::new(0.5).with_color(Rgb([200, 30, 40]));
    for (k, name) in ["Walls", "Furniture"].into_iter().enumerate() {
        d.layer(layer(name));
        let y = 1000.0 * k as f64;
        d.line(name, pen, v(0.0, y), v(8000.0, y));
    }
    d
}

/// 160 by 100 mm about (200, 150), at (5000, 2500) in the model, 1:50.
fn view() -> LayoutView {
    LayoutView {
        after: 0,
        frame: Bounds::from_center_half_size(v(200.0, 150.0), v(80.0, 50.0)),
        round: false,
        center: v(5000.0, 2500.0),
        scale: 50.0,
        turn: QuarterTurn::None,
        frozen: Vec::new(),
        looks: Vec::new(),
    }
}

fn page() -> Drawing {
    let mut d = Drawing::new(v(420.0, 297.0));
    d.line("SHEET", Pen::new(0.7), v(10.0, 10.0), v(410.0, 10.0));
    d
}

fn one<'a>(name: &'a str, page: &'a Drawing, views: Vec<LayoutView>) -> Layout<'a> {
    Layout { name, page, views }
}

/// The file both ways, as Drift reads it and as acadrust does.
fn both(m: &Drawing, layouts: &[Layout], units: DxfUnits) -> [(DxfImport, CadDocument); 2] {
    let dxf = write_layouts(m, layouts, units, false).unwrap();
    let dwg = write_layouts(m, layouts, units, true).unwrap();
    if let Ok(dir) = std::env::var("DRIFT_CAD_OUT") {
        let name = layouts[0].name;
        std::fs::write(format!("{dir}/{name}.dxf"), &dxf).unwrap();
        std::fs::write(format!("{dir}/{name}.dwg"), &dwg).unwrap();
    }
    let text = String::from_utf8(dxf.clone()).unwrap();
    let a = acadrust::DxfReader::from_reader(std::io::Cursor::new(dxf)).unwrap();
    let b = acadrust::DwgReader::from_stream(std::io::Cursor::new(dwg.clone()))
        .read()
        .unwrap();
    [
        (read(&text, 1.0).unwrap(), a.read().unwrap()),
        (drift_io::dwg_import::read(&dwg, 1.0).unwrap(), b),
    ]
}

/// The tabs but for the model's, in order.
fn tabs(doc: &CadDocument) -> Vec<&CadLayout> {
    let mut all: Vec<&CadLayout> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) if l.name != "Model" => Some(l.as_ref()),
            _ => None,
        })
        .collect();
    all.sort_by_key(|l| l.tab_order);
    all
}

/// A tab's entities, in drawing order.
fn on<'a>(doc: &'a CadDocument, tab: &CadLayout) -> Vec<&'a EntityType> {
    let all = doc.entities();
    all.filter(|e| e.common().owner_handle == tab.block_record)
        .collect()
}

/// A tab's viewports onto the model.
fn ports<'a>(doc: &'a CadDocument, tab: &CadLayout) -> Vec<&'a Viewport> {
    on(doc, tab)
        .into_iter()
        .filter_map(|e| match e {
            EntityType::Viewport(v) if v.common.handle != tab.viewport && v.id != 1 => Some(&**v),
            _ => None,
        })
        .collect()
}

fn near(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-6
}

#[test]
fn a_sheet_with_one_view_writes_a_layout_with_one_viewport_at_its_scale() {
    let page = page();
    for (back, doc) in both(&model(), &[one("Plan", &page, vec![view()])], DxfUnits::MM) {
        assert_eq!(back.layouts.len(), 1);
        let l = &back.layouts[0];
        assert_eq!(l.name, "Plan");
        assert!(near(l.paper.unwrap(), v(420.0, 297.0)));
        assert_eq!(l.views.len(), 1);
        let w = &l.views[0];
        assert!(
            near(w.at, v(200.0, 150.0)) && near(w.size, v(160.0, 100.0)),
            "{w:?}"
        );
        assert!(
            near(w.center, v(5000.0, 2500.0)) && (w.scale - 50.0).abs() < 1e-9,
            "{w:?}"
        );
        // The model is there once, and the paper's own line on the layout.
        assert_eq!((back.entities.len(), l.dropped), (2, 1));
        // The tab lists its viewports, the paper's own first: DWG goes by it.
        let tab = tabs(&doc)[0];
        assert_eq!(on(&doc, tab).len(), 3);
        assert_eq!(tab.viewports.len(), 2, "{:?}", tab.viewports);
        assert_eq!(tab.viewports[0], tab.viewport);
        // What is on the paper plots over the views,
        assert!(tab.plot_flags.draw_viewports_first);
    }
}

#[test]
fn a_turned_view_comes_back_as_it_was() {
    let page = page();
    for turn in QuarterTurn::ALL {
        let views = vec![LayoutView { turn, ..view() }];
        for (back, file) in both(&model(), &[one("Turned", &page, views)], DxfUnits::MM) {
            let w = &back.layouts[0].views[0];
            assert!(near(w.center, v(5000.0, 2500.0)), "{turn:?}: {w:?}");
            assert_eq!(w.turn, turn);
            // As CAD has it: what is seen is turned counterclockwise by the twist, and the middle
            // is where the model's comes to then.
            let port = ports(&file, tabs(&file)[0])[0];
            assert!((port.twist_angle.to_degrees() - turn.degrees()).abs() < 1e-6);
            let middle = DVec2::new(port.view_center.x, port.view_center.y);
            let want = match turn {
                QuarterTurn::None => v(5000.0, 2500.0),
                QuarterTurn::Left => v(-2500.0, 5000.0),
                QuarterTurn::Half => v(-5000.0, -2500.0),
                QuarterTurn::Right => v(2500.0, -5000.0),
            };
            assert!(near(middle, want), "{turn:?}: {middle}");
            let mut doc = Document::new();
            add_to_document(&mut doc, &back);
            let (_, sheet) = doc.sheets().next().unwrap();
            let placed = doc.placed_views(sheet).remove(0);
            assert!(
                near(placed.frame.size, v(160.0, 100.0)),
                "{turn:?}: {placed:?}"
            );
            assert_eq!(placed.turn, turn);
        }
    }
}

#[test]
fn other_units_keep_their_viewport_scale() {
    let page = page();
    // Feet and inches: the layout is in inches, and 1/4" = 1'-0" is 1:48.
    let mut units = Units {
        length: drift_core::LengthFormat::Architectural,
        ..Units::default()
    };
    let quarter = LayoutView {
        scale: 48.0,
        ..view()
    };
    for (back, doc) in both(
        &model(),
        &[one("Feet", &page, vec![quarter])],
        DxfUnits::of(&units),
    ) {
        let w = &back.layouts[0].views[0];
        assert!(
            (w.scale - 48.0).abs() < 1e-6 && near(w.at, v(200.0, 150.0)),
            "{w:?}"
        );
        let tab = tabs(&doc)[0];
        assert_eq!(tab.plot_paper_units, 0);
        assert!((ports(&doc, tab)[0].width - 160.0 / 25.4).abs() < 1e-9);
    }
    units.length = drift_core::LengthFormat::Metre;
    let hundred = LayoutView {
        scale: 100.0,
        ..view()
    };
    for (back, _) in both(
        &model(),
        &[one("Metres", &page, vec![hundred])],
        DxfUnits::of(&units),
    ) {
        let w = &back.layouts[0].views[0];
        assert!(
            (w.scale - 100.0).abs() < 1e-6 && near(w.center, v(5000.0, 2500.0)),
            "{w:?}"
        );
    }
}

#[test]
fn three_sheets_are_three_tabs_in_order_and_no_blank_one() {
    let page = page();
    let names = ["A-101 Ground", "A-102 First", "A-103 Roof"];
    let layouts = names.map(|n| one(n, &page, vec![view()]));
    for (back, doc) in both(&model(), &layouts, DxfUnits::MM) {
        let read: Vec<&str> = back.layouts.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(read, names);
        let tabs = tabs(&doc);
        assert_eq!(
            tabs.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            names
        );
        assert_eq!(
            tabs.iter().map(|l| l.tab_order).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        for t in tabs {
            assert_eq!(
                (t.viewports.len(), ports(&doc, t).len()),
                (2, 1),
                "{}",
                t.name
            );
        }
    }
}

#[test]
fn a_hidden_layer_is_frozen_and_a_look_overridden_in_its_viewport_alone() {
    let page = page();
    let hides = LayoutView {
        frozen: vec!["Furniture".into(), "Not there".into()],
        looks: vec![LayerInfo {
            color: Rgb([1, 2, 3]),
            width: 0.25,
            line_type: LineType::Dashed,
            ..layer("Walls")
        }],
        ..view()
    };
    let views = vec![hides, view()];
    for (_, doc) in both(&model(), &[one("Hides", &page, views)], DxfUnits::MM) {
        let tabs = tabs(&doc);
        let ports = ports(&doc, tabs[0]);
        let of = |n: &str| doc.layers.get(n).unwrap().handle;
        assert_ne!(of("Furniture"), Handle::NULL);
        assert_eq!(ports[0].frozen_layers, [of("Furniture")]);
        assert!(ports[1].frozen_layers.is_empty());
        let over = |kind| doc.layer_viewport_overrides(of("Walls"), kind);
        let port = ports[0].common.handle;
        assert_eq!(
            over(KnownXRecordKind::LayerViewportColorOverride),
            [(port, XRecordValue::Int32(0xC201_0203_u32.cast_signed()))]
        );
        assert_eq!(
            over(KnownXRecordKind::LayerViewportLineweightOverride),
            [(port, XRecordValue::Int32(25))]
        );
        let dashed = doc.line_types.get("DASHED").unwrap().handle;
        assert_eq!(
            over(KnownXRecordKind::LayerViewportLinetypeOverride),
            [(port, XRecordValue::Handle(dashed))]
        );
        let kind = KnownXRecordKind::LayerViewportColorOverride;
        assert!(
            doc.layer_viewport_overrides(of("Furniture"), kind)
                .is_empty()
        );
    }
}

#[test]
fn a_view_is_drawn_where_it_is_among_what_is_on_the_paper() {
    let mut page = page();
    let ring = vec![
        v(120.0, 100.0),
        v(280.0, 100.0),
        v(280.0, 200.0),
        v(120.0, 200.0),
    ];
    page.items.clear();
    page.push(
        "SHEET",
        Pen::new(0.0),
        Prim::Fill {
            rings: vec![ring],
            triangles: Vec::new(),
            mask: true,
        },
    );
    page.line("0", Pen::new(0.7), v(10.0, 10.0), v(410.0, 10.0));
    page.items[1].pen.by_block = ByBlock {
        color: true,
        width: true,
        line_type: true,
    };
    let views = vec![LayoutView {
        after: 1,
        round: true,
        ..view()
    }];
    for (_, doc) in both(&model(), &[one("Order", &page, views)], DxfUnits::MM) {
        let tab = tabs(&doc)[0];
        let all = on(&doc, tab);
        let kinds: Vec<&str> = all
            .iter()
            .map(|e| match e {
                EntityType::Viewport(_) => "viewport",
                EntityType::Wipeout(_) => "wipeout",
                EntityType::Circle(_) => "circle",
                EntityType::Line(_) => "line",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["viewport", "wipeout", "circle", "viewport", "line"]);
        let port = ports(&doc, tab)[0];
        // but for paper that lies under one.
        assert!(!tab.plot_flags.draw_viewports_first);
        assert_eq!(port.clip_boundary_handle, all[2].common().handle);
        assert!(port.status.non_rectangular_clipping && port.status.locked);
        // A layout is no block: nothing on it is "by block".
        let line = all[4].common();
        assert!(line.color != acadrust::Color::ByBlock && line.linetype != "ByBlock");
        assert!(!doc.layers.get("VIEWPORTS").unwrap().is_plottable);
    }
}

#[test]
fn dashes_are_as_long_on_every_layout_and_a_model_alone_is_as_it_was() {
    let page = page();
    let layouts = ["One", "Two"].map(|n| one(n, &page, vec![view()]));
    for (_, doc) in both(&model(), &layouts, DxfUnits::MM) {
        assert_eq!(doc.header.linetype_scale, 1.0);
        assert!(doc.header.paper_space_linetype_scaling);
        assert!(tabs(&doc).iter().all(|l| l.flags & 1 == 1));
        assert_eq!(doc.drawing_variable("MSLTSCALE"), Some("1"));
        assert_eq!(doc.drawing_variable("CANNOSCALE"), Some("1:50"));
        let has = |o: &ObjectType| matches!(o, ObjectType::Scale(s) if s.name == "1:50" && s.drawing_units == 50.0);
        assert!(doc.objects.values().any(has));
        let one = |o: &&ObjectType| matches!(o, ObjectType::Scale(s) if s.name == "1:50");
        assert_eq!(doc.objects.values().filter(one).count(), 1, "each once");
        assert!(
            (doc.objects.values()).any(|o| matches!(o, ObjectType::Scale(s) if s.name == "1:1"))
        );
    }
    let none = write_layouts(&model(), &[], DxfUnits::MM, false).unwrap();
    assert!(none == write_dxf(&model(), DxfUnits::MM).unwrap());
}

#[test]
fn a_layer_of_the_drawings_called_viewports_still_prints() {
    let mut m = model();
    m.layer(layer("viewports"));
    m.layer(layer("VIEWPORTS (2)"));
    let page = page();
    for (_, doc) in both(&m, &[one("Names", &page, vec![view()])], DxfUnits::MM) {
        assert!(doc.layers.get("viewports").unwrap().is_plottable);
        assert!(doc.layers.get("VIEWPORTS (2)").unwrap().is_plottable);
        let port = ports(&doc, tabs(&doc)[0])[0];
        assert!(!doc.layers.get(&port.common.layer).unwrap().is_plottable);
    }
}
