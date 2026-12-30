//! A vector display list for output: lines, polylines, true arcs and circles, filled areas and
//! text, with a pen (colour, width, line type) and a layer name on every item. Coordinates are
//! millimetres with y up: paper millimetres for a sheet, world millimetres for model space.
//!
//! The SVG, PDF and DXF writers in `drift-io` read this, so every output shows the same thing.

use std::borrow::Cow;
use std::sync::Arc;

use drift_core::{Bounds, DVec2, LineType, Rgb, SheetColours};

/// How an item is stroked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub color: Rgb,
    /// Line width in mm (on paper).
    pub width: f64,
    pub line_type: LineType,
    /// For an item in a block definition: what it takes from the copy that places it.
    pub by_block: ByBlock,
    /// How far into its dash pattern the stroke starts (page mm, as the pattern is written):
    /// a piece of a cropped item carries how far along the whole item it starts (#258), so
    /// its dashes fall where the whole item's did. 0 for anything uncut.
    pub dash_offset: f64,
    /// Drawn at half strength on the paper, whatever colour it comes to be in: until
    /// [`Drawing::fade_halftones`] has made it so.
    pub halftone: bool,
}

/// `items` in the colours a sheet's plot style, or a placed view's own, makes of them.
pub fn recolour(items: &mut [Item], colours: SheetColours) {
    if colours == SheetColours::Colour {
        return;
    }
    for item in items {
        let fill = match &item.prim {
            Prim::Fill { .. } => true,
            Prim::Hatch(h) => h.pattern.is_none(),
            _ => false,
        };
        item.pen.color = colours.map(item.pen.color, fill);
    }
}

/// How strong halftone is.
pub const HALFTONE: f64 = 0.5;

/// The parts of a block item's pen that are its copy's (CAD's "by block"): the pen's own
/// value is only the look of one copy, for formats that don't keep blocks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ByBlock {
    pub color: bool,
    pub width: bool,
    pub line_type: bool,
}

impl Pen {
    pub const BLACK: Rgb = Rgb([0, 0, 0]);

    pub fn new(width: f64) -> Self {
        Self {
            color: Self::BLACK,
            width,
            line_type: LineType::Continuous,
            by_block: ByBlock::default(),
            dash_offset: 0.0,
            halftone: false,
        }
    }

    /// A block item's pen as placed by a copy drawn with `copy`.
    pub fn in_copy(self, copy: Pen) -> Pen {
        let b = self.by_block;
        Pen {
            color: if b.color { copy.color } else { self.color },
            width: if b.width { copy.width } else { self.width },
            line_type: if b.line_type {
                copy.line_type
            } else {
                self.line_type
            },
            by_block: ByBlock::default(),
            dash_offset: self.dash_offset,
            halftone: self.halftone || copy.halftone,
        }
    }

    pub fn with_type(mut self, line_type: LineType) -> Self {
        self.line_type = line_type;
        self
    }

