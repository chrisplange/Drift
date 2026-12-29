//! DWG and DXF R2018 (AC1032) export, through acadrust: one mapping from a [`Drawing`] into
//! acadrust's document, which then writes either format, so both carry the same thing.
//!
//! The drawing is model space at full size, made for CAD (see `output::cad_drawing` in the
//! app): curves stay true (LINE, ARC, CIRCLE, ELLIPSE, and SPLINE for Bézier curves, a run
//! of joined ones as one), fills and hatches stay areas (HATCH, solid or with the pattern's
//! own line families, so any reader draws them exactly), text is TEXT in a style per font,
//! and blocks are BLOCK and INSERT. Layers keep their names, true colours, line types and
//! weights; items say only what differs from their layer. Dimensions are DIMENSION entities
//! (see [`dims`]); notes come as the lines, fills and text they are drawn with.
//!
//! Sheets go with it as layouts whose viewports look at that one model (see [`layouts`]).
//!
//! [`CadWriter`] adds one kind of thing at a time (layers, line types, text styles, blocks,
//! entities), so other objects (walls, later) can add their own entities to the same
//! document before it is written.

pub mod dims;
pub mod layouts;

/// What the files are written with, for tests that read them again.
#[doc(hidden)]
pub use acadrust;

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use acadrust::entities::{
    BoundaryPath, BoundaryPathFlags, Hatch, HatchPattern, HatchPatternLine, HatchPatternType,
    Insert, PolylineEdge, TextHorizontalAlignment, Wipeout,
};
use acadrust::tables::LineTypeElement;
use acadrust::{
    Arc, BlockRecord, CadDocument, Circle, Color, DwgWriter, DxfVersion, DxfWriter, Ellipse,
    EntityType, Handle, Layer, Line, LineType as CadLineType, LineWeight, LwPolyline, Spline, Text,
    TextStyle, Transparency, Vector2, Vector3,
};
use drift_core::{DVec2, LineType, Rgb, TextFont};
use drift_draft::page::{Align, BlockDef, Drawing, HatchPrim, Item, Prim};
use drift_geom::regions::{Edge, Loop};

use crate::dxf::DxfUnits;
use crate::style::{self, LayerTable, text_value, unique_name};

/// The version written: AutoCAD 2018 and later, and every program that reads it.
pub const VERSION: DxfVersion = DxfVersion::AC1032;

/// The line weight AutoCAD offers nearest to `mm` (the rule weights are read by, too).
fn weight(mm: f64) -> LineWeight {
    LineWeight::Value(drift_core::LineWeight::nearest_cad(mm).0 as i16)
}

/// A colour as CAD has it: Drift's black is AutoCAD's colour 7 (black on white paper, white
/// on a dark screen); every other colour is kept exactly, as a true colour.
fn color(c: Rgb) -> Color {
    if c == Rgb([0, 0, 0]) {
        Color::Index(7)
    } else {
        let [r, g, b] = c.0;
        Color::Rgb { r, g, b }
    }
}

/// A name for a layer, block or style that AutoCAD accepts: the characters it refuses
/// (`<>/\":;?*|=,` and the backquote) become `_`; everything else is kept.
pub fn cad_name(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || "<>/\\\":;?*|=,`".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(255)
        .collect();
    if s.is_empty() { "0".into() } else { s }
}

fn v2(p: DVec2) -> Vector2 {
    Vector2::new(p.x, p.y)
}

fn v3(p: DVec2) -> Vector3 {
    Vector3::new(p.x, p.y, 0.0)
}

/// The `k`th name for a layer or block whose name comes out as `base`: "Name (2)", ...
fn numbered(base: &str, k: usize) -> String {
    format!("{base} ({k})")
}

/// Add (or set) layer `written` in the document, in `look`.
fn cad_layer(doc: &mut CadDocument, written: &str, look: Look) {
    let layer = match doc.layers.get_mut(written) {
        Some(l) => l,
        None => {
            let _ = doc.layers.add(Layer::new(written.to_owned()));
            match doc.layers.get_mut(written) {
                Some(l) => l,
                None => return,
            }
        }
    };
    layer.color = color(look.color);
    layer.line_type = CadWriter::line_type(look.line_type);
    layer.line_weight = weight(look.width);
    // AutoCAD refuses a drawing whose Defpoints layer plots.
    layer.is_plottable = !written.eq_ignore_ascii_case("Defpoints");
}

/// How a layer looks, for leaving out what its items share with it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    color: Rgb,
    width: f64,
    line_type: LineType,
}

