//! Whether a layout shows what its sheet prints: the file is read again, what each viewport shows is
//! worked out from it (its frozen layers, how layers look there, what is under and over it), and the
//! picture is laid beside the printed sheet's.

use drift_core::{
    Bounds, DVec2, Document, Fill, FillKind, Hatch, Layer, LayerId, LayerLook, LineKind, LineType,
    QuarterTurn, Rgb, Sheet, SheetColours, SheetId, TitleBlock, View, ViewThing, Viewport,
};
use drift_draft::page::{Drawing, Pen, Prim, on_paper};
use drift_edit::editor::Editor;
use drift_edit::fills::PatternLibrary;
use drift_io::cad::acadrust::entities::{BoundaryEdge, Hatch as CadHatch, Viewport as Port};
use drift_io::cad::acadrust::objects::{KnownXRecordKind as Kind, ObjectType, XRecordValue};
use drift_io::cad::acadrust::{
    CadDocument, Color, DxfReader, EntityType, Handle, LineWeight, Transparency, Vector2, Vector3,
};

use crate::agent::raster::Canvas;
use crate::output::{ANNOTATION_LAYER, CadFormat, cad_sheets_noting, sheet_drawing};
use crate::sheet_notes::tests::painter;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn at(p: Vector3) -> DVec2 {
    v(p.x, p.y)
}

/// Places taken from a block, or the model, to the paper.
#[derive(Clone, Copy)]
struct Map {
    x: DVec2,
    y: DVec2,
    o: DVec2,
}

impl Map {
    const SAME: Map = Map {
        x: DVec2::X,
        y: DVec2::Y,
        o: DVec2::ZERO,
    };

    fn at(&self, p: DVec2) -> DVec2 {
        self.o + self.x * p.x + self.y * p.y
    }

    /// `inner`'s first, then this.
    fn after(&self, inner: Map) -> Map {
        Map {
            x: self.at(inner.x) - self.o,
            y: self.at(inner.y) - self.o,
            o: self.at(inner.o),
        }
    }
}

/// How something by block, or on layer 0 in one, is drawn.
#[derive(Clone)]
struct Copy {
    layer: String,
    color: Rgb,
    width: f64,
}

struct Reader<'a> {
    doc: &'a CadDocument,
    out: Drawing,
}