    pub fn with_color(mut self, color: Rgb) -> Self {
        self.color = color;
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Line(DVec2, DVec2),
    Polyline {
        points: Vec<DVec2>,
        closed: bool,
    },
    Circle {
        center: DVec2,
        radius: f64,
    },
    /// Counter-clockwise from `start` by `sweep` radians (sweep > 0).
    Arc {
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
    /// An ellipse, or the counter-clockwise part of one from parametric angle `start` over
    /// `sweep` (a whole one sweeps 2π): `center + major·cos t + perp(major̂)·minor·sin t`.
    Ellipse {
        center: DVec2,
        major: DVec2,
        minor: f64,
        start: f64,
        sweep: f64,
    },
    /// A cubic Bézier from `p[0]` to `p[3]` with handles `p[1]` and `p[2]`.
    Bezier {
        p: [DVec2; 4],
    },
    /// A filled area: outer rings and holes, filled even–odd, and the same area as triangles
    /// (for formats without even–odd fills, such as DXF). A `mask` is a paper-coloured patch
    /// behind text (left out of DXF).
    Fill {
        rings: Vec<Vec<DVec2>>,
        triangles: Vec<[DVec2; 3]>,
        mask: bool,
    },
    /// A copy of a block defined in [`Drawing::blocks`]: its items mirrored (x → −x) if
    /// `mirror`, scaled, turned by `angle` degrees and moved to `at`. Its pen is the copy's
    /// look, which the block's "by block" items take ([`Pen::in_copy`]).
    Insert {
        block: String,
        at: DVec2,
        angle: f64,
        scale: f64,
        mirror: bool,
    },
    /// A line of text. `at` is on the baseline, at the left, centre or right per `align`.
    /// `angle` is counter-clockwise in radians; `height` is the cap height in mm. `font` is
    /// sketch text's own font; `None` is the drawing's font (annotations, title blocks).
    Text {
        at: DVec2,
        height: f64,
        angle: f64,
        align: Align,
        text: String,
        style: TextStyle,
        font: Option<drift_core::TextFont>,
    },
    /// A fill or hatch kept whole, for formats with hatches of their own (DXF and DWG
    /// R2018, Illustrator): see [`HatchPrim`]. Only drawings made for them have these.
    Hatch(Box<HatchPrim>),
    /// A picture (#755): see [`PicturePrim`]. Formats without pictures leave it out.
    Picture(Box<PicturePrim>),
}

/// A picture on the page: its pixels on the parallelogram from `at` (the top-left pixel's
/// corner) along `across` (its top edge) and `down` (its left edge).
#[derive(Clone, Debug)]
pub struct PicturePrim {
    pub width: u32,
    pub height: u32,
    /// RGBA, a byte a channel (not premultiplied), rows from the top.
    pub rgba: std::sync::Arc<Vec<u8>>,
    /// The JPEG file the pixels are from, for formats that take one as it is.
    pub jpeg: Option<std::sync::Arc<Vec<u8>>>,
    pub at: DVec2,
    pub across: DVec2,
    pub down: DVec2,
    /// The part of it that shows (a cropped picture's), as a convex outline on the page.
    /// `None`: all of it.
    pub region: Option<Vec<DVec2>>,
    /// How strongly it shows, 0–1.
    pub opacity: f64,
}

impl PartialEq for PicturePrim {
    fn eq(&self, other: &Self) -> bool {
        (self.width, self.height, self.at, self.across, self.down)
            == (
                other.width,
                other.height,
                other.at,
                other.across,
                other.down,
            )
            && self.region == other.region
            && self.opacity == other.opacity
            && (std::sync::Arc::ptr_eq(&self.rgba, &other.rgba) || self.rgba == other.rgba)
    }
}

impl PicturePrim {
    /// Its corners: top-left, top-right, bottom-right, bottom-left.
    pub fn corners(&self) -> [DVec2; 4] {
        [
            self.at,
            self.at + self.across,
            self.at + self.across + self.down,
            self.at + self.down,
        ]
    }

    /// The outline of what shows of it.
    pub fn outline(&self) -> Vec<DVec2> {
        self.region
            .clone()
            .unwrap_or_else(|| self.corners().to_vec())
    }

    /// The picture with every point of it put through `f` (a similarity: a move, a turn, a
    /// scale, a mirror).
    pub fn mapped(&self, f: impl Fn(DVec2) -> DVec2) -> Self {
        let at = f(self.at);
        Self {
            at,
            across: f(self.at + self.across) - at,
            down: f(self.at + self.down) - at,
            region: self
                .region
                .as_ref()
                .map(|r| r.iter().map(|p| f(*p)).collect()),
            ..self.clone()
        }
    }
}

/// A fill or hatch as an area, not as what it is drawn with: its exact boundary (lines and
/// arcs, holes included) and, for a hatch, its pattern as placed. The pen's colour is its
/// colour, the pen's width its hatch lines' weight. Outputs without hatches draw it as
/// [`HatchPrim::prims`] gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct HatchPrim {
    pub region: drift_geom::regions::Region,
    /// The pattern and where it lies (its scale is the hatch's on the page, drawing scale
    /// included); `None` is a solid fill.
    pub pattern: Option<(crate::Pattern, crate::Placement)>,
    /// A solid fill's opacity (0–1).
    pub opacity: f64,
    /// An opaque patch in the paper's colour, hiding what is beneath it.
    pub paper: bool,
    /// Where a window cuts it its area is cut, for a format whose hatch is that area
    /// (Illustrator); otherwise it is made its lines, and they are.
    pub whole: bool,
}

/// A hatch drawn as a light solid fill (too dense to draw, or its pattern unknown) is this
/// much of its colour on paper.
pub const LIGHT_FILL: f64 = 0.25;

/// `c` at `opacity` on white paper.
pub fn on_paper(c: Rgb, opacity: f64) -> Rgb {
    let a = opacity.clamp(0.0, 1.0);
    Rgb(c
        .0
        .map(|v| (255.0 - (255.0 - f64::from(v)) * a).round() as u8))
}

impl HatchPrim {
    /// The area as other prims, with the colour each is drawn in (`color` is the area's):
    /// a solid fill as a `Fill` at its opacity on paper, a hatch as its lines (at most
    /// `limit`, else a light solid fill in its place, [`LIGHT_FILL`] of its colour).
    pub fn prims(&self, color: Rgb, limit: usize) -> Vec<(Rgb, Prim)> {
        let solid = || {
            let tol = drift_core::tolerance::FLATTEN_MM;
            let triangles = crate::tessellate(&self.region, tol)
                .map(|(v, idx)| {
                    idx.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|t| t.map(|i| v[i as usize]))
                        .collect()
                })
                .unwrap_or_default();
            Prim::Fill {
                rings: std::iter::once(&self.region.outer)
                    .chain(&self.region.holes)
                    .map(|lp| lp.polygon(tol))
                    .collect(),
                triangles,
                mask: self.paper,
            }
        };
        let Some((pattern, placement)) = &self.pattern else {
            return vec![(on_paper(color, self.opacity), solid())];
        };
        let hatching = crate::hatch(&self.region, pattern, placement, None, limit);
        if hatching.truncated {
            return vec![(on_paper(color, LIGHT_FILL), solid())];
        }
        let arcs = hatching.arcs.into_iter().map(|a| {
            if a.is_circle() {
                Prim::Circle {
                    center: a.center,
                    radius: a.radius,
                }
            } else {
                Prim::Arc {
                    center: a.center,
                    radius: a.radius,
                    start: a.start,
                    sweep: a.sweep,
                }
            }
        });
        hatching
            .segments
            .into_iter()
            .map(|[a, b]| Prim::Line(a, b))
            .chain(arcs)
            .map(|prim| (color, prim))
            .collect()
    }