/// Builds a DWG / DXF R2018 document from drawings. See the module notes.
pub struct CadWriter {
    doc: CadDocument,
    /// Drift names to the names written (which are unique ignoring case, as CAD needs), and
    /// each layer's look.
    layers: LayerTable<Look>,
    /// Drift names to the names written.
    block_names: BTreeMap<String, String>,
    /// Text style by font (`None`: the drawing's font), and whether it is bold.
    styles: Vec<((Option<TextFont>, bool), String)>,
    /// How many dimensions there are so far.
    dimensions: usize,
    /// Where what is drawn is on layers as such, and not in a block: the model and the layouts.
    spaces: Vec<Handle>,
}

impl CadWriter {
    /// An empty drawing in `units`, with Drift's line types.
    pub fn new(units: DxfUnits) -> CadWriter {
        let mut doc = CadDocument::with_version(VERSION);
        let h = &mut doc.header;
        h.insertion_units = units.insunits as i16;
        h.linear_unit_format = units.lunits as i16;
        h.linear_unit_precision = units.luprec as i16;
        h.measurement = units.measurement as i16;
        let spaces = vec![doc.header.model_space_block_handle];
        let mut w = CadWriter {
            doc,
            spaces,
            layers: LayerTable::new(cad_name, numbered),
            block_names: BTreeMap::new(),
            styles: Vec::new(),
            dimensions: 0,
        };
        w.line_types();
        w
    }

    /// The document built so far, to add more to.
    pub fn document_mut(&mut self) -> &mut CadDocument {
        &mut self.doc
    }

    pub fn into_document(self) -> CadDocument {
        self.doc
    }

    /// The document as a DWG file.
    pub fn dwg(&self) -> Result<Vec<u8>, String> {
        DwgWriter::write_to_vec(&self.doc).map_err(|e| format!("could not write the DWG: {e}"))
    }

    /// The document as an ASCII DXF file.
    pub fn dxf(&self) -> Result<Vec<u8>, String> {
        DxfWriter::new(&self.doc)
            .write_to_vec()
            .map_err(|e| format!("could not write the DXF: {e}"))
    }

    /// Drift's line types (lengths in mm on paper, scaled by `$LTSCALE`, as in R12).
    fn line_types(&mut self) {
        // (CAD documents have Continuous already.)
        for t in style::line_types().filter(|t| t.kind != LineType::Continuous) {
            let mut lt = CadLineType::new(t.name);
            lt.description = t.description.to_owned();
            for (k, v) in t.pattern.iter().enumerate() {
                lt.add_element(if k % 2 == 0 {
                    LineTypeElement::dash(*v)
                } else {
                    LineTypeElement::space(*v)
                });
            }
            lt.pattern_length = t.length();
            let _ = self.doc.line_types.add(lt);
        }
    }

    /// The line type an item names (empty: by layer).
    fn line_type(t: LineType) -> String {
        match t {
            LineType::Continuous | LineType::None => "Continuous".into(),
            t => crate::dxf::line_type_name(t).into(),
        }
    }

    /// Add a drawing (in world millimetres): its layers, blocks and items, in `units`
    /// (those given to [`CadWriter::new`]).
    pub fn add_drawing(&mut self, d: &Drawing, units: DxfUnits) {
        let d = &d.scaled(1.0 / units.mm_per_unit);
        self.doc.header.linetype_scale = d.line_type_scale;
        let b = d.bounds();
        if !b.is_empty() {
            self.doc.header.model_space_extents_min = v3(b.min);
            self.doc.header.model_space_extents_max = v3(b.max);
        }
        self.add_layers(d);
        for block in &d.blocks {
            self.add_block(block);
        }
        let owner = self.doc.header.model_space_block_handle;
        self.add_model(&d.items, &d.dims, units.mm_per_unit, owner);
    }

    /// The drawing's layers, then any others its items use (in their first item's look).
    fn add_layers(&mut self, d: &Drawing) {
        let doc = &mut self.doc;
        self.layers.add_declared(
            d,
            |l| Look {
                color: l.color,
                width: l.width,
                line_type: l.line_type,
            },
            |written, look| cad_layer(doc, written, look),
        );
        // Layer 0 (blocks' items are on it, to take their copy's layer) keeps AutoCAD's own
        // look unless the drawing has a layer 0 of its own.
        self.layers.add(
            "0",
            Look {
                color: Rgb([0, 0, 0]),
                width: f64::NAN,
                line_type: LineType::Continuous,
            },
        );
        self.layers.add_used(
            d,
            |item| Look {
                color: item.pen.color,
                width: item.pen.width,
                line_type: LineType::Continuous,
            },
            |written, look| cad_layer(doc, written, look),
        );
    }