impl Reader<'_> {
    fn over(&self, layer: &str, kind: Kind, port: Option<&Port>) -> Option<XRecordValue> {
        let (port, layer) = (port?.common.handle, self.doc.layers.get(layer)?.handle);
        let all = self.doc.layer_viewport_overrides(layer, kind);
        all.into_iter().find(|(p, _)| *p == port).map(|(_, v)| v)
    }

    fn rgb(c: Color) -> Rgb {
        match c {
            Color::Rgb { r, g, b } => Rgb([r, g, b]),
            Color::Index(7) => Rgb([0; 3]),
            c => panic!("no color of ours: {c:?}"),
        }
    }

    fn layer_color(&self, layer: &str, port: Option<&Port>) -> Rgb {
        match self.over(layer, Kind::LayerViewportColorOverride, port) {
            Some(XRecordValue::Int32(v)) => {
                let v = v.cast_unsigned();
                let part = |k: u32| (v >> k) as u8;
                match v >> 24 {
                    0xC3 => Rgb([0; 3]),
                    _ => Rgb([part(16), part(8), part(0)]),
                }
            }
            _ => Self::rgb(self.doc.layers.get(layer).unwrap().color),
        }
    }

    fn layer_width(&self, layer: &str, port: Option<&Port>) -> f64 {
        match self.over(layer, Kind::LayerViewportLineweightOverride, port) {
            Some(XRecordValue::Int32(v)) => f64::from(v) / 100.0,
            _ => f64::from(self.doc.layers.get(layer).unwrap().line_weight.value()) / 100.0,
        }
    }

    /// Whatever is in block `owner`, in order.
    fn block(&mut self, owner: Handle, map: Map, port: Option<&Port>, copy: Option<&Copy>) {
        let doc = self.doc;
        for e in doc.entities().filter(|e| e.common().owner_handle == owner) {
            self.entity(e, map, port, copy);
        }
    }

    fn entity(&mut self, e: &EntityType, map: Map, port: Option<&Port>, copy: Option<&Copy>) {
        let doc = self.doc;
        if let EntityType::Viewport(p) = e {
            if p.id != 1 {
                self.port(p);
            }
            return;
        }
        let c = e.common();
        let layer = match copy {
            Some(copy) if c.layer == "0" => copy.layer.as_str(),
            _ => c.layer.as_str(),
        };
        let of = doc
            .layers
            .get(layer)
            .unwrap_or_else(|| panic!("no layer {layer}"));
        if port.is_some_and(|p| p.frozen_layers.contains(&of.handle)) {
            return;
        }
        let color = match (c.color, copy) {
            (Color::ByBlock, Some(copy)) => copy.color,
            (Color::ByLayer, _) => self.layer_color(layer, port),
            (c, _) => Self::rgb(c),
        };
        let width = match (c.line_weight, copy) {
            (LineWeight::ByBlock, Some(copy)) => copy.width,
            (LineWeight::ByLayer, _) => self.layer_width(layer, port),
            (w, _) => f64::from(w.value()) / 100.0,
        };
        let pen = Pen::new(width.max(0.13)).with_color(color);
        let line = |points: Vec<DVec2>, closed| Prim::Polyline { points, closed };
        let arc = |center: DVec2, major: DVec2, minor: DVec2, from: f64, to: f64| {
            let sweep = if to > from {
                to - from
            } else {
                to - from + std::f64::consts::TAU
            };
            let points = (0..=96).map(|k| {
                let t = from + sweep * f64::from(k) / 96.0;
                map.at(center + major * t.cos() + minor * t.sin())
            });
            line(points.collect(), false)
        };
        let prim = match e {
            EntityType::Line(l) => Prim::Line(map.at(at(l.start)), map.at(at(l.end))),
            EntityType::LwPolyline(p) => {
                let points = p
                    .vertices
                    .iter()
                    .map(|q| map.at(v(q.location.x, q.location.y)));
                line(points.collect(), p.is_closed)
            }
            EntityType::Circle(k) => {
                let r = k.radius;
                arc(
                    at(k.center),
                    DVec2::X * r,
                    DVec2::Y * r,
                    0.0,
                    std::f64::consts::TAU,
                )
            }
            EntityType::Arc(k) => {
                let r = k.radius;
                arc(
                    at(k.center),
                    DVec2::X * r,
                    DVec2::Y * r,
                    k.start_angle,
                    k.end_angle,
                )
            }
            EntityType::Ellipse(k) => {
                let major = at(k.major_axis);
                let minor = major.perp() * k.minor_axis_ratio;
                arc(
                    at(k.center),
                    major,
                    minor,
                    k.start_parameter,
                    k.end_parameter,
                )
            }
            EntityType::Spline(s) => {
                let p: Vec<DVec2> = s.control_points.iter().map(|q| map.at(at(*q))).collect();
                for q in p.windows(4).step_by(3) {
                    let p = [q[0], q[1], q[2], q[3]];
                    self.out.push(layer, pen, Prim::Bezier { p });
                }
                return;
            }
            EntityType::Hatch(h) => {
                self.hatch(h, map, color, width);
                return;
            }
            EntityType::Wipeout(w) => {
                let ring = w
                    .world_boundary_vertices()
                    .into_iter()
                    .map(|p| map.at(at(p)));
                Prim::Fill {
                    rings: vec![ring.collect()],
                    // (Any: one of paper has some, and what is behind text has none.)
                    triangles: vec![[DVec2::ZERO; 3]],
                    mask: true,
                }
            }
            EntityType::Insert(i) => {
                let turn = DVec2::from_angle(i.rotation);
                let inner = Map {
                    x: turn * i.x_scale(),
                    y: turn.perp() * i.y_scale(),
                    o: at(i.insert_point),
                };
                let copy = Copy {
                    layer: layer.to_owned(),
                    color,
                    width,
                };
                let block = doc.block_records.get(&i.block_name).unwrap().handle;
                self.block(block, map.after(inner), port, Some(&copy));
                return;
            }
            // (Letters are the fonts' business.)
            EntityType::Text(_) => return,
            e => panic!("not looked for: {e:?}"),
        };
        self.out.push(layer, pen, prim);
    }

    fn hatch(&mut self, h: &CadHatch, map: Map, color: Rgb, width: f64) {
        let ring = |p: &drift_io::cad::acadrust::entities::BoundaryPath| -> Vec<DVec2> {
            let BoundaryEdge::Polyline(e) = &p.edges[0] else {
                panic!("not a polyline: {p:?}");
            };
            let n = e.vertices.len();
            let mut out = Vec::new();
            for (k, a) in e.vertices.iter().enumerate() {
                let (a, bulge, b) = (at(*a), a.z, at(e.vertices[(k + 1) % n]));
                out.push(a);
                if bulge.abs() > 1e-9 {
                    // Through the arc's middle, by its sweep.
                    let sweep = 4.0 * bulge.atan();
                    let half = (b - a) * 0.5;
                    let center = a + half + half.perp() / (sweep * 0.5).tan();
                    out.extend((1..16).map(|k| {
                        let turn = DVec2::from_angle(sweep * f64::from(k) / 16.0);
                        center + turn.rotate(a - center)
                    }));
                }
            }
            out
        };
        let rings: Vec<Vec<DVec2>> = h.paths.iter().map(ring).collect();
        if h.is_solid {
            let opacity = match h.common.transparency {
                Transparency::Explicit(t) => 1.0 - f64::from(t) / 255.0,
                _ => 1.0,
            };
            let rings = rings
                .into_iter()
                .map(|r| r.into_iter().map(|p| map.at(p)).collect());
            let fill = Prim::Fill {
                rings: rings.collect(),
                triangles: Vec::new(),
                mask: false,
            };
            let pen = Pen::new(0.0).with_color(on_paper(color, opacity));
            self.out.push("0", pen, fill);
            return;
        }
        let mut loops = rings.iter().map(|r| {
            let shape = drift_core::PaperShape::Polyline {
                points: r.clone(),
                closed: true,
            };
            crate::sheet_lines::region_of(&shape).unwrap().outer
        });
        let mut region = {
            let shape = drift_core::PaperShape::Polyline {
                points: rings[0].clone(),
                closed: true,
            };
            crate::sheet_lines::region_of(&shape).unwrap()
        };
        loops.next();
        region.holes.extend(loops);
        let to = |p: Vector2| v(p.x, p.y);
        let mut pattern = drift_draft::find("ANSI31").unwrap().clone();
        pattern.lines = (h.pattern.lines.iter())
            .map(|l| drift_draft::pattern::PatLine {
                angle: l.angle.to_degrees(),
                origin: to(l.base_point),
                delta: DVec2::from_angle(-l.angle).rotate(to(l.offset)),
                dashes: l.dash_lengths.clone(),
            })
            .collect();
        pattern.tile = None;
        let placement = drift_draft::Placement {
            scale: 1.0,
            angle: 0.0,
            origin: DVec2::ZERO,
        };
        let lines = drift_draft::hatch(&region, &pattern, &placement, None, 100_000);
        let pen = Pen::new(width.max(0.13)).with_color(color);
        for [a, b] in lines.segments {
            self.out.push("0", pen, Prim::Line(map.at(a), map.at(b)));
        }
    }

    fn port(&mut self, p: &Port) {
        let k = p.height / p.view_height;
        let turn = DVec2::from_angle(-p.twist_angle);
        let map = Map {
            x: turn * k,
            y: turn.perp() * k,
            o: at(p.center) - at(p.view_center) * k,
        };
        let from = self.out.items.len();
        self.block(self.doc.header.model_space_block_handle, map, Some(p), None);
        let window = Bounds::from_center_half_size(at(p.center), v(p.width, p.height) * 0.5);
        for i in &mut self.out.items[from..] {
            i.clip = Some(window);
        }
    }
}