    /// Placed as a copy of a block places what is in it (see [`Transform`]).
    fn placed(&self, t: &Transform) -> HatchPrim {
        let copy = drift_core::Instance {
            angle: t.angle,
            scale: t.scale,
            mirror: t.mirror,
            ..drift_core::Instance::new(Default::default(), t.at)
        };
        let pattern = self.pattern.as_ref().map(|(pattern, placement)| {
            let mut pattern = pattern.clone();
            let mut angle = placement.angle + t.angle;
            if t.mirror {
                // Mirroring across y is mirroring across x and a half turn: each family
                // runs the other way and steps the other side.
                for l in &mut pattern.lines {
                    l.angle = -l.angle;
                    l.origin.y = -l.origin.y;
                    l.delta.y = -l.delta.y;
                }
                if let Some(tile) = &mut pattern.tile {
                    tile.mirror_y();
                }
                angle = 180.0 - placement.angle + t.angle;
            }
            let placement = crate::Placement {
                scale: placement.scale * t.scale,
                angle,
                origin: t.apply(placement.origin),
            };
            (pattern, placement)
        });
        HatchPrim {
            region: self.region.placed(&copy),
            pattern,
            opacity: self.opacity,
            paper: self.paper,
            whole: self.whole,
        }
    }
}

/// The most hatch lines drawn for one [`HatchPrim`] by outputs without hatches.
pub const HATCH_LIMIT: usize = 400_000;

/// How far italic text leans: the tangent of its slant (about 12°).
pub const ITALIC_SLANT: f64 = 0.21;

/// How a line of text is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextStyle {
    /// The bold weight.
    pub bold: bool,
    /// Slanted (an oblique of the upright face, [`ITALIC_SLANT`]).
    pub italic: bool,
    /// Extra space after every letter, as a fraction of the font size (0.1 opens small
    /// capitals out nicely).
    pub tracking: f64,
}

impl TextStyle {
    pub const REGULAR: TextStyle = TextStyle {
        bold: false,
        italic: false,
        tracking: 0.0,
    };
    pub const BOLD: TextStyle = TextStyle {
        bold: true,
        italic: false,
        tracking: 0.0,
    };

    pub fn tracked(mut self, tracking: f64) -> Self {
        self.tracking = tracking;
        self
    }
}

/// An arc, ellipse or Bézier prim as connected points within the output tolerance
/// ([`drift_core::tolerance::FLATTEN_MM`] on the page), for outputs without those curves;
/// other prims give none.
pub fn prim_points(prim: &Prim) -> Vec<DVec2> {
    prim_points_within(prim, drift_core::tolerance::FLATTEN_MM)
}

/// [`prim_points`] within `tolerance` (page units).
pub fn prim_points_within(prim: &Prim, tolerance: f64) -> Vec<DVec2> {
    let shape = match *prim {
        Prim::Arc {
            center,
            radius,
            start,
            sweep,
        } => drift_core::Shape::Arc {
            center,
            radius,
            start,
            sweep,
        },
        Prim::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => drift_core::Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        },
        Prim::Bezier { p } => drift_core::Shape::Bezier { p },
        _ => return Vec::new(),
    };
    shape.flatten(tolerance)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub layer: String,
    pub pen: Pen,
    pub prim: Prim,
    /// The window the item is seen through, if any (a view's frame on a sheet).
    pub clip: Option<Bounds>,
    /// Part of a hatch (its pattern's lines, or the colour behind them), for formats that
    /// keep hatching on layers of its own (Illustrator).
    pub hatch: bool,
    /// The block copy or the group of the drawing it is part of, for formats that keep what
    /// belongs together in a group (Illustrator).
    pub group: Option<Group>,
}

/// A block copy or a group of the drawing, as its items have it: its name, and which it is
/// ([`Group::is`]; two copies of one block have the same name, and are equal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group(Arc<str>);

impl Group {
    pub fn new(name: &str) -> Self {
        Self(name.into())
    }

    pub fn name(&self) -> &str {
        &self.0
    }

    /// Whether `other` is this very one, not only one of the same name.
    pub fn is(&self, other: &Group) -> bool {
        self.id() == other.id()
    }