    /// A unique name (ignoring case) for `name` among `taken`: "Name (2)" for a second.
    fn unique(name: &str, taken: &BTreeMap<String, String>) -> String {
        unique_name(cad_name(name), taken, numbered)
    }

    /// Add a layer, unless one of the name is there (the first look wins).
    fn layer(&mut self, name: &str, look: Look) -> String {
        let (written, new) = self.layers.add(name, look);
        if new {
            cad_layer(&mut self.doc, &written, look);
        }
        written
    }

    /// A text style per font: Drift's own fonts as the nearest fonts every Windows and macOS
    /// computer has; a system font by its family name.
    fn style(&mut self, font: Option<&TextFont>, bold: bool) -> String {
        let key = (font.cloned(), bold);
        if let Some((_, s)) = self.styles.iter().find(|(f, _)| *f == key) {
            return s.clone();
        }
        let (name, file, family) = match font {
            None => ("Standard".to_owned(), "arial.ttf", "Arial".to_owned()),
            Some(TextFont::Sans) => ("Drift Sans".to_owned(), "arial.ttf", "Arial".to_owned()),
            Some(TextFont::Mono) => (
                "Drift Mono".to_owned(),
                "cour.ttf",
                "Courier New".to_owned(),
            ),
            Some(TextFont::System(family)) => (cad_name(family), "arial.ttf", family.clone()),
        };
        let (name, file) = match (bold, file) {
            (false, _) => (name, file),
            (true, "cour.ttf") => (format!("{name} Bold"), "courbd.ttf"),
            (true, _) => (format!("{name} Bold"), "arialbd.ttf"),
        };
        let mut style = match self.doc.text_styles.get(&name) {
            Some(s) => s.clone(),
            None => TextStyle::new(name.clone()),
        };
        style.font_file = file.to_owned();
        style.true_type_font = family;
        if bold {
            // (The flag a bold TrueType face has.)
            style.true_type_font_flags |= 0x0200_0000;
        }
        self.doc.text_styles.add_or_replace(style);
        self.styles.push((key, name.clone()));
        name
    }

    /// A block definition, and its items (on layer 0 they take the copy's layer).
    fn add_block(&mut self, block: &BlockDef) {
        let name = Self::unique(&block.name, &self.block_names);
        self.block_names.insert(block.name.clone(), name.clone());
        if let Some(handle) = self.block_record(BlockRecord::new(name)) {
            self.add_items(&block.items, handle);
        }
    }

    /// Add an empty block (`None` where there is one of its name).
    fn block_record(&mut self, mut record: BlockRecord) -> Option<Handle> {
        let handle = self.doc.allocate_handle();
        record.handle = handle;
        record.block_entity_handle = self.doc.allocate_handle();
        record.block_end_handle = self.doc.allocate_handle();
        self.doc.block_records.add(record).ok()?;
        Some(handle)
    }

    /// Entities for `items`, owned by the block record `owner` (model space or a block).
    fn add_items(&mut self, items: &[Item], owner: Handle) {
        let mut k = 0;
        while k < items.len() {
            // A run of joined Bézier curves in one pen is one spline.
            if let Prim::Bezier { p } = &items[k].prim {
                let mut points = vec![p[0], p[1], p[2], p[3]];
                let mut end = k + 1;
                while let Some(next) = items.get(end)
                    && let Prim::Bezier { p: q } = &next.prim
                    && next.layer == items[k].layer
                    && next.pen == items[k].pen
                    && points.last().is_some_and(|l| l.distance(q[0]) < 1e-9)
                {
                    points.extend_from_slice(&q[1..]);
                    end += 1;
                }
                self.spline(&items[k], &points, owner);
                k = end;
                continue;
            }
            self.item(&items[k], owner);
            k += 1;
        }
    }