/// The `k`th tab of the file, as it plots.
fn plotted(doc: &CadDocument, k: i16) -> Drawing {
    let tab = doc.objects.values().find_map(|o| match o {
        ObjectType::Layout(l) if l.name != "Model" && l.tab_order == k => Some(l),
        _ => None,
    });
    let tab = tab.expect("a tab");
    let mut r = Reader {
        doc,
        out: Drawing::new(v(tab.paper_width, tab.paper_height)),
    };
    r.block(tab.block_record, Map::SAME, None, None);
    r.out.crop_to_windows();
    r.out
}

const PX: f64 = 4.0;

/// A page as a picture, everything in its place in the order. Its text and the paper behind text
/// are left out.
fn picture(d: &Drawing) -> Canvas {
    let size = d.size;
    let mut c = Canvas::new((size.x * PX) as u32, (size.y * PX) as u32, size).unwrap();
    let even = tiny_skia::FillRule::EvenOdd;
    let d = d.exploded();
    for (i, item) in d.items.iter().enumerate() {
        let points = match &item.prim {
            Prim::Fill {
                rings,
                triangles,
                mask,
            } => {
                let next = d.items.get(i + 1).map(|n| &n.prim);
                let band =
                    matches!(next, Some(Prim::Fill { rings: r, mask: false, .. }) if r.len() == 2);
                let text = triangles.is_empty() && item.layer == ANNOTATION_LAYER;
                if !(*mask && text && !band) {
                    let color = if *mask {
                        Rgb([0xff; 3])
                    } else {
                        item.pen.color
                    };
                    c.fill(rings, color, 1.0, even);
                }
                continue;
            }
            Prim::Text { .. } => continue,
            Prim::Line(a, b) => vec![*a, *b],
            Prim::Polyline { points, closed } => {
                let first = points.iter().take(usize::from(*closed));
                points.iter().chain(first).copied().collect()
            }
            Prim::Circle { center, radius } => {
                let on = |k: i32| DVec2::from_angle(f64::from(k) * std::f64::consts::TAU / 96.0);
                (0..=96).map(|k| *center + on(k) * *radius).collect()
            }
            Prim::Arc {
                center,
                radius,
                start,
                sweep,
            } => (0..=96)
                .map(|k| *center + DVec2::from_angle(start + sweep * f64::from(k) / 96.0) * *radius)
                .collect(),
            Prim::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => (0..=96)
                .map(|k| {
                    let t = start + sweep * f64::from(k) / 96.0;
                    *center + *major * t.cos() + major.normalize().perp() * *minor * t.sin()
                })
                .collect(),
            Prim::Bezier { p } => (0..=48)
                .map(|k| {
                    let t = f64::from(k) / 48.0;
                    let u = 1.0 - t;
                    p[0] * u * u * u
                        + p[1] * 3.0 * u * u * t
                        + p[2] * 3.0 * u * t * t
                        + p[3] * t * t * t
                })
                .collect(),
            p => panic!("not on a page: {p:?}"),
        };
        // (All as wide, and unbroken: weights and dashes are for the file's own tests.)
        c.stroke(&points, false, item.pen.color, 1.6, None);
    }
    c
}