    /// Which it is, as a number: no two there are at a time have the same.
    pub fn id(&self) -> usize {
        Arc::as_ptr(&self.0).cast::<u8>().addr()
    }
}

impl Item {
    /// Bounds of what it draws, whatever window it is seen through (text approximated by its
    /// box; empty for an insert).
    pub fn bounds(&self) -> Bounds {
        let mut b = Bounds::EMPTY;
        match &self.prim {
            Prim::Line(p, q) => {
                b.include(*p);
                b.include(*q);
            }
            Prim::Polyline { points, .. } => points.iter().for_each(|p| b.include(*p)),
            Prim::Circle { center, radius } => {
                b.include(*center - DVec2::splat(*radius));
                b.include(*center + DVec2::splat(*radius));
            }
            Prim::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                // Its ends, and the quarter points it passes.
                let (from, to) = (start.min(start + sweep), start.max(start + sweep));
                let at = |a: f64| *center + DVec2::from_angle(a) * *radius;
                b.include(at(from));
                b.include(at(to));
                let quarter = std::f64::consts::FRAC_PI_2;
                let mut k = (from / quarter).ceil();
                while k * quarter <= to {
                    b.include(at(k * quarter));
                    k += 1.0;
                }
            }
            Prim::Ellipse { .. } | Prim::Bezier { .. } => {
                prim_points(&self.prim).iter().for_each(|p| b.include(*p))
            }
            Prim::Fill { rings, .. } => rings.iter().flatten().for_each(|p| b.include(*p)),
            Prim::Text {
                at,
                height,
                text,
                style,
                font,
                ..
            } => {
                let w = line_width_in(text, *height, *style, font.as_ref());
                b.include(*at - DVec2::new(w, *height * 0.3));
                b.include(*at + DVec2::new(w, *height * 1.2));
            }
            Prim::Hatch(h) => {
                let r = h.region.bounds;
                if !r.is_empty() {
                    b.include(r.min);
                    b.include(r.max);
                }
            }
            Prim::Insert { .. } => {}
            Prim::Picture(p) => p.outline().into_iter().for_each(|q| b.include(q)),
        }
        b
    }

    /// A hatch item (`h` is its hatch) as outputs without hatches draw it: the prims
    /// [`HatchPrim::prims`] gives (at most [`HATCH_LIMIT`] lines), each on the item's layer
    /// with its pen and clip. Only these are made: the hatch's area and pattern aren't copied
    /// for each line.
    pub fn hatch_parts(&self, h: &HatchPrim) -> impl Iterator<Item = Item> + '_ {
        h.prims(self.pen.color, HATCH_LIMIT)
            .into_iter()
            .map(|(color, prim)| Item {
                layer: self.layer.clone(),
                pen: self.pen.with_color(color),
                prim,
                clip: self.clip,
                hatch: true,
                group: self.group.clone(),
            })
    }
}

/// `items` as outputs without hatches draw them: each hatch as its
/// [parts](Item::hatch_parts), everything else as it is (borrowed).
pub fn without_hatches(items: &[Item]) -> impl Iterator<Item = Cow<'_, Item>> {
    items.iter().flat_map(|item| {
        let (whole, parts) = match &item.prim {
            Prim::Hatch(h) => (None, Some(item.hatch_parts(h))),
            _ => (Some(Cow::Borrowed(item)), None),
        };
        whole
            .into_iter()
            .chain(parts.into_iter().flatten().map(Cow::Owned))
    })
}

/// Layer properties for formats that keep layers (DXF).
#[derive(Clone, Debug, PartialEq)]
pub struct LayerInfo {
    pub name: String,
    pub color: Rgb,
    pub width: f64,
    pub line_type: LineType,
}

/// A block definition for formats that keep blocks (DXF): items in block coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockDef {
    pub name: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    /// Paper size (or, for model space, the extents' size). The page spans (0, 0) to `size`.
    pub size: DVec2,
    pub items: Vec<Item>,
    pub layers: Vec<LayerInfo>,
    /// Line type pattern scale (model space at 1 : n uses n).
    pub line_type_scale: f64,
    /// Blocks that `Insert` items refer to.
    pub blocks: Vec<BlockDef>,
    /// Which of its items are dimensions, for formats with dimensions of their own (DWG and
    /// DXF R2018): only drawings made for them say.
    pub dims: crate::dims::Dims,
    /// The font its text is set in (`None`: the standard look, Liberation Sans in the app).
    pub font: Option<std::rc::Rc<crate::font::DrawingFont>>,
    /// The sheet it is, for formats that say so of a page (PDF).
    pub sheet: Option<PageName>,
}

/// What a page that is a sheet is known by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageName {
    /// Its number, or its place in the set while it has none.
    pub label: String,
    /// Its number and name.
    pub title: String,
}

impl Drawing {
    pub fn new(size: DVec2) -> Self {
        Self {
            size,
            line_type_scale: 1.0,
            ..Self::default()
        }
    }