    /// Fill in what an entity shares with every other: its layer, and its colour, line
    /// type and weight where they aren't its layer's.
    fn common(&mut self, entity: &mut EntityType, item: &Item, owner: Handle, stroke: bool) {
        let layer = self.layer(
            &item.layer,
            Look {
                color: item.pen.color,
                width: item.pen.width,
                line_type: LineType::Continuous,
            },
        );
        // On layer 0 in a block, everything is said: what an item takes from its copy is "by
        // block", the rest its own ("by layer" there would be layer 0's look for the copy's).
        let in_block = !self.spaces.contains(&owner);
        let look = self.layers.looks.get(&layer).copied();
        let look = look.filter(|_| !in_block || layer != "0");
        let by_block = item.pen.by_block;
        let c = entity.common_mut();
        c.owner_handle = owner;
        if in_block && by_block.color {
            c.color = Color::ByBlock;
        } else if look.is_none_or(|l| l.color != item.pen.color) {
            c.color = color(item.pen.color);
        }
        if stroke {
            if in_block && by_block.line_type {
                c.linetype = "ByBlock".into();
            } else if look.is_none_or(|l| l.line_type != item.pen.line_type) {
                c.linetype = Self::line_type(item.pen.line_type);
            }
            if in_block && by_block.width {
                c.line_weight = LineWeight::ByBlock;
            } else if look
                .is_none_or(|l| l.width.is_nan() || (l.width - item.pen.width).abs() > 1e-9)
            {
                c.line_weight = weight(item.pen.width);
            }
        }
        c.layer = layer;
    }

    fn add(&mut self, mut entity: EntityType, item: &Item, owner: Handle, stroke: bool) {
        self.common(&mut entity, item, owner, stroke);
        let _ = self.doc.add_entity(entity);
    }