/// How many pixels of `a` are nothing like any near them in `b`, or the other way about.
fn unlike(a: &Canvas, b: &Canvas) -> usize {
    let (w, h) = (a.pixmap.width() as i64, a.pixmap.height() as i64);
    let one = |a: &Canvas, b: &Canvas| {
        let (a, b) = (a.pixmap.pixels(), b.pixmap.pixels());
        let far = |p: tiny_skia::PremultipliedColorU8, q: tiny_skia::PremultipliedColorU8| {
            let d = |x: u8, y: u8| x.abs_diff(y);
            d(p.red(), q.red())
                .max(d(p.green(), q.green()))
                .max(d(p.blue(), q.blue()))
                > 60
        };
        let mut n = 0;
        for y in 0..h {
            for x in 0..w {
                let p = a[(y * w + x) as usize];
                if !far(p, b[(y * w + x) as usize]) {
                    continue;
                }
                let near = (-1..=1).any(|dy| {
                    (-1..=1).any(|dx| {
                        let (x, y) = (x + dx, y + dy);
                        x >= 0 && y >= 0 && x < w && y < h && !far(p, b[(y * w + x) as usize])
                    })
                });
                n += usize::from(!near);
            }
        }
        n
    };
    one(a, b).max(one(b, a))
}

fn file(ed: &mut Editor, sheets: &[SheetId]) -> CadDocument {
    let mut patterns = PatternLibrary::default();
    patterns.update(ed.doc.custom_patterns());
    let (bytes, _) = cad_sheets_noting(ed, &patterns, &painter(), CadFormat::Dxf, sheets).unwrap();
    DxfReader::from_reader(std::io::Cursor::new(bytes))
        .unwrap()
        .read()
        .unwrap()
}