    pub fn push(&mut self, layer: &str, pen: Pen, prim: Prim) {
        self.items.push(Item {
            layer: layer.to_owned(),
            pen,
            prim,
            clip: None,
            hatch: false,
            group: None,
        });
    }

    pub fn line(&mut self, layer: &str, pen: Pen, a: DVec2, b: DVec2) {
        self.push(layer, pen, Prim::Line(a, b));
    }

    pub fn rect(&mut self, layer: &str, pen: Pen, min: DVec2, max: DVec2) {
        self.push(
            layer,
            pen,
            Prim::Polyline {
                points: vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)],
                closed: true,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        layer: &str,
        pen: Pen,
        at: DVec2,
        height: f64,
        align: Align,
        text: impl Into<String>,
    ) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.push(
            layer,
            pen,
            Prim::Text {
                at,
                height,
                angle: 0.0,
                align,
                text,
                style: TextStyle::REGULAR,
                font: None,
            },
        );
    }

    /// A line of text in a given weight and tracking.
    #[allow(clippy::too_many_arguments)]
    pub fn styled_text(
        &mut self,
        layer: &str,
        pen: Pen,
        at: DVec2,
        height: f64,
        align: Align,
        style: TextStyle,
        text: impl Into<String>,
    ) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.push(
            layer,
            pen,
            Prim::Text {
                at,
                height,
                angle: 0.0,
                align,
                text,
                style,
                font: None,
            },
        );
    }

    /// A filled rectangle in the pen's colour.
    pub fn filled_rect(&mut self, layer: &str, pen: Pen, min: DVec2, max: DVec2) {
        let corners = [min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)];
        self.push(
            layer,
            pen,
            Prim::Fill {
                rings: vec![corners.to_vec()],
                triangles: vec![
                    [corners[0], corners[1], corners[2]],
                    [corners[0], corners[2], corners[3]],
                ],
                mask: false,
            },
        );
    }

    /// The drawing with every length multiplied by `f` (about the origin): coordinates, radii,
    /// text heights, the clip and the line type scale. Pen widths stay paper millimetres. At
    /// `f` 1 that is the drawing itself (borrowed).
    pub fn scaled(&self, f: f64) -> Cow<'_, Drawing> {
        if f == 1.0 {
            return Cow::Borrowed(self);
        }
        let mut d = self.clone();
        d.size *= f;
        d.line_type_scale *= f;
        d.dims.scale(f);
        let items = d
            .items
            .iter_mut()
            .chain(d.blocks.iter_mut().flat_map(|b| b.items.iter_mut()));
        for item in items {
            item.clip = item.clip.map(|c| Bounds {
                min: c.min * f,
                max: c.max * f,
            });
            match &mut item.prim {
                Prim::Line(a, b) => {
                    *a *= f;
                    *b *= f;
                }
                Prim::Polyline { points, .. } => points.iter_mut().for_each(|p| *p *= f),
                Prim::Circle { center, radius } | Prim::Arc { center, radius, .. } => {
                    *center *= f;
                    *radius *= f;
                }
                Prim::Ellipse {
                    center,
                    major,
                    minor,
                    ..
                } => {
                    *center *= f;
                    *major *= f;
                    *minor *= f;
                }
                Prim::Bezier { p } => p.iter_mut().for_each(|q| *q *= f),
                Prim::Fill {
                    rings, triangles, ..
                } => {
                    rings.iter_mut().flatten().for_each(|p| *p *= f);
                    triangles.iter_mut().flatten().for_each(|p| *p *= f);
                }
                Prim::Text { at, height, .. } => {
                    *at *= f;
                    *height *= f;
                }
                Prim::Insert { at, .. } => *at *= f,
                Prim::Picture(p) => **p = p.mapped(|q| q * f),
                Prim::Hatch(h) => {
                    let t = Transform {
                        at: DVec2::ZERO,
                        angle: 0.0,
                        scale: f,
                        mirror: false,
                    };
                    **h = h.placed(&t);
                }
            }
        }
        Cow::Owned(d)
    }

    /// Recolour everything for a sheet's colour choice: strokes and text (lines, hatch lines,
    /// glyphs) as strokes, filled areas as fills, block contents and layers too. Masks are
    /// paper-white in every writer, so they stay white.
    pub fn set_colours(&mut self, colours: SheetColours) {
        self.set_colours_after(0, colours);
    }

    /// [`Self::set_colours`], but for the first `done` items, which have been given colours of
    /// their own ([`recolour`]).
    pub fn set_colours_after(&mut self, done: usize, colours: SheetColours) {
        recolour(self.items.get_mut(done..).unwrap_or_default(), colours);
        for b in &mut self.blocks {
            recolour(&mut b.items, colours);
        }
        for layer in &mut self.layers {
            if colours != SheetColours::Colour {
                layer.color = colours.map(layer.color, false);
            }
        }
    }

    /// What is drawn in halftone at its half strength: once its colours are the sheet's
    /// ([`set_colours`](Self::set_colours)), or black would be made black again. Masks are
    /// the paper's white, which stays white.
    pub fn fade_halftones(&mut self) {
        let items = self
            .items
            .iter_mut()
            .chain(self.blocks.iter_mut().flat_map(|b| b.items.iter_mut()));
        for item in items.filter(|i| i.pen.halftone) {
            item.pen.color = on_paper(item.pen.color, HALFTONE);
            item.pen.halftone = false;
        }
    }

    /// The drawing with every `Insert` replaced by its block's items, transformed: the
    /// drawing itself (borrowed) when it has none.
    pub fn exploded(&self) -> Cow<'_, Drawing> {
        if !self
            .items
            .iter()
            .any(|i| matches!(i.prim, Prim::Insert { .. }))
        {
            return Cow::Borrowed(self);
        }
        let mut d = Drawing {
            items: Vec::new(),
            // (Which are of its items as they were.)
            dims: Default::default(),
            blocks: Vec::new(),
            layers: self.layers.clone(),
            font: self.font.clone(),
            sheet: self.sheet.clone(),
            ..*self
        };
        let mut by_name: std::collections::HashMap<&str, &BlockDef> =
            std::collections::HashMap::with_capacity(self.blocks.len());
        for b in &self.blocks {
            by_name.entry(b.name.as_str()).or_insert(b);
        }
        for item in &self.items {
            match &item.prim {
                Prim::Insert {
                    block,
                    at,
                    angle,
                    scale,
                    mirror,
                } => {
                    let Some(def) = by_name.get(block.as_str()) else {
                        continue;
                    };
                    let t = Transform {
                        at: *at,
                        angle: *angle,
                        scale: *scale,
                        mirror: *mirror,
                    };
                    let group = item.group.clone().unwrap_or_else(|| Group::new(block));
                    for inner in &def.items {
                        d.items.push(Item {
                            layer: if inner.layer == "0" {
                                item.layer.clone()
                            } else {
                                inner.layer.clone()
                            },
                            pen: inner.pen.in_copy(item.pen),
                            prim: placed_prim(&t, &inner.prim),
                            clip: item.clip,
                            hatch: inner.hatch || item.hatch,
                            group: Some(group.clone()),
                        });
                    }
                }
                _ => d.items.push(item.clone()),
            }
        }
        Cow::Owned(d)
    }

    /// Ensure a layer is listed (first definition wins).
    pub fn layer(&mut self, info: LayerInfo) {
        if !self.layers.iter().any(|l| l.name == info.name) {
            self.layers.push(info);
        }
    }

    /// Bounds of everything drawn (text approximated by its box).
    pub fn bounds(&self) -> Bounds {
        let mut b = Bounds::EMPTY;
        for item in &self.items {
            let r = item.bounds();
            if !r.is_empty() {
                b.include(r.min);
                b.include(r.max);
            }
        }
        if self
            .items
            .iter()
            .any(|i| matches!(i.prim, Prim::Insert { .. }))
        {
            let e = self.exploded().bounds();
            if !e.is_empty() {
                b.include(e.min);
                b.include(e.max);
            }
        }
        b
    }

    /// The drawing with its blocks exploded, moved so that what is drawn, with `margin` mm
    /// all round, fills the page from (0, 0): model space on a page fitted to it.
    pub fn fitted(&self, margin: f64) -> Drawing {
        let mut d = self.exploded().into_owned();
        let b = d.bounds();
        if b.is_empty() {
            d.size = DVec2::ZERO;
            return d;
        }
        let by = DVec2::splat(margin) - b.min;
        let t = Transform {
            at: by,
            angle: 0.0,
            scale: 1.0,
            mirror: false,
        };
        for item in &mut d.items {
            item.prim = placed_prim(&t, &item.prim);
            item.clip = item.clip.map(|c| Bounds {
                min: c.min + by,
                max: c.max + by,
            });
        }
        d.size = b.max - b.min + DVec2::splat(2.0 * margin);
        d
    }
}