    /// One item (a run of Bézier curves is [`CadWriter::spline`]'s).
    fn item(&mut self, item: &Item, owner: Handle) {
        let entity = match &item.prim {
            Prim::Line(a, b) => EntityType::Line(Line::from_points(v3(*a), v3(*b))),
            Prim::Polyline { points, closed } => {
                let mut pl = LwPolyline::from_points(points.iter().map(|p| v2(*p)).collect());
                pl.is_closed = *closed;
                EntityType::LwPolyline(pl)
            }
            Prim::Circle { center, radius } => {
                EntityType::Circle(Circle::from_center_radius(v3(*center), *radius))
            }
            Prim::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                if *sweep >= TAU - 1e-12 {
                    EntityType::Circle(Circle::from_center_radius(v3(*center), *radius))
                } else {
                    EntityType::Arc(Arc {
                        center: v3(*center),
                        radius: *radius,
                        start_angle: start.rem_euclid(TAU),
                        end_angle: (start + sweep).rem_euclid(TAU),
                        ..Arc::new()
                    })
                }
            }
            Prim::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => {
                // CAD's major axis is the longer one.
                let (axis, ratio, start) = if *minor > major.length() {
                    (
                        major.perp().normalize_or_zero() * *minor,
                        major.length() / minor,
                        start - PI / 2.0,
                    )
                } else {
                    (*major, minor / major.length().max(1e-300), *start)
                };
                let whole = *sweep >= TAU - 1e-12;
                let mut e = Ellipse::from_center_axes(v3(*center), v3(axis), ratio.min(1.0));
                (e.start_parameter, e.end_parameter) = if whole {
                    (0.0, TAU)
                } else {
                    let s = start.rem_euclid(TAU);
                    (s, (s + sweep).rem_euclid(TAU))
                };
                EntityType::Ellipse(e)
            }
            Prim::Bezier { p } => {
                self.spline(item, p, owner);
                return;
            }
            Prim::Fill { rings, mask, .. } => {
                if *mask {
                    return;
                }
                let mut hatch = Hatch::solid();
                for (k, ring) in rings.iter().enumerate() {
                    let mut path = BoundaryPath::with_flags(outer_flag(k == 0));
                    path.add_edge(acadrust::entities::BoundaryEdge::Polyline(
                        PolylineEdge::new(ring.iter().map(|p| v2(*p)).collect(), true),
                    ));
                    hatch.add_path(path);
                }
                if hatch.paths.is_empty() {
                    return;
                }
                EntityType::Hatch(Box::new(hatch))
            }
            Prim::Hatch(h) if h.paper && h.region.holes.is_empty() => {
                // A WIPEOUT: the background's colour, whatever the program's is (a white
                // hatch would hide white lines on a dark screen). It has no holes.
                let mut ring: Vec<Vector2> = h
                    .region
                    .outer
                    .polygon(drift_core::tolerance::FLATTEN_MM)
                    .into_iter()
                    .map(v2)
                    .collect();
                let Some(first) = ring.first().copied() else {
                    return;
                };
                ring.push(first);
                if ring.len() < 4 {
                    return;
                }
                EntityType::Wipeout(Wipeout::polygonal(&ring, 0.0))
            }
            Prim::Hatch(h) => {
                // A HATCH pattern holds straight lines only: a pattern with a tile (curves)
                // goes out as the lines and arcs it is drawn with.
                if h.pattern.as_ref().is_some_and(|(p, _)| p.tile.is_some()) {
                    for part in item.hatch_parts(h) {
                        self.item(&part, owner);
                    }
                    return;
                }
                let Some(hatch) = hatch(h) else { return };
                self.add(
                    EntityType::Hatch(Box::new(hatch)),
                    item,
                    owner,
                    h.pattern.is_some(),
                );
                return;
            }
            Prim::Text {
                at,
                height,
                angle,
                align,
                text,
                style,
                font,
            } => {
                let value = text_value(text, false);
                if value.trim().is_empty() {
                    return;
                }
                let mut t = Text::with_value(value, v3(*at)).with_height(*height);
                t.rotation = *angle;
                t.style = self.style(font.as_ref(), style.bold);
                if style.italic {
                    t.oblique_angle = drift_draft::page::ITALIC_SLANT.atan();
                }
                t.horizontal_alignment = match align {
                    Align::Left => TextHorizontalAlignment::Left,
                    Align::Center => TextHorizontalAlignment::Center,
                    Align::Right => TextHorizontalAlignment::Right,
                };
                if *align != Align::Left {
                    t.alignment_point = Some(v3(*at));
                }
                EntityType::Text(t)
            }
            // (DWG and DXF keep a picture as a file beside them, which Drift doesn't write:
            // left out.)
            Prim::Picture(_) => return,
            Prim::Insert {
                block,
                at,
                angle,
                scale,
                mirror,
            } => {
                let name = self
                    .block_names
                    .get(block)
                    .cloned()
                    .unwrap_or_else(|| cad_name(block));
                // A mirrored copy is a negative X scale (mirroring before turning).
                let x = if *mirror { -*scale } else { *scale };
                let insert = Insert::new(name, v3(*at))
                    .with_scale(x, *scale, *scale)
                    .with_rotation(angle.to_radians());
                let mut entity = EntityType::Insert(insert);
                // A copy takes its layer's look; its block's items carry their own.
                let layer = self.layer(
                    &item.layer,
                    Look {
                        color: item.pen.color,
                        width: item.pen.width,
                        line_type: LineType::Continuous,
                    },
                );
                let c = entity.common_mut();
                c.owner_handle = owner;
                c.layer = layer;
                let _ = self.doc.add_entity(entity);
                return;
            }
        };
        let stroke = !matches!(
            item.prim,
            Prim::Fill { .. } | Prim::Hatch(_) | Prim::Text { .. }
        );
        self.add(entity, item, owner, stroke);
    }

    /// A cubic spline through joined Bézier curves (`points`: the first curve's four, then
    /// three for each next), exact: each curve is one span, its ends knots of full
    /// multiplicity.
    fn spline(&mut self, item: &Item, points: &[DVec2], owner: Handle) {
        let spans = (points.len() - 1) / 3;
        let mut knots = vec![0.0; 4];
        for k in 1..spans {
            knots.extend([k as f64; 3]);
        }
        knots.extend([spans as f64; 4]);
        let mut s = Spline::from_control_points(3, points.iter().map(|p| v3(*p)).collect());
        s.knots = knots;
        s.flags.planar = true;
        s.normal = Vector3::new(0.0, 0.0, 1.0);
        self.add(EntityType::Spline(s), item, owner, true);
    }
}

/// Boundary path flags: the first loop of a fill is its outer one (holes follow).
fn outer_flag(outer: bool) -> BoundaryPathFlags {
    let mut f = BoundaryPathFlags::new();
    f.set_external(outer);
    f
}

/// A solid HATCH of one closed ring.
fn solid_ring(ring: Vec<Vector2>) -> Hatch {
    let mut hatch = Hatch::solid();
    let mut path = BoundaryPath::with_flags(outer_flag(true));
    path.add_edge(acadrust::entities::BoundaryEdge::Polyline(
        PolylineEdge::new(ring, true),
    ));
    hatch.add_path(path);
    hatch
}

/// A loop as a closed polyline with bulges (arcs over a half turn are split, so no bulge
/// is unbounded).
fn polyline_edge(lp: &Loop) -> PolylineEdge {
    let mut edge = PolylineEdge::new(Vec::new(), true);
    for e in &lp.edges {
        match *e {
            Edge::Line { a, .. } => edge.add_vertex(v2(a), 0.0),
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let n = (sweep.abs() / PI).ceil().max(1.0) as usize;
                let step = sweep / n as f64;
                for k in 0..n {
                    let a = start + step * k as f64;
                    edge.add_vertex(
                        v2(center + DVec2::from_angle(a) * radius),
                        (step / 4.0).tan(),
                    );
                }
            }
        }
    }
    edge
}