/// Every sheet of the drawing as its layout plots it, against as it prints.
fn compare(name: &str, doc: Document) {
    let mut ed = Editor::new(doc);
    let sheets: Vec<SheetId> = ed.doc.sheets().map(|(id, _)| id).collect();
    let written = file(&mut ed, &sheets);
    let mut patterns = PatternLibrary::default();
    patterns.update(ed.doc.custom_patterns());
    for (k, id) in sheets.iter().enumerate() {
        let sheet = ed.doc.sheet(*id).unwrap().clone();
        let views = ed.doc.placed_views(&sheet);
        let number = (k + 1, sheets.len());
        let printed = sheet_drawing(&mut ed, &patterns, &painter(), &sheet, &views, number);
        let (want, got) = (picture(&printed), picture(&plotted(&written, k as i16 + 1)));
        let off = unlike(&want, &got);
        if off > 0 {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
            let _ = std::fs::create_dir_all(&dir);
            for (what, c) in [("prints", &want), ("plots", &got)] {
                let file = dir.join(format!("drift_cad_{name}_{}_{what}.png", k + 1));
                std::fs::write(file, c.png().unwrap()).unwrap();
            }
        }
        assert!(
            off < 40,
            "{name}, sheet {}: {off} pixels are otherwise",
            k + 1
        );
    }
}

fn square(doc: &mut Document, layer: LayerId, min: DVec2, size: DVec2, kind: Option<FillKind>) {
    let c = [min, min + v(size.x, 0.0), min + size, min + v(0.0, size.y)];
    let p = c.map(|p| doc.add_point(p));
    let edges = [0, 1, 2, 3].map(|k| doc.add_line(p[k], p[(k + 1) % 4]).unwrap());
    for e in edges {
        doc.set_entity_layer(e, layer).unwrap();
    }
    if let Some(kind) = kind {
        let mut f = Fill::new(edges.to_vec(), min + size * 0.5, kind);
        f.layer = layer;
        // (A hatch as its layer's lines are, which it crosses.)
        if matches!(f.kind, FillKind::Hatch(_)) {
            f.color = doc.layer(layer).and_then(|l| l.color);
        }
        doc.add_fill(f);
    }
}

fn hatch(pattern: &str, scale: f64) -> FillKind {
    FillKind::Hatch(Hatch {
        scale,
        ..Hatch::new(pattern)
    })
}