/// An `Insert`'s placement: mirror, scale, rotate and move, as a block copy places
/// what is in it (quarter turns exact, so exported inserts match the canvas).
type Transform = drift_core::Placement;

/// `prim` as `t` places it.
fn placed_prim(t: &Transform, prim: &Prim) -> Prim {
    match prim {
        Prim::Line(a, b) => Prim::Line(t.apply(*a), t.apply(*b)),
        Prim::Polyline { points, closed } => Prim::Polyline {
            points: points.iter().map(|q| t.apply(*q)).collect(),
            closed: *closed,
        },
        Prim::Circle { center, radius } => Prim::Circle {
            center: t.apply(*center),
            radius: radius * t.scale,
        },
        Prim::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let start = if t.mirror {
                std::f64::consts::PI - (start + sweep)
            } else {
                *start
            };
            Prim::Arc {
                center: t.apply(*center),
                radius: radius * t.scale,
                start: start + t.radians(),
                sweep: *sweep,
            }
        }
        Prim::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            // Mirroring reverses the direction: parametric angle t becomes −t.
            let start = if t.mirror { -(start + sweep) } else { *start };
            let c = t.apply(*center);
            Prim::Ellipse {
                center: c,
                major: t.apply(*center + *major) - c,
                minor: minor * t.scale,
                start,
                sweep: *sweep,
            }
        }
        Prim::Bezier { p } => Prim::Bezier {
            p: p.map(|q| t.apply(q)),
        },
        Prim::Fill {
            rings,
            triangles,
            mask,
        } => Prim::Fill {
            rings: rings
                .iter()
                .map(|r| r.iter().map(|q| t.apply(*q)).collect())
                .collect(),
            triangles: triangles
                .iter()
                .map(|tri| tri.map(|q| t.apply(q)))
                .collect(),
            mask: *mask,
        },
        Prim::Text {
            at,
            height,
            angle,
            align,
            text,
            style,
            font,
        } => {
            // Mirrored, text still reads forwards, over the place its mirror image would
            // take: it runs back along the mirrored line, so what was its start is its end.
            let (at, angle) = if t.mirror {
                let width = line_width_in(text, *height, *style, font.as_ref());
                let along = DVec2::from_angle(*angle) * width;
                let end = match align {
                    Align::Left => *at + along,
                    Align::Center => *at,
                    Align::Right => *at - along,
                };
                (t.apply(end), t.radians() - angle)
            } else {
                (t.apply(*at), angle + t.radians())
            };
            Prim::Text {
                at,
                height: height * t.scale,
                angle,
                align: *align,
                text: text.clone(),
                style: *style,
                font: font.clone(),
            }
        }
        Prim::Insert { .. } => prim.clone(),
        Prim::Hatch(h) => Prim::Hatch(Box::new(h.placed(t))),
        Prim::Picture(p) => Prim::Picture(Box::new(p.mapped(|q| t.apply(q)))),
    }
}