/// A HATCH for a fill or hatch: its loops (outer first), and a hatch's pattern line
/// families placed in the drawing as AutoCAD stores them (scaled and turned, each family
/// through its own base point, its step and dashes in drawing units).
fn hatch(h: &HatchPrim) -> Option<Hatch> {
    let loops = std::iter::once(&h.region.outer).chain(&h.region.holes);
    let mut hatch = match &h.pattern {
        None => Hatch::solid(),
        Some((pattern, placement)) => {
            let s = placement.scale;
            let turn = DVec2::from_angle(placement.angle.to_radians());
            let mut def = HatchPattern::new(cad_name(&pattern.name).replace(' ', "_"));
            def.description = pattern.description.clone();
            for l in &pattern.lines {
                let a = (l.angle + placement.angle).to_radians();
                def.add_line(HatchPatternLine {
                    angle: a,
                    base_point: v2(placement.origin + turn.rotate(l.origin * s)),
                    offset: v2(DVec2::from_angle(a).rotate(l.delta * s)),
                    dash_lengths: l.dashes.iter().map(|d| d * s).collect(),
                });
            }
            let mut hatch = Hatch::with_pattern(def);
            hatch.is_solid = false;
            hatch.pattern_type = if drift_draft::find(&pattern.name).is_some() {
                HatchPatternType::Predefined
            } else {
                HatchPatternType::Custom
            };
            hatch.pattern_angle = placement.angle.to_radians();
            hatch.pattern_scale = s;
            hatch
        }
    };
    for (k, lp) in loops.enumerate() {
        if lp.edges.is_empty() {
            continue;
        }
        let mut path = BoundaryPath::with_flags(outer_flag(k == 0));
        path.add_edge(acadrust::entities::BoundaryEdge::Polyline(polyline_edge(
            lp,
        )));
        hatch.add_path(path);
    }
    if hatch.paths.is_empty() {
        return None;
    }
    if h.pattern.is_none() && h.opacity < 1.0 {
        hatch.common.transparency =
            Transparency::Explicit(((1.0 - h.opacity.clamp(0.0, 1.0)) * 255.0).round() as u8);
    }
    Some(hatch)
}

/// A drawing (in world millimetres) as a DWG R2018 file, in `units`.
pub fn write_dwg(d: &Drawing, units: DxfUnits) -> Result<Vec<u8>, String> {
    let mut w = CadWriter::new(units);
    w.add_drawing(d, units);
    w.dwg()
}

/// A drawing (in world millimetres) as a DXF R2018 file, in `units`.
pub fn write_dxf(d: &Drawing, units: DxfUnits) -> Result<Vec<u8>, String> {
    let mut w = CadWriter::new(units);
    w.add_drawing(d, units);
    w.dxf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_weights_are_ones_autocad_takes() {
        assert_eq!(cad_name("Walls: new/old"), "Walls_ new_old");
        assert_eq!(cad_name("  "), "0");
        assert_eq!(cad_name("Möbel"), "Möbel");
        assert_eq!(weight(0.13), LineWeight::Value(13));
        assert_eq!(weight(0.36), LineWeight::Value(35));
        assert_eq!(weight(3.0), LineWeight::Value(211));
        assert_eq!(color(Rgb([0, 0, 0])), Color::Index(7));
        assert_eq!(color(Rgb([1, 2, 3])), Color::Rgb { r: 1, g: 2, b: 3 });
    }

    #[test]
    fn defpoints_never_plots() {
        // AutoCAD discards a DXF whose Defpoints layer plots.
        let mut d = Drawing::new(DVec2::ZERO);
        for name in ["Defpoints", "Walls"] {
            d.layer(drift_draft::page::LayerInfo {
                name: name.into(),
                color: Rgb([0, 0, 0]),
                width: 0.25,
                line_type: LineType::Continuous,
            });
        }
        let mut w = CadWriter::new(DxfUnits::MM);
        w.add_drawing(&d, DxfUnits::MM);
        let doc = w.into_document();
        assert!(!doc.layers.get("Defpoints").unwrap().is_plottable);
        assert!(doc.layers.get("Walls").unwrap().is_plottable);
    }
}