/// A floor, solid walls over it, a hatched rug on the floor and a table over that; one sheet with a
/// view at the drawing's scale and one at another.
fn room() -> (Document, SheetId) {
    let mut doc = Document::new();
    let mut style = doc.draft_style();
    style.scale = 50.0;
    doc.set_draft_style(style);
    let layer = |doc: &mut Document, name: &str, color: [u8; 3], weight| {
        doc.add_layer(Layer {
            color: Some(Rgb(color)),
            weight: drift_core::LineWeight(weight),
            ..Layer::new(name)
        })
    };
    let floor = layer(&mut doc, "Floor", [30, 120, 200], 13);
    let walls = layer(&mut doc, "Walls", [200, 40, 40], 50);
    let things = layer(&mut doc, "Things", [20, 140, 60], 25);
    for k in 0..20 {
        let y = 250.0 * f64::from(k);
        let (a, b) = (doc.add_point(v(-200.0, y)), doc.add_point(v(6200.0, y)));
        let l = doc.add_line(a, b).unwrap();
        doc.set_entity_layer(l, floor).unwrap();
    }
    square(
        &mut doc,
        floor,
        v(3000.0, 600.0),
        v(2000.0, 1500.0),
        Some(hatch("ANSI31", 1.0)),
    );
    for (min, size) in [
        (v(0.0, 0.0), v(6000.0, 200.0)),
        (v(0.0, 4000.0), v(6000.0, 200.0)),
        (v(0.0, 300.0), v(200.0, 3600.0)),
    ] {
        square(&mut doc, walls, min, size, Some(FillKind::Solid));
    }
    square(
        &mut doc,
        things,
        v(3600.0, 1000.0),
        v(900.0, 700.0),
        Some(FillKind::Paper),
    );
    let mut sheet = Sheet::new("A-101");
    sheet.set_title_block(TitleBlock::Iso);
    for (name, crop, scale, place) in [
        (
            "Plan",
            (v(-300.0, -300.0), v(6300.0, 4500.0)),
            50.0,
            v(110.0, 200.0),
        ),
        (
            "Detail",
            (v(2600.0, 300.0), v(5400.0, 2400.0)),
            20.0,
            v(300.0, 200.0),
        ),
    ] {
        let crop = Bounds {
            min: crop.0,
            max: crop.1,
        };
        let id = doc.add_view(View::new(name, crop, scale));
        sheet.viewports.push(Viewport::new(id, place));
    }
    let sheet = doc.add_sheet(sheet);
    (doc, sheet)
}

/// Change the `k`th view of the drawing.
fn change(doc: &mut Document, k: usize, f: impl FnOnce(&mut View)) {
    let (id, mut view) = doc.views().nth(k).map(|(id, v)| (id, v.clone())).unwrap();
    f(&mut view);
    doc.set_view(id, view);
}

fn on_layer(doc: &Document, name: &str) -> LayerId {
    doc.layers().find(|(_, l)| l.name == name).unwrap().0
}

fn names(doc: &CadDocument) -> Vec<String> {
    doc.layers
        .iter()
        .map(|l| l.name.clone())
        .filter(|n| n.contains("by view"))
        .collect()
}

#[test]
fn what_a_viewport_and_its_paper_show_is_what_prints() {
    compare("plain", room().0);
    for colours in [SheetColours::BlackWhite, SheetColours::Greyscale] {
        let (mut doc, id) = room();
        let mut s = doc.sheet(id).unwrap().clone();
        s.colours = colours;
        doc.set_sheet(id, s);
        compare(&format!("{colours:?}"), doc);
    }
    let (mut doc, id) = room();
    let mut s = doc.sheet(id).unwrap().clone();
    s.viewports[0].turn = QuarterTurn::Left;
    s.viewports[1].halftone = true;
    // (Partly over the first, whose frame it hides.)
    s.viewports[1].at = v(200.0, 170.0);
    doc.set_sheet(id, s);
    compare("turned", doc);
}

#[test]
fn a_view_with_looks_of_its_own_plots_as_it_prints() {
    let (mut doc, _) = room();
    let (walls, floor) = (on_layer(&doc, "Walls"), on_layer(&doc, "Floor"));
    let look = LayerLook {
        color: Some(Rgb([10, 10, 10])),
        weight: Some(drift_core::LineWeight(18)),
        line_type: Some(LineType::Continuous),
        halftone: false,
    };
    change(&mut doc, 0, |v| {
        v.layer_looks.insert(walls, look);
        v.hidden_layers.insert(floor);
    });
    compare("looks", doc.clone());
    // A look is an override on the viewport: nothing is drawn apart for it.
    let sheets: Vec<_> = doc.sheets().map(|(id, _)| id).collect();
    let other = doc.views().nth(1).unwrap().0;
    doc.remove_view(other);
    assert_eq!(
        names(&file(&mut Editor::new(doc), &sheets)),
        Vec::<String>::new()
    );
}