/// How wide a line of text is: in its own font (sketch text), else as the drawing's font
/// sets it (see [`styled_width`]).
pub fn line_width_in(
    text: &str,
    height: f64,
    style: TextStyle,
    font: Option<&drift_core::TextFont>,
) -> f64 {
    match font {
        Some(f) => crate::outline::styled_line_width(text, f, style.bold, height),
        None => styled_width(text, height, style),
    }
}

/// Dash pattern of a line type, in mm at line type scale 1: dash, gap, dash, gap…
pub fn dash_pattern(line_type: LineType) -> &'static [f64] {
    line_type.paper_dashes()
}

/// Helvetica advance widths (per 1000 em) for ASCII 32–126.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Helvetica Bold advance widths (per 1000 em) for ASCII 32–126.
const HELVETICA_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

/// Helvetica's cap height per em: text `height` (cap height) → font size.
pub const CAP_HEIGHT: f64 = 0.718;

/// The width of `text` in Helvetica at cap height `height` (mm).
pub fn text_width(text: &str, height: f64) -> f64 {
    styled_width(text, height, TextStyle::REGULAR)
}

/// The width of `text` at cap height `height` (mm) in a weight and tracking (the tracking
/// after the last letter isn't counted).
pub fn styled_width(text: &str, height: f64, style: TextStyle) -> f64 {
    // In the drawing's own font, where it has one.
    if let Some(font) = crate::font::drawing_font() {
        return font.face(style.bold).width(text, height, style.tracking);
    }
    let size = height / CAP_HEIGHT;
    let table = if style.bold {
        &HELVETICA_BOLD
    } else {
        &HELVETICA
    };
    let units: u32 = text
        .chars()
        .map(|c| match c as u32 {
            32..=126 => u32::from(table[(c as u32 - 32) as usize]),
            0xD8 | 0xF8 => 778, // Ø ø
            0xB1 | 0xD7 => 584, // ± ×
            0xB0 => 400,        // °
            0xB2 | 0xB3 => 333, // ² ³
            _ => 556,
        })
        .sum();
    let gaps = text.chars().count().saturating_sub(1) as f64;
    (f64::from(units) / 1000.0 + gaps * style.tracking) * size
}

#[cfg(test)]
#[allow(
    clippy::unreachable,
    reason = "a test fails loudly on a shape it didn't expect"
)]
mod tests {
    use super::*;