/// A thing hidden, and one restyled, in one of two views.
#[test]
fn what_one_view_alone_hides_is_on_a_layer_of_its_own_frozen_there() {
    let (mut doc, id) = room();
    let first = doc.iter().find(|(_, e)| !e.kind.is_point()).unwrap().0;
    let other = doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .nth(3)
        .unwrap()
        .0;
    change(&mut doc, 0, |v| {
        v.hidden_things.insert(ViewThing::Curve(first));
        let look = LayerLook {
            color: Some(Rgb([250, 0, 250])),
            ..Default::default()
        };
        v.thing_looks.insert(ViewThing::Curve(other), look);
    });
    // (The second view at the drawing's scale: it has nothing of its own.)
    let crop = Bounds {
        min: v(2600.0, 300.0),
        max: v(5400.0, 2400.0),
    };
    change(&mut doc, 1, |v| *v = View::new("Detail", crop, 50.0));
    compare("hidden", doc.clone());
    let written = file(&mut Editor::new(doc), &[id]);
    assert!(
        names(&written).contains(&"Floor (by view)".to_owned()),
        "{:?}",
        names(&written)
    );
    let twin = written.layers.get("Floor (by view)").unwrap().handle;
    let ports: Vec<_> = (written.entities())
        .filter_map(|e| match e {
            EntityType::Viewport(p) if p.id != 1 => Some(p.frozen_layers.contains(&twin)),
            _ => None,
        })
        .collect();
    assert_eq!(ports, [true, false]);
}

#[test]
fn views_without_fills_or_with_construction_plot_as_they_print() {
    let (mut doc, _) = room();
    let line = {
        let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(6000.0, 4200.0)));
        doc.add_line(a, b).unwrap()
    };
    doc.set_style(line, LineKind::Construction);
    change(&mut doc, 0, |v| v.construction = true);
    change(&mut doc, 1, |v| v.fills = false);
    compare("construction", doc);
}

/// Fills beneath every line, as in CAD.
#[test]
fn fills_that_cover_nothing_plot_as_they_print() {
    let (mut doc, id) = room();
    let mut rules = doc.rules();
    rules.stacked_fills = false;
    doc.set_rules(rules);
    let mut s = doc.sheet(id).unwrap().clone();
    s.colours = SheetColours::BlackWhite;
    doc.set_sheet(id, s);
    compare("overlay", doc);
}

/// A drawing with some of everything, as the last file version's sample has it.
#[test]
fn the_sample_of_every_kind_of_thing_plots_as_it_prints() {
    let text = include_str!("../../../drift-io/tests/fixtures/v54.12.drift");
    let (doc, _) = drift_io::load(text).unwrap();
    compare("sample", doc);
}

#[test]
fn a_layer_called_annotations_still_shows() {
    let (mut doc, _) = room();
    let id = on_layer(&doc, "Things");
    let mut l = doc.layer(id).unwrap().clone();
    l.name = ANNOTATION_LAYER.into();
    doc.set_layer(id, l);
    compare("annotations", doc);
}

/// What a DWG or DXF without the sheets is: nothing in it is on their account.
#[test]
fn the_model_export_is_unchanged_without_layouts() {
    let (doc, _) = room();
    let mut ed = Editor::new(doc);
    let patterns = PatternLibrary::default();
    let alone = crate::output::cad_file(&mut ed, &patterns, &painter(), CadFormat::Dxf).unwrap();
    let none = cad_sheets_noting(&mut ed, &patterns, &painter(), CadFormat::Dxf, &[]).unwrap();
    assert!(none.0 == alone);
    let text = String::from_utf8(alone).unwrap();
    assert!(!text.contains("by view") && !text.contains("CANNOSCALE"));
    assert!(text.contains("Layout1"));
}