    #[test]
    fn hatches_drawn_as_light_fills_are_tinted_and_fills_keep_their_opacity() {
        let square = drift_geom::regions::Region::rectangle(DVec2::ZERO, DVec2::splat(100.0));
        let ink = Rgb([0, 0, 0]);
        let parts = |h: HatchPrim| {
            let item = Item {
                layer: "0".into(),
                pen: Pen::new(0.25).with_color(ink),
                prim: Prim::Hatch(Box::new(h)),
                clip: None,
                hatch: false,
                group: None,
            };
            let Prim::Hatch(h) = &item.prim else {
                unreachable!()
            };
            item.hatch_parts(h).collect::<Vec<_>>()
        };
        // Far too dense to draw: one light fill, a quarter of the ink.
        let dense = parts(HatchPrim {
            region: square.clone(),
            pattern: Some((
                crate::find("ANSI31").unwrap().clone(),
                crate::Placement {
                    scale: 1e-4,
                    angle: 0.0,
                    origin: DVec2::ZERO,
                },
            )),
            opacity: 1.0,
            paper: false,
            whole: false,
        });
        assert_eq!(dense.len(), 1);
        assert!(matches!(dense[0].prim, Prim::Fill { .. }));
        assert_eq!(dense[0].pen.color, on_paper(ink, LIGHT_FILL));
        // A solid fill at half opacity, half way to white.
        let half = parts(HatchPrim {
            region: square,
            pattern: None,
            opacity: 0.5,
            paper: false,
            whole: false,
        });
        assert_eq!(half[0].pen.color, Rgb([128, 128, 128]));
    }

    #[test]
    fn a_copy_places_the_first_block_of_its_name() {
        let mut d = Drawing::new(DVec2::splat(100.0));
        for x in [1.0, 2.0] {
            d.blocks.push(BlockDef {
                name: "B".into(),
                items: vec![Item {
                    layer: "0".into(),
                    pen: Pen::new(0.25),
                    prim: Prim::Line(DVec2::ZERO, DVec2::new(x, 0.0)),
                    clip: None,
                    hatch: false,
                    group: None,
                }],
            });
        }
        d.push(
            "0",
            Pen::new(0.25),
            Prim::Insert {
                block: "B".into(),
                at: DVec2::ZERO,
                angle: 0.0,
                scale: 1.0,
                mirror: false,
            },
        );
        let e = d.exploded();
        assert_eq!(e.items.len(), 1);
        assert_eq!(
            e.items[0].prim,
            Prim::Line(DVec2::ZERO, DVec2::new(1.0, 0.0))
        );
    }

    #[test]
    fn colours_recolour_strokes_fills_blocks_and_layers() {
        let red = Rgb([255, 0, 0]);
        let blue = Rgb([0, 0, 255]);
        let mut d = Drawing::new(DVec2::new(100.0, 100.0));
        d.layer(LayerInfo {
            name: "Walls".into(),
            color: red,
            width: 0.35,
            line_type: LineType::Continuous,
        });
        d.line(
            "Walls",
            Pen::new(0.35).with_color(red),
            DVec2::ZERO,
            DVec2::ONE,
        );
        d.filled_rect(
            "Walls",
            Pen::new(0.0).with_color(blue),
            DVec2::ZERO,
            DVec2::ONE,
        );
        d.text(
            "Walls",
            Pen::new(0.25).with_color(blue),
            DVec2::ZERO,
            3.5,
            Align::Left,
            "A",
        );
        d.blocks.push(BlockDef {
            name: "B".into(),
            items: vec![Item {
                layer: "0".into(),
                pen: Pen::new(0.25).with_color(red),
                prim: Prim::Circle {
                    center: DVec2::ZERO,
                    radius: 1.0,
                },
                clip: None,
                hatch: false,
                group: None,
            }],
        });
        let colours = |d: &Drawing| -> Vec<Rgb> {
            d.items
                .iter()
                .chain(&d.blocks[0].items)
                .map(|i| i.pen.color)
                .chain(d.layers.iter().map(|l| l.color))
                .collect()
        };
        let mut same = d.clone();
        same.set_colours(SheetColours::Colour);
        assert_eq!(same, d);
        let mut grey = d.clone();
        grey.set_colours(SheetColours::Greyscale);
        let (r, b) = (Rgb([76, 76, 76]), Rgb([29, 29, 29]));
        assert_eq!(colours(&grey), [r, b, b, r, r]);
        let mut mono = d.clone();
        mono.set_colours(SheetColours::BlackWhite);
        let k = Pen::BLACK;
        // The fill keeps its grey; the line, the text, the block's circle and the layer
        // are black.
        assert_eq!(colours(&mono), [k, b, k, k, k]);
    }

    #[test]
    fn widths_and_bounds() {
        // "Ø6" at 3.5 mm cap height.
        let w = text_width("Ø6", 3.5);
        assert!((w - (778.0 + 556.0) / 1000.0 * 3.5 / CAP_HEIGHT).abs() < 1e-12);
        let mut d = Drawing::new(DVec2::new(297.0, 210.0));
        d.rect(
            "frame",
            Pen::new(0.5),
            DVec2::splat(10.0),
            DVec2::new(287.0, 200.0),
        );
        d.push(
            "geometry",
            Pen::new(0.35),
            Prim::Circle {
                center: DVec2::new(5.0, 5.0),
                radius: 2.0,
            },
        );
        let b = d.bounds();
        assert_eq!(b.min, DVec2::splat(3.0));
        assert_eq!(b.max, DVec2::new(287.0, 200.0));
        assert_eq!(dash_pattern(LineType::Center).len(), 4);
    }
}
