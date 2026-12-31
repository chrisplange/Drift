//! Output: the page display list ([`Drawing`]) for a sheet (PDF, SVG, printing and the sheet
//! preview) or for model space (DXF), built from the document. Geometry, fills and hatches
//! are exact (true arcs, clipped hatch lines); dimensions and notes are drawn by the same code
//! as on screen, through a [`Recorder`](crate::annotations::Recorder).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use drift_core::{
    Bounds, DVec2, EntityId, FillKind, LayerId, LayerLook, LeftOut, LineKind, LineType, PlacedView,
    Rgb, Shape, Sheet, SheetAnnotation, ThingLooks, View, Viewport,
};
use drift_draft::Placement;
use drift_draft::page::{
    Align, CAP_HEIGHT, Drawing, Group, HATCH_LIMIT, HatchPrim, Item, LIGHT_FILL, LayerInfo, Pen,
    Prim, on_paper,
};
use drift_render::Camera;
use eframe::egui::{self, Color32, Pos2};

#[cfg(feature = "dwg")]
mod cad_sheets;

use crate::annotations::{self, AnnotationColors, AnnotationState, PT_PER_MM, Recorded, Recorder};
use crate::notes;
use crate::overlay::ScreenMap;
use drift_edit::editor::Editor;
use drift_edit::fills::PatternLibrary;

/// Layer names for drafting content in exports.
pub(crate) const ANNOTATION_LAYER: &str = "ANNOTATIONS";
/// Pen widths (mm) for thin drafting lines and for unweighted geometry.
const THIN: f64 = 0.18;
pub(crate) const HAIRLINE: f64 = 0.13;
/// Construction geometry on paper, as on the canvas: a light grey.
const CONSTRUCTION_GREY: Rgb = Rgb([0x8e, 0x9a, 0xb0]);

/// A paper fill on paper.
const PAPER: Rgb = Rgb([0xff, 0xff, 0xff]);

/// Nothing left out.
static NOTHING: LeftOut = LeftOut::none();

/// Which kinds of annotation a picture of the model shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Annotated {
    /// Dimensions, ordinates among them.
    pub dimensions: bool,
    pub notes: bool,
    /// Hole and chamfer callouts.
    pub callouts: bool,
    /// Section and elevation marks.
    pub marks: bool,
    /// Grid lines' bubbles (the lines themselves are geometry).
    pub grids: bool,
    /// Level, coordinate and slope markers.
    pub levels: bool,
    /// Centre marks and centre lines.
    pub centres: bool,
}

impl Annotated {
    pub const ALL: Self = Self {
        dimensions: true,
        notes: true,
        callouts: true,
        marks: true,
        grids: true,
        levels: true,
        centres: true,
    };
    /// Nothing but centre marks and centre lines, which are linework: what a model export
    /// without its dimensions and notes has always had.
    pub const BARE: Self = Self {
        dimensions: false,
        notes: false,
        callouts: false,
        marks: false,
        grids: false,
        levels: false,
        centres: true,
    };

    /// Whether any kind drawn as a note is on.
    fn any_note(self) -> bool {
        self.notes || self.callouts || self.marks || self.grids || self.levels
    }
}

/// How world coordinates map onto the page.
#[derive(Clone, Copy, Debug)]
struct Space<'a> {
    world: DVec2,
    page: DVec2,
    /// Page units per world mm (1 / scale on a sheet; 1 in model space).
    k: f64,
    /// The drawing scale annotations are sized for (1 : n).
    n: f64,
    /// The scale labels' distances are kept at, where that isn't `n`.
    labels: Option<f64>,
    /// The window the view is seen through (a view's frame on a sheet).
    clip: Option<Bounds>,
    /// Copies of blocks as block definitions and inserts (DXF), rather than their curves.
    inserts: bool,
    /// For CAD formats with hatches of their own (DWG and DXF R2018): fills and hatches as
    /// areas ([`Prim::Hatch`]), and copies' fills in their blocks. Model space only.
    cad: bool,
    /// Whether dimensions, and notes and callouts, are drawn (a sheet can leave them out).
    dimensions: bool,
    notes: bool,
    /// Whether construction geometry is drawn (a view on a sheet can show it).
    construction: bool,
    /// What the view leaves out: layers, and single things.
    out: &'a LeftOut,
    /// How single things look in the view, over what they have themselves.
    thing_looks: Option<&'a ThingLooks>,
    /// The view drawn (dimensions and annotations drawn in other views only are left out);
    /// `None` draws them all.
    view: Option<drift_core::ViewId>,
    /// What is drawn, when it is only some of the sketch (a model export of the selection).
    only: Option<&'a Scope>,
    /// Fills take nothing from the layer they say they are on: not whether it shows, nor its
    /// colour (a block as a symbol on a sheet).
    no_layer: bool,
    /// The view is seen through the circle in `clip`, not all of it.
    round: bool,
    /// Grid lines that end short of where they do, at a bubble inside the view's crop.
    grids: Option<&'a BTreeMap<EntityId, Shape>>,
    /// Which of its groups, and which copy of a block, what is drawn is part of.
    groups: Option<&'a Groups>,
    /// How the view has some layers look (`None`: every one as it is).
    looks: Option<&'a Looks>,
    /// Whether fills and hatches, and the model's text, are drawn.
    fills: bool,
    texts: bool,
    /// Whether the marks of doors, windows and openings are.
    opening_marks: bool,
    /// Which kinds of annotation are drawn, of those `dimensions` and `notes` let through.
    kinds: Annotated,
    /// How far the view is turned on the page.
    turn: drift_core::QuarterTurn,
    /// What is on layers of its own, for sheets' views to draw themselves (DWG and DXF R2018).
    #[cfg(feature = "dwg")]
    apart: Option<&'a cad_sheets::Apart>,
}

/// The drawing's groups and its copies of blocks, by what is in them.
#[derive(Debug, Default)]
struct Groups {
    curves: HashMap<EntityId, Group>,
    fills: HashMap<drift_core::FillId, Group>,
    copies: HashMap<drift_core::InstanceId, Group>,
}

impl Groups {
    fn of(ed: &Editor) -> Self {
        let doc = &ed.doc;
        let copies = doc
            .instances()
            .filter_map(|(id, copy)| {
                let name = block_def_name(doc.block(copy.block)?, copy.set);
                Some((id, Group::new(&name)))
            })
            .collect();
        let index = doc.group_index();
        if index.is_empty() {
            return Self {
                copies,
                ..Self::default()
            };
        }
        // An array's copy of a group is a group at each place.
        let mut at: HashMap<(Option<(drift_core::ArrayId, u32)>, drift_core::GroupId), Group> =
            HashMap::new();
        let mut of = |place, id| {
            let name = || Group::new(doc.group(id).map_or("", |g| &g.name));
            at.entry((place, id)).or_insert_with(name).clone()
        };
        let mut curves: HashMap<EntityId, Group> =
            index.iter().map(|(e, id)| (*e, of(None, *id))).collect();
        for (array, a) in doc.arrays() {
            for ((place, source), made) in &a.made.curves {
                if let Some(id) = index.get(source) {
                    curves.insert(*made, of(Some((array, *place)), *id));
                }
            }
        }
        // A shape's fill goes with its outline, when all of that is in one group.
        let fills = doc
            .fills()
            .filter_map(|(id, _)| {
                let outline = ed.shape_outline(id)?;
                let group = curves.get(outline.first()?)?;
                let whole = |c| curves.get(c).is_some_and(|g| g.is(group));
                outline.iter().all(whole).then(|| (id, group.clone()))
            })
            .collect();
        Self {
            curves,
            fills,
            copies,
        }
    }
}

/// The layers a view has look otherwise than they do, as they look in it.
#[derive(Debug)]
struct Looks {
    layers: BTreeMap<LayerId, drift_core::Layer>,
    /// Those drawn in halftone.
    halftone: BTreeSet<LayerId>,
}

impl Looks {
    fn of(doc: &drift_core::Document, view: &PlacedView) -> Option<Self> {
        if view.layer_looks.is_empty() {
            return None;
        }
        let looks = view.layer_looks.iter();
        Some(Self {
            layers: looks
                .clone()
                .filter_map(|(id, look)| Some((*id, look.on(doc.layer(*id)?))))
                .collect(),
            halftone: looks
                .filter(|(_, l)| l.halftone)
                .map(|(id, _)| *id)
                .collect(),
        })
    }
}

/// What a model export is limited to: the picked curves, copies of blocks, text and fills, and
/// the dimensions and annotations picked or on picked curves only.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    /// The picked curves, with the points that define them.
    pub entities: BTreeSet<EntityId>,
    pub instances: BTreeSet<drift_core::InstanceId>,
    pub texts: BTreeSet<drift_core::TextId>,
    pub fills: BTreeSet<drift_core::FillId>,
    pub dimensions: BTreeSet<drift_core::ConstraintId>,
    pub annotations: BTreeSet<drift_core::AnnotationId>,
    /// The fills of joined walls only some of which are picked: drawn without the rest's part.
    pub cut: BTreeSet<drift_core::FillId>,
}

impl Scope {
    /// The editor's pick, with `dimension` (the app's picked one); `None` when nothing is
    /// picked.
    pub fn of_selection(ed: &Editor, dimension: Option<drift_core::ConstraintId>) -> Option<Scope> {
        let mut scope = Scope {
            cut: BTreeSet::new(),
            entities: ed
                .doc
                .defining_points(ed.selection.iter().copied())
                .into_iter()
                .chain(ed.selection.iter().copied())
                // (And what dimensions measure on the picked copies.)
                .chain(
                    ed.doc
                        .block_refs_in_use()
                        .into_iter()
                        .filter(|(_, of)| ed.selected_instances.contains(&of.copy))
                        .map(|(id, _)| id),
                )
                .collect(),
            instances: ed.selected_instances.clone(),
            texts: ed.selected_texts.clone(),
            fills: ed.selected_fills.clone(),
            dimensions: ed
                .picked_dimensions()
                .into_iter()
                .chain(dimension)
                .collect(),
            annotations: ed.picked_notes().into_iter().collect(),
        };
        scope.take_walls(ed);
        let empty = scope.entities.is_empty()
            && scope.instances.is_empty()
            && scope.texts.is_empty()
            && scope.fills.is_empty()
            && scope.dimensions.is_empty()
            && scope.annotations.is_empty();
        (!empty).then_some(scope)
    }

    /// What the picked walls are drawn as: a wall is picked by its centreline, which doesn't
    /// print, so its faces, its openings' symbols and its fill are taken with it. Walls joined
    /// to it that aren't picked keep their part of a shared fill out.
    fn take_walls(&mut self, ed: &Editor) {
        let doc = &ed.doc;
        let walls = ed.selected_walls();
        if walls.is_empty() {
            return;
        }
        for wall in walls.iter().filter_map(|id| doc.wall(*id)) {
            self.entities.extend(wall.made.entities());
        }
        for (_, o) in doc.openings().filter(|(_, o)| walls.contains(&o.wall)) {
            self.entities.extend(o.made.entities());
        }
        for fill in doc.walls().flat_map(|(_, w)| w.made.fills.values()) {
            let Some((outer, holes)) = doc.poche_outline(*fill) else {
                continue;
            };
            let paths = std::iter::once(&outer).chain(&holes);
            let curves = paths.filter_map(|p| doc.path(*p)).flat_map(|p| &p.curves);
            let (mut some, mut all) = (false, true);
            for c in curves {
                let is = self.entities.contains(c);
                some |= is;
                all &= is;
            }
            if some && all {
                self.fills.insert(*fill);
            } else if some {
                self.cut.insert(*fill);
            }
        }
    }

    /// Whether fill `id` is drawn, whole or in part.
    fn fill(&self, id: drift_core::FillId) -> bool {
        self.fills.contains(&id) || self.cut.contains(&id)
    }

    /// Whether a dimension or annotation on `entities` is drawn: it is picked, or on picked
    /// curves only.
    fn takes(&self, r: drift_core::AnnotationRef, entities: &[EntityId]) -> bool {
        let picked = match r {
            drift_core::AnnotationRef::Dimension(id) => self.dimensions.contains(&id),
            drift_core::AnnotationRef::Annotation(id) => self.annotations.contains(&id),
        };
        picked || (!entities.is_empty() && entities.iter().all(|e| self.entities.contains(e)))
    }
}

impl Space<'_> {
    fn at(&self, w: DVec2) -> DVec2 {
        self.page + self.turn.apply(w - self.world) * self.k
    }

    /// The window the view is seen through, in world coordinates (`None` with none).
    fn world_window(&self) -> Option<Bounds> {
        let back = |p: DVec2| self.world + self.turn.undo(p - self.page) / self.k;
        self.clip.map(|c| {
            let (a, b) = (back(c.min), back(c.max));
            Bounds {
                min: a.min(b),
                max: a.max(b),
            }
        })
    }

    /// Whether `layer` is drawn: shown and printable, and not left out of the view.
    fn draws(&self, id: LayerId, layer: &drift_core::Layer) -> bool {
        layer.visible && layer.printable && !self.out.layer(id)
    }

    /// `layer` as it looks here.
    fn look<'b>(&'b self, id: LayerId, layer: &'b drift_core::Layer) -> &'b drift_core::Layer {
        self.looks.and_then(|l| l.layers.get(&id)).unwrap_or(layer)
    }

    /// `pen`, for something on layer `id`.
    fn on_layer(&self, id: LayerId, pen: Pen) -> Pen {
        Pen {
            halftone: self.looks.is_some_and(|l| l.halftone.contains(&id)),
            ..pen
        }
    }

    /// Whether a dimension or annotation is drawn in this view.
    fn has(&self, doc: &drift_core::Document, r: drift_core::AnnotationRef) -> bool {
        let entities = || match r {
            drift_core::AnnotationRef::Dimension(id) => doc
                .constraint(id)
                .map(|c| c.entities().collect())
                .unwrap_or_default(),
            drift_core::AnnotationRef::Annotation(id) => doc
                .annotation(id)
                .map(|a| a.shown_with())
                .unwrap_or_default(),
        };
        self.view.is_none_or(|v| doc.mark_in_view(r, v, self.n))
            && self.only.is_none_or(|o| o.takes(r, &entities()))
    }

    /// Whether a dimension or annotation on `entities` is left out with them: it is when the
    /// view leaves out every one (one on nothing stays).
    fn leaves_out(&self, doc: &drift_core::Document, entities: &[EntityId]) -> bool {
        self.out.all(doc, entities)
    }

    /// The name of the layer something on `id` is written on: `name`, or one beside it if it is
    /// `of` what views draw themselves.
    #[cfg_attr(not(feature = "dwg"), allow(unused_variables))]
    fn layer_name<'b>(
        &'b self,
        id: LayerId,
        name: &'b str,
        of: impl Fn(&Scope) -> bool,
    ) -> &'b str {
        #[cfg(feature = "dwg")]
        if let Some(own) = self.apart.and_then(|a| a.layer(id, of)) {
            return own;
        }
        name
    }

    /// What was drawn from item `from` on is in the group `of` finds it.
    fn together(&self, d: &mut Drawing, from: usize, of: impl Fn(&Groups) -> Option<&Group>) {
        if let Some(group) = self.groups.and_then(of) {
            for it in d.items.iter_mut().skip(from) {
                it.group = Some(group.clone());
            }
        }
    }

    /// How the view has something look, by `of` what it is.
    fn thing(&self, of: impl Fn(&ThingLooks) -> Option<&LayerLook>) -> Option<&LayerLook> {
        self.thing_looks.and_then(of)
    }
}

/// `pen`, as the view has the thing it draws look: over its own colour, weight and line type.
fn restyled(look: Option<&LayerLook>, pen: Pen) -> Pen {
    let Some(look) = look else { return pen };
    Pen {
        color: look.color.unwrap_or(pen.color),
        width: look
            .weight
            .map_or(pen.width, crate::annotations::printed_mm),
        line_type: look.line_type.unwrap_or(pen.line_type),
        halftone: pen.halftone || look.halftone,
        ..pen
    }
}

fn item(layer: &str, pen: Pen, prim: Prim, clip: Option<Bounds>) -> Item {
    Item {
        layer: layer.to_owned(),
        pen,
        prim,
        clip,
        hatch: false,
        group: None,
    }
}

/// List the drawing's layers in their draw order (for formats that keep them).
fn declare_layers(ed: &Editor, d: &mut Drawing) {
    for (_, layer) in ed.doc.layers() {
        d.layer(LayerInfo {
            name: layer.name.clone(),
            color: layer.color.unwrap_or(Pen::BLACK),
            width: layer.weight.mm(),
            line_type: layer.line_type,
        });
    }
}

/// An import's fill edges: construction curves that never print, even where the view shows
/// construction.
fn fill_edges(ed: &Editor, s: &Space) -> BTreeSet<EntityId> {
    if s.construction {
        ed.fill_edges()
    } else {
        Default::default()
    }
}

/// A curve of the sketch as printed: not a point, nor a construction curve unless the view
/// shows them (never one of `fill_edges`), nor on a hidden or non-printing layer, or one
/// the view leaves out.
fn curve(ed: &Editor, s: &Space, fill_edges: &BTreeSet<EntityId>, id: EntityId, d: &mut Drawing) {
    let doc = &ed.doc;
    let Some(e) = doc.get(id) else { return };
    if e.kind.is_point()
        || (e.style == LineKind::Construction && (!s.construction || fill_edges.contains(&id)))
    {
        return;
    }
    let layer = s.look(e.layer, doc.layer_of(id));
    if !s.draws(e.layer, layer)
        || s.out.hides(id)
        || s.only.is_some_and(|o| !o.entities.contains(&id))
        || !stroked(e.appearance, layer)
    {
        return;
    }
    let cut = s.grids.and_then(|g| g.get(&id)).copied();
    let Some(shape) = cut.or_else(|| doc.shape(id)) else {
        return;
    };
    if let Some(prim) = shape_prim(s, &shape) {
        let pen = s.on_layer(e.layer, pen_for(e.style, e.appearance, layer));
        let pen = restyled(s.thing(|l| l.entities.get(&id)), pen);
        let on = s.layer_name(e.layer, &layer.name, |o| o.entities.contains(&id));
        let from = d.items.len();
        d.items.push(item(on, pen, prim, s.clip));
        s.together(d, from, |g| g.curves.get(&id));
    }
}

/// The sketch's curves as printed (see [`curve`]), layer by layer in their draw order,
/// then its text and the copies of blocks: all over every fill, as when fills don't cover
/// what is beneath them.
fn geometry(ed: &Editor, patterns: &PatternLibrary, s: &Space, d: &mut Drawing) {
    declare_layers(ed, d);
    let ranks = ed.doc.layer_ranks();
    let mut entities: Vec<_> = ed.doc.iter().collect();
    entities.sort_by_key(|(_, e)| ranks.get(&e.layer).copied().unwrap_or(0));
    let edges = fill_edges(ed, s);
    for (id, _) in entities {
        curve(ed, s, &edges, id, d);
    }
    texts(ed, s, None, d);
    copies(ed, patterns, s, None, &mut BTreeSet::new(), d);
}

/// Sketch text (all of it, or `on` one layer): as text, line by line in its own font, each
/// line from its own start (so nothing downstream needs to measure it to align it).
fn texts(ed: &Editor, s: &Space, on: Option<LayerId>, d: &mut Drawing) {
    if !s.texts {
        return;
    }
    let doc = &ed.doc;
    for (id, t) in doc.texts().filter(|(_, t)| on.is_none_or(|l| t.layer == l)) {
        let Some(layer) = doc.layer(t.layer) else {
            continue;
        };
        let layer = s.look(t.layer, layer);
        if !s.draws(t.layer, layer)
            || s.out.text(id)
            || s.only.is_some_and(|o| !o.texts.contains(&id))
        {
            continue;
        }
        let pen = s.on_layer(t.layer, pen_for(LineKind::Solid, t.appearance, layer));
        let pen = restyled(s.thing(|l| l.texts.get(&id)), pen);
        let on = s.layer_name(t.layer, &layer.name, |o| o.texts.contains(&id));
        for prim in text_prims(ed, s, t) {
            d.items.push(item(on, pen, prim, s.clip));
        }
    }
}

/// A text as it is written to a page: a line of text for each of its lines, each from its
/// own start.
fn text_prims(ed: &Editor, s: &Space, t: &drift_core::SketchText) -> Vec<Prim> {
    ed.ensure_text_font(&t.font, t.bold);
    let paragraph = drift_draft::outline::sketch_paragraph(t);
    let mut prims = Vec::new();
    for (line, start) in paragraph.lines() {
        let line = line.trim_end().to_owned();
        if line.is_empty() {
            continue;
        }
        prims.push(Prim::Text {
            at: s.at(start),
            height: t.height * s.k,
            angle: t.angle.to_radians() + s.turn.radians(),
            align: Align::Left,
            text: line,
            style: paragraph.style,
            font: Some(t.font.clone()),
        });
    }
    prims
}

/// Copies of blocks (all of them, or `on` one layer): their curves (sheets), or block
/// definitions and inserts (DXF; `defined` are the blocks defined so far). A parametric
/// block is defined once for each set of values a copy shows, each under a name of its own
/// (#607): CAD has no block that is drawn with values.
fn copies(
    ed: &Editor,
    patterns: &PatternLibrary,
    s: &Space,
    on: Option<LayerId>,
    defined: &mut BTreeSet<(drift_core::BlockId, u32)>,
    d: &mut Drawing,
) {
    let doc = &ed.doc;
    for (id, copy) in doc
        .instances()
        .filter(|(_, c)| on.is_none_or(|l| c.layer == l))
    {
        let Some(layer) = doc.layer(copy.layer) else {
            continue;
        };
        let layer = s.look(copy.layer, layer);
        if !s.draws(copy.layer, layer)
            || s.out.copy(id)
            || s.only.is_some_and(|o| !o.instances.contains(&id))
        {
            continue;
        }
        let Some(block) = doc.block(copy.block) else {
            continue;
        };
        let (drawn_items, drawn_fills) = block.drawn(copy.set);
        let name = block_def_name(block, copy.set);
        if s.inserts {
            if defined.insert((copy.block, copy.set)) {
                let local = Space {
                    world: DVec2::ZERO,
                    page: DVec2::ZERO,
                    k: 1.0,
                    ..*s
                };
                // In the block (for CAD): the fills under the curves under its fills,
                // those curves, then the other fills, then the rest of its curves over
                // them. What an item takes from its layer is
                // "by block", so each copy shows its own layer's look (the pens here are
                // this first copy's, for formats that explode copies).
                let items = block_items(
                    ed,
                    patterns,
                    &local,
                    (drawn_items, drawn_fills),
                    &block.shown_texts().map(|(_, t)| t).collect::<Vec<_>>(),
                    (copy.layer, layer),
                );
                d.blocks.push(drift_draft::page::BlockDef {
                    name: name.clone(),
                    items,
                });
            }
            d.items.push(item(
                s.layer_name(copy.layer, &layer.name, |o| o.instances.contains(&id)),
                pen_for(LineKind::Solid, Default::default(), layer),
                Prim::Insert {
                    block: name,
                    at: s.at(copy.at),
                    angle: copy.angle,
                    scale: copy.scale * s.k,
                    mirror: copy.mirror,
                },
                s.clip,
            ));
        } else {
            copy_curves(ed, s, id, layer, false, d);
        }
    }
}

/// What a block's definition holds, in the block's coordinates (`local`), first drawn first:
/// the fills under the curves under its fills, those curves, then the other fills (for CAD,
/// and a symbol on a sheet), then the rest of its curves over them. `on`: the layer of the
/// copy it is made for.
fn block_items(
    ed: &Editor,
    patterns: &PatternLibrary,
    local: &Space,
    (drawn, fills): (&[drift_core::BlockItem], &[drift_core::Fill]),
    texts: &[&drift_core::SketchText],
    on: (LayerId, &drift_core::Layer),
) -> Vec<Item> {
    let curves = |under: bool| {
        drawn
            .iter()
            .filter(move |it| {
                it.under == under
                    && !it.hidden
                    && (it.style != LineKind::Construction || local.construction)
                    && it.appearance.line_type.is_none_or(LineType::is_stroked)
            })
            .filter_map(|it| {
                let prim = shape_prim(local, &it.shape)?;
                let pen = Pen {
                    by_block: by_block(it.style, it.appearance),
                    ..pen_for(it.style, it.appearance, on.1)
                };
                Some(item("0", pen, prim, None))
            })
    };
    let fills = |under: bool| {
        if !local.cad && !local.no_layer {
            return Vec::new();
        }
        block_fills(ed, patterns, local, drawn, fills, on.0, under)
    };
    let mut items: Vec<Item> = fills(true);
    items.extend(curves(true));
    items.extend(fills(false));
    items.extend(curves(false));
    // Its text, over the rest: in the copy's colour unless it has its own.
    if local.texts {
        for t in texts {
            let pen = Pen {
                by_block: by_block(LineKind::Solid, t.appearance),
                ..pen_for(LineKind::Solid, t.appearance, on.1)
            };
            let prims = text_prims(ed, local, t);
            items.extend(prims.into_iter().map(|prim| item("0", pen, prim, None)));
        }
    }
    items
}

/// A block of the drawing as a symbol on a sheet's paper: `scale` paper mm to a mm of it, its
/// lines in their own weights and its hatches at their size on paper, whatever a view's
/// scale. It is drawn with a set of values, and what it would take from a layer is `on`'s.
fn block_symbol(
    ed: &Editor,
    patterns: &PatternLibrary,
    (block, set): (drift_core::BlockId, u32),
    on: &drift_core::Layer,
    (at, angle, scale): (DVec2, f64, f64),
    d: &mut Drawing,
) {
    let Some(b) = ed.doc.block(block) else {
        return;
    };
    let local = Space {
        no_layer: true,
        ..paper_space(&NOTHING, scale)
    };
    let (drawn, fills) = b.drawn(set);
    let mut fills = fills.to_vec();
    for f in fills.iter_mut().filter(|f| f.color.is_none()) {
        f.color = on.fill_colour();
    }
    let mut items = block_items(
        ed,
        patterns,
        &local,
        (drawn, &fills),
        &b.shown_texts().map(|(_, t)| t).collect::<Vec<_>>(),
        (LayerId::DEFAULT, on),
    );
    for it in &mut items {
        if matches!(it.prim, Prim::Fill { .. }) {
            it.pen.by_block.color = false;
        }
    }
    // (Its hatches' lines are fills' too: their colour is worked out already.)
    let mut one = Drawing::new(d.size);
    one.blocks.push(drift_draft::page::BlockDef {
        name: String::new(),
        items,
    });
    let insert = Prim::Insert {
        block: String::new(),
        at,
        angle,
        scale: 1.0,
        mirror: false,
    };
    let pen = pen_for(LineKind::Solid, Default::default(), on);
    one.items.push(Item {
        group: Some(Group::new(&block_def_name(b, set))),
        ..item(ANNOTATION_LAYER, pen, insert, None)
    });
    let placed = one.exploded().into_owned().items;
    d.items
        .extend(placed.into_iter().filter(|i| prim_is_finite(&i.prim)));
}

/// What a legend draws beside its rows, each in its box on the paper: fills and lines as the views
/// print them, a block at its size there or smaller.
fn legend_swatches(
    ed: &Editor,
    patterns: &PatternLibrary,
    swatches: &[(&drift_core::LegendRow, Bounds)],
    d: &mut Drawing,
) {
    use drift_core::Swatch;
    for (row, b) in swatches {
        let (size, middle) = (b.size(), b.center());
        if size.min_element() <= 0.0 {
            continue;
        }
        let from = d.items.len();
        match &row.swatch {
            Swatch::Fill { style, scale } => {
                let c = [
                    b.min,
                    DVec2::new(b.max.x, b.min.y),
                    b.max,
                    DVec2::new(b.min.x, b.max.y),
                ];
                let ring = drift_core::PaperShape::Polyline {
                    points: c.to_vec(),
                    closed: true,
                };
                let mut style = style.clone();
                if let FillKind::Hatch(h) = &mut style.kind {
                    // (At its size on this paper; smaller if its rows would be too far apart to
                    // tell it by.)
                    let paper = if h.model { h.scale / scale } else { h.scale };
                    let apart = patterns.get(&h.pattern).map_or(0.0, |p| p.max_spacing());
                    let most = size.min_element() / 2.0;
                    h.scale = if apart * paper > most {
                        most / apart
                    } else {
                        paper
                    };
                    (h.model, h.origin) = (true, b.min);
                    h.angle += row.printed.turn.degrees();
                }
                let paper = paper_space(&NOTHING, 1.0);
                if let Some(region) = crate::sheet_lines::region_of(&ring) {
                    let on = (&paper, Some(*b));
                    paint_area(patterns, &style, &region, on, ANNOTATION_LAYER, d);
                }
                let outline = Prim::Polyline {
                    points: c.to_vec(),
                    closed: true,
                };
                d.push(ANNOTATION_LAYER, Pen::new(THIN), outline);
            }
            Swatch::Line {
                color,
                weight,
                line_type,
            } => {
                let pen = Pen::new(weight.mm().max(HAIRLINE))
                    .with_color(color.unwrap_or(Pen::BLACK))
                    .with_type(*line_type);
                let [a, z] = [b.min.x, b.max.x].map(|x| DVec2::new(x, middle.y));
                d.push(ANNOTATION_LAYER, pen, Prim::Line(a, z));
            }
            Swatch::Block {
                block,
                set,
                scale,
                on,
            } => {
                let its = ed.doc.block(*block).map(|b| b.bounds_of(*set));
                let Some(its) = its.filter(|b| !b.is_empty()) else {
                    continue;
                };
                let fits = size / its.size().max(DVec2::splat(1e-9));
                let scale = scale.min(fits.min_element());
                let at = middle - its.center() * scale;
                block_symbol(ed, patterns, (*block, *set), on, (at, 0.0, scale), d);
            }
        }
        // As the view it is met in prints; the sheet's own colours go over it with the rest.
        let its = d.items.get_mut(from..).unwrap_or_default();
        if let Some(colours) = row.printed.colours {
            drift_draft::page::recolour(its, colours);
        }
        for i in its.iter_mut().filter(|_| row.printed.halftone) {
            i.pen.halftone = true;
        }
    }
}

/// A copy's curves in place: those `under` its block's fills, or the rest.
fn copy_curves(
    ed: &Editor,
    s: &Space,
    id: drift_core::InstanceId,
    layer: &drift_core::Layer,
    under: bool,
    d: &mut Drawing,
) {
    let Some(copy) = ed.doc.instance(id) else {
        return;
    };
    let Some((items, _)) = ed.doc.drawn_block(copy) else {
        return;
    };
    let from = d.items.len();
    // (Each curve is placed only if it is drawn now: copies with curves under their fills
    // are gone through twice.)
    for it in items {
        if it.under != under
            || it.hidden
            || (it.style == LineKind::Construction && !s.construction)
            || !stroked(it.appearance, layer)
        {
            continue;
        }
        if let Some(prim) = shape_prim(s, &copy.apply_shape(&it.shape)) {
            let pen = s.on_layer(copy.layer, pen_for(it.style, it.appearance, layer));
            let pen = restyled(s.thing(|l| l.copies.get(&id)), pen);
            d.items.push(item(&layer.name, pen, prim, s.clip));
        }
    }
    // Its block's text, where the copy shows it, over its curves.
    if !under && s.texts {
        for t in ed.doc.instance_texts(id) {
            let pen = s.on_layer(copy.layer, pen_for(LineKind::Solid, t.appearance, layer));
            let pen = restyled(s.thing(|l| l.copies.get(&id)), pen);
            for prim in text_prims(ed, s, &t) {
                d.items.push(item(&layer.name, pen, prim, s.clip));
            }
        }
    }
    s.together(d, from, |g| g.copies.get(&id));
}

/// The curves under copies' fills, before those fills are drawn (copies written as inserts
/// have theirs in their block's definition).
fn under_curves(
    ed: &Editor,
    s: &Space,
    copies: impl IntoIterator<Item = drift_core::InstanceId>,
    d: &mut Drawing,
) {
    if s.inserts {
        return;
    }
    let tucked = ed.tucked();
    for id in copies.into_iter().filter(|id| tucked.contains(id)) {
        let Some(copy) = ed.doc.instance(id) else {
            continue;
        };
        let Some(layer) = ed.doc.layer(copy.layer) else {
            continue;
        };
        let layer = s.look(copy.layer, layer);
        if s.draws(copy.layer, layer)
            && !s.out.copy(id)
            && s.only.is_none_or(|o| o.instances.contains(&id))
        {
            copy_curves(ed, s, id, layer, true, d);
        }
    }
}

/// The pictures of `underlays` as printed (#755): those placed on a layer that prints, where
/// they are in its stack, cut to their crop and as strong as they show. An underlay beneath
/// the drawing is a reference to trace over, and never prints; nor does a picture go into a
/// CAD file (which would keep it as a file beside it) or an export of what is picked.
fn pictures(
    ed: &Editor,
    s: &Space,
    underlays: impl IntoIterator<Item = drift_core::UnderlayId>,
    d: &mut Drawing,
) {
    if s.cad || s.inserts || s.only.is_some() {
        return;
    }
    for id in underlays {
        let Some(u) = ed.doc.underlay(id).filter(|u| u.visible) else {
            continue;
        };
        let Some((on, layer)) = u.layer.and_then(|l| Some((l, ed.doc.layer(l)?))) else {
            continue;
        };
        if !s.draws(on, layer) {
            continue;
        }
        let to = |p: DVec2| s.at(u.to_world(p));
        for image in u.images.iter() {
            let shown = image.shown(u.crop);
            if shown.is_empty() {
                continue;
            }
            let at = to(image.at);
            let picture = drift_draft::page::PicturePrim {
                width: image.width,
                height: image.height,
                rgba: image.rgba.clone(),
                jpeg: image.jpeg.clone(),
                at,
                across: to(image.at + image.across) - at,
                down: to(image.at + image.down) - at,
                region: u.crop.map(|_| shown.into_iter().map(to).collect()),
                opacity: u.opacity,
            };
            let prim = Prim::Picture(Box::new(picture));
            d.items
                .push(item(&layer.name, Pen::new(HAIRLINE), prim, s.clip));
        }
    }
}

/// The drawing in its stack (see [`drift_edit::stack`]), as the canvas draws it: layer by layer,
/// each fill drawn with its outline over what is beneath it, its placed pictures where they
/// are among them, and each layer's text and copies of blocks at its top.
fn stacked(ed: &mut Editor, patterns: &PatternLibrary, s: &Space, d: &mut Drawing) {
    use drift_edit::stack::FillRef;
    let stack = ed.stack();
    let shapes = ed.fill_shapes();
    let copy_fills = ed.copy_fills();
    let ed = &*ed;
    declare_layers(ed, d);
    let edges = fill_edges(ed, s);
    let mut defined = BTreeSet::new();
    for (k, g) in stack.groups.iter().enumerate() {
        match g.fill {
            Some(FillRef::Fill(id)) => {
                if s.only.is_none_or(|o| o.fill(id))
                    && let (Some(f), Some(shape)) = (ed.doc.fill(id), shapes.get(&id))
                {
                    own_fill(ed, patterns, s, (id, f), &shape.region, d);
                }
            }
            Some(FillRef::Copy(instance, index)) => {
                if !(s.cad && s.inserts)
                    && !s.out.copy(instance)
                    && s.only.is_none_or(|o| o.instances.contains(&instance))
                    // (They are in order of copy, then of the block's fills.)
                    && let Ok(at) = copy_fills
                        .binary_search_by_key(&(instance, index), |c| (c.instance, c.index))
                {
                    let c = &copy_fills[at];
                    let look = s.thing(|l| l.copies.get(&instance));
                    let from = d.items.len();
                    fill(ed, patterns, s, (&c.fill, look), &c.region, d);
                    s.together(d, from, |g| g.copies.get(&instance));
                }
            }
            None => {}
        }
        if g.layer.is_some() {
            pictures(ed, s, g.pictures.iter().copied(), d);
        }
        under_curves(ed, s, g.under.iter().copied(), d);
        for id in &g.curves {
            curve(ed, s, &edges, *id, d);
        }
        if let Some(layer) = g.layer
            && stack.tops.get(&layer) == Some(&k)
        {
            texts(ed, s, Some(layer), d);
            copies(ed, patterns, s, Some(layer), &mut defined, d);
        }
    }
}

/// Whether a curve prints at all: one without a stroke doesn't (its fill does).
fn stroked(look: drift_core::Appearance, layer: &drift_core::Layer) -> bool {
    look.line_type.unwrap_or(layer.line_type).is_stroked()
}

/// How a curve prints: its own or its layer's colour, weight and line type (centre-style
/// curves as thin centre lines; construction curves as hairline dashes, in their own colour or
/// a light grey).
fn pen_for(style: LineKind, look: drift_core::Appearance, layer: &drift_core::Layer) -> Pen {
    if style == LineKind::Construction {
        return Pen::new(HAIRLINE)
            .with_color(look.color.unwrap_or(CONSTRUCTION_GREY))
            .with_type(LineType::Dashed);
    }
    let color = look.color.or(layer.color).unwrap_or(Pen::BLACK);
    let weight = look.weight.unwrap_or(layer.weight).mm();
    let (line_type, width) = if style == LineKind::Center {
        (LineType::Center, THIN)
    } else {
        (
            look.line_type.unwrap_or(layer.line_type),
            if weight > 0.0 { weight } else { HAIRLINE },
        )
    };
    Pen::new(width).with_color(color).with_type(line_type)
}

/// What a block item's pen takes from its copy: whatever [`pen_for`] would take from the
/// layer (construction curves keep their own look; centre-style ones their type and width).
fn by_block(style: LineKind, look: drift_core::Appearance) -> drift_draft::page::ByBlock {
    let solid = style == LineKind::Solid;
    drift_draft::page::ByBlock {
        color: style != LineKind::Construction && look.color.is_none(),
        width: solid && look.weight.is_none(),
        line_type: solid && look.line_type.is_none(),
    }
}

/// A curve on the page (points don't print).
fn shape_prim(s: &Space, shape: &Shape) -> Option<Prim> {
    Some(match *shape {
        Shape::Line { a, b } => Prim::Line(s.at(a), s.at(b)),
        Shape::Circle { center, radius } => Prim::Circle {
            center: s.at(center),
            radius: radius * s.k,
        },
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let (start, sweep) = if sweep < 0.0 {
                (start + sweep, -sweep)
            } else {
                (start, sweep)
            };
            Prim::Arc {
                center: s.at(center),
                radius: radius * s.k,
                start: start + s.turn.radians(),
                sweep,
            }
        }
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => Prim::Ellipse {
            center: s.at(center),
            major: s.turn.apply(major) * s.k,
            minor: minor * s.k,
            start,
            sweep,
        },
        Shape::Bezier { p } => Prim::Bezier {
            p: p.map(|q| s.at(q)),
        },
        Shape::Point(_) => return None,
    })
}

/// Fills and hatches, bottom first: all under every curve, as when fills don't cover what
/// is beneath them.
fn fills(ed: &mut Editor, patterns: &PatternLibrary, s: &Space, d: &mut Drawing) {
    let shapes = ed.fill_shapes();
    let copies = ed.copy_fills();
    let order = ed.fills_in_order();
    let ed = &*ed;
    // The sketch's fills, then copies' fills over them, each copy's curves under its
    // fills between the two.
    for id in order
        .iter()
        .filter(|id| s.only.is_none_or(|o| o.fill(**id)))
    {
        if let (Some(f), Some(shape)) = (ed.doc.fill(*id), shapes.get(id)) {
            own_fill(ed, patterns, s, (*id, f), &shape.region, d);
        }
    }
    let copy_fills = |under: bool, d: &mut Drawing| {
        for c in copies
            .iter()
            .filter(|c| c.fill.under == under && !(s.cad && s.inserts))
            .filter(|c| !s.out.copy(c.instance))
            .filter(|c| s.only.is_none_or(|o| o.instances.contains(&c.instance)))
        {
            let look = s.thing(|l| l.copies.get(&c.instance));
            let from = d.items.len();
            fill(ed, patterns, s, (&c.fill, look), &c.region, d);
            s.together(d, from, |g| g.copies.get(&c.instance));
        }
    };
    // (Those under the curves under copies' fills beneath those curves.)
    copy_fills(true, d);
    under_curves(ed, s, ed.doc.instances().map(|(id, _)| id), d);
    copy_fills(false, d);
}

/// What a solid fill with no colour of its own, or its layer's, prints in: a mid grey.
pub const DEFAULT_FILL: Rgb = Rgb([0x80, 0x88, 0x94]);

/// A fill of the drawing's own as printed: not one the view hides, and of joined walls' only
/// the part of those it doesn't.
fn own_fill(
    ed: &Editor,
    patterns: &PatternLibrary,
    s: &Space,
    (id, f): (drift_core::FillId, &drift_core::Fill),
    region: &drift_geom::regions::Region,
    d: &mut Drawing,
) {
    if s.out.fill(id) {
        return;
    }
    let look = s.thing(|l| l.fills.get(&id));
    // (Of joined walls picked in part, what isn't picked is as good as hidden.)
    let cut = s.only.is_some_and(|o| o.cut.contains(&id));
    let hides = |e| s.out.hides(e) || (cut && s.only.is_some_and(|o| !o.entities.contains(&e)));
    let left = (cut || s.out.cuts(id)).then(|| {
        let (outer, holes) = ed.doc.poche_outline(id)?;
        let faces = drift_geom::walls::regen::faces(&ed.doc);
        drift_geom::walls::regen::poche_without(&ed.doc, (outer, &holes), region, &hides, &|e| {
            faces.get(&e).copied()
        })
    });
    let from = d.items.len();
    match left.flatten() {
        Some(parts) => {
            for part in &parts {
                fill(ed, patterns, s, (f, look), part, d);
            }
        }
        None => fill(ed, patterns, s, (f, look), region, d),
    }
    for it in &mut d.items[from..] {
        let on = s.layer_name(f.layer, &it.layer, |o| o.fills.contains(&id));
        if on != it.layer {
            it.layer = on.to_owned();
        }
    }
    s.together(d, from, |g| g.fills.get(&id));
}

/// A fill or hatch as printed, with how the view has it look.
fn fill(
    ed: &Editor,
    patterns: &PatternLibrary,
    s: &Space,
    (fill, look): (&drift_core::Fill, Option<&LayerLook>),
    region: &drift_geom::regions::Region,
    d: &mut Drawing,
) {
    if !s.fills {
        return;
    }
    // (A symbol on a sheet is on none.)
    let layer = ed.doc.layer(fill.layer).filter(|_| !s.no_layer);
    let layer = layer.map(|l| s.look(fill.layer, l).clone());
    if layer.as_ref().is_some_and(|l| !s.draws(fill.layer, l)) {
        return;
    }
    let layer_name = layer.as_ref().map_or("0".to_owned(), |l| l.name.clone());
    let own = fill.color.or(layer.as_ref().and_then(|l| l.fill_colour()));
    let own = look.and_then(|l| l.color).or(own);
    if s.cad {
        cad_fill(patterns, s, fill, region, own, &layer_name, d);
        return;
    }
    let style = drift_core::FillStyle {
        color: own,
        ..drift_core::FillStyle::of(fill)
    };
    // Only the part the view shows (#345): the limit counts what will be drawn, so a big
    // hatch seen in part isn't a tint. The window still crops it (#258).
    let from = d.items.len();
    paint_area(
        patterns,
        &style,
        region,
        (s, s.world_window()),
        &layer_name,
        d,
    );
    for it in &mut d.items[from..] {
        it.pen = s.on_layer(fill.layer, it.pen);
        it.pen.halftone |= look.is_some_and(|l| l.halftone);
    }
}

/// `region` (in `s`'s world) filled in `style`, whose colour is worked out already (`None`:
/// grey for a solid, the ink for a hatch), as it prints on `layer`. A hatch is drawn within
/// `window` alone.
fn paint_area(
    patterns: &PatternLibrary,
    style: &drift_core::FillStyle,
    region: &drift_geom::regions::Region,
    space: (&Space, Option<Bounds>),
    layer: &str,
    d: &mut Drawing,
) {
    let from = d.items.len();
    paint_area_items(patterns, style, region, space, layer, d);
    // What a hatch is drawn with is marked as its hatching.
    if matches!(style.kind, FillKind::Hatch(_)) {
        for it in d.items.iter_mut().skip(from) {
            it.hatch = true;
        }
    }
}

/// [`paint_area`]'s items.
fn paint_area_items(
    patterns: &PatternLibrary,
    style: &drift_core::FillStyle,
    region: &drift_geom::regions::Region,
    (s, window): (&Space, Option<Bounds>),
    layer: &str,
    d: &mut Drawing,
) {
    // Within the output's tolerance on the page.
    let tol = drift_core::tolerance::FLATTEN_MM / s.k;
    let rings: Vec<Vec<DVec2>> = std::iter::once(&region.outer)
        .chain(&region.holes)
        .map(|lp| lp.polygon(tol).into_iter().map(|p| s.at(p)).collect())
        .collect();
    let triangles: Vec<[DVec2; 3]> = drift_edit::fills::tessellate(region, tol)
        .map(|(v, idx)| {
            idx.as_chunks::<3>()
                .0
                .iter()
                .map(|t| t.map(|i| s.at(v[i as usize])))
                .collect()
        })
        .unwrap_or_default();
    let solid = |color: Rgb, d: &mut Drawing| {
        d.items.push(item(
            layer,
            Pen::new(0.0).with_color(color),
            Prim::Fill {
                rings: rings.clone(),
                triangles: triangles.clone(),
                mask: false,
            },
            s.clip,
        ));
    };
    match &style.kind {
        // White paper, kept as it is whatever recolours the drawing (a mask).
        FillKind::Paper => d.items.push(item(
            layer,
            Pen::new(0.0).with_color(PAPER),
            Prim::Fill {
                rings: rings.clone(),
                triangles: triangles.clone(),
                mask: true,
            },
            s.clip,
        )),
        FillKind::Solid => {
            solid(
                on_paper(style.color.unwrap_or(DEFAULT_FILL), style.opacity),
                d,
            );
        }
        FillKind::Hatch(h) => {
            if let Some(bg) = h.background {
                solid(bg, d);
            }
            let color = style.color.unwrap_or(Pen::BLACK);
            let Some(pattern) = patterns.get(&h.pattern) else {
                solid(on_paper(color, LIGHT_FILL), d);
                return;
            };
            let placement = Placement {
                scale: h.scale * if h.model { 1.0 } else { s.n },
                angle: h.angle,
                origin: h.origin,
            };
            let width = style.weight.map_or(HAIRLINE, |w| w.mm().max(HAIRLINE));
            let pen = Pen::new(width).with_color(color);
            if patterns.keeps_whole() && drift_draft::swatch::tile_size(pattern).is_some() {
                // The area and the pattern as they lie on the page.
                let onto = drift_core::Instance {
                    angle: s.turn.degrees(),
                    scale: s.k,
                    ..drift_core::Instance::new(Default::default(), s.at(DVec2::ZERO))
                };
                let placement = Placement {
                    scale: placement.scale * s.k,
                    angle: placement.angle + s.turn.degrees(),
                    origin: s.at(placement.origin),
                };
                let hatch = HatchPrim {
                    region: region.placed(&onto),
                    pattern: Some((pattern.clone(), placement)),
                    opacity: 1.0,
                    paper: false,
                    whole: true,
                };
                d.items
                    .push(item(layer, pen, Prim::Hatch(Box::new(hatch)), s.clip));
                return;
            }
            let hatching = drift_draft::hatch(region, pattern, &placement, window, HATCH_LIMIT);
            if hatching.truncated {
                solid(on_paper(color, LIGHT_FILL), d);
                return;
            }
            for [a, b] in hatching.segments {
                d.items
                    .push(item(layer, pen, Prim::Line(s.at(a), s.at(b)), s.clip));
            }
            for a in hatching.arcs {
                let (center, radius) = (s.at(a.center), a.radius * s.k);
                let prim = if a.is_circle() {
                    Prim::Circle { center, radius }
                } else {
                    Prim::Arc {
                        center,
                        radius,
                        start: a.start + s.turn.radians(),
                        sweep: a.sweep,
                    }
                };
                d.items.push(item(layer, pen, prim, s.clip));
            }
        }
    }
}

/// A fill or hatch for CAD: kept as an area, its true colour and opacity (not faded on
/// paper), a hatch over its background colour if it has one. A pattern Drift doesn't have
/// is a light solid fill, as on paper.
fn cad_fill(
    patterns: &PatternLibrary,
    s: &Space,
    fill: &drift_core::Fill,
    region: &drift_geom::regions::Region,
    own: Option<Rgb>,
    layer: &str,
    d: &mut Drawing,
) {
    let mut area = |pen: Pen, pattern, opacity| {
        // (A viewport shows what is under a fill that lets it through, and plots it as strong as
        // it is: with sheets, it is the tint they print.)
        #[cfg(feature = "dwg")]
        let (pen, opacity) = match s.apart {
            Some(_) if opacity < 1.0 => (pen.with_color(on_paper(pen.color, opacity)), 1.0),
            _ => (pen, opacity),
        };
        let prim = Prim::Hatch(Box::new(HatchPrim {
            region: region.clone(),
            pattern,
            opacity,
            paper: matches!(fill.kind, FillKind::Paper),
            whole: false,
        }));
        d.items.push(item(layer, pen, prim, s.clip));
    };
    match &fill.kind {
        FillKind::Paper => area(Pen::new(0.0).with_color(PAPER), None, 1.0),
        FillKind::Solid => area(
            Pen::new(0.0).with_color(own.unwrap_or(DEFAULT_FILL)),
            None,
            fill.opacity,
        ),
        FillKind::Hatch(h) => {
            if let Some(bg) = h.background {
                area(Pen::new(0.0).with_color(bg), None, 1.0);
            }
            let color = own.unwrap_or(Pen::BLACK);
            match patterns.get(&h.pattern) {
                Some(pattern) => {
                    let placement = Placement {
                        scale: h.scale * if h.model { 1.0 } else { s.n },
                        angle: h.angle,
                        origin: h.origin,
                    };
                    let width = fill.weight.map_or(HAIRLINE, |w| w.mm().max(HAIRLINE));
                    area(
                        Pen::new(width).with_color(color),
                        Some((pattern.clone(), placement)),
                        1.0,
                    );
                }
                None => area(Pen::new(0.0).with_color(color), None, LIGHT_FILL),
            }
        }
    }
}

/// A block's fills in its own coordinates, as a copy on `layer` draws them (for CAD, where
/// they go in the block's definition): each fills the area of the block's curves around its
/// seed. On layer 0, as the block's curves are, so they take the copy's layer.
/// What a block's definition is called in a CAD file when drawn with `set`: the block's
/// name, and for a set of values its name too (or its number, for values typed on a copy).
fn block_def_name(block: &drift_core::Block, set: u32) -> String {
    match block.sets.get(&set) {
        Some(s) if !s.name.is_empty() => format!("{} - {}", block.name, s.name),
        Some(_) => format!("{} - {set}", block.name),
        None => block.name.clone(),
    }
}

fn block_fills(
    ed: &Editor,
    patterns: &PatternLibrary,
    s: &Space,
    items: &[drift_core::BlockItem],
    fills: &[drift_core::Fill],
    layer: LayerId,
    under: bool,
) -> Vec<Item> {
    // (Less what the copy's values hide.)
    if !fills.iter().any(|f| f.under == under && !f.hidden) {
        return Vec::new();
    }
    let areas = drift_edit::blocks::ItemAreas::of(items);
    // A fill in its layer's colour takes its copy's ("by block"), when the layer has no
    // fill colour of its own.
    let follows = ed.doc.layer(layer).is_some_and(|l| l.fill_color.is_none());
    let mut out = Vec::new();
    for f in fills.iter().filter(|f| f.under == under && !f.hidden) {
        if let Some(region) = areas.at(f) {
            let mut d = Drawing::new(DVec2::ZERO);
            let by_block = follows && f.color.is_none() && f.kind != FillKind::Paper;
            let f = drift_core::Fill { layer, ..f.clone() };
            fill(ed, patterns, s, (&f, None), region, &mut d);
            out.extend(d.items.into_iter().map(|mut it| {
                it.layer = "0".into();
                it.pen.by_block.color = by_block;
                it
            }));
        }
    }
    out
}

/// Centre marks and centre lines.
fn centre_lines(ed: &Editor, s: &Space, d: &mut Drawing) {
    if !s.kinds.centres {
        return;
    }
    let pen = Pen::new(THIN).with_type(LineType::Center);
    let on_sheets = |id| {
        ed.doc
            .shown(drift_core::AnnotationRef::Annotation(id))
            .sheets
    };
    let in_view = |id| s.has(&ed.doc, drift_core::AnnotationRef::Annotation(id));
    for (_, a) in ed
        .doc
        .annotations()
        .filter(|(id, _)| on_sheets(*id) && in_view(*id))
    {
        if s.leaves_out(&ed.doc, &a.entities()) {
            continue;
        }
        for (p, q) in notes::centre_segments(&ed.doc, a) {
            d.items.push(item(
                ANNOTATION_LAYER,
                pen,
                Prim::Line(s.at(p), s.at(q)),
                s.clip,
            ));
        }
    }
}

fn print_colors() -> AnnotationColors {
    let black = Color32::BLACK;
    AnnotationColors {
        normal: black,
        hovered: black,
        selected: black,
        conflict: black,
        preview: black,
        driven: black,
        text_background: Color32::WHITE,
        glyph_background: Color32::WHITE,
    }
}

/// The virtual screen a space's annotations are laid out on: points sized for paper at 1 : n,
/// centred on its world origin.
fn anno_space(s: &Space) -> annotations::AnnoSpace {
    let map = ScreenMap {
        rect: egui::Rect::from_center_size(Pos2::ZERO, egui::vec2(1.0, 1.0)),
        camera: Camera {
            turn: s.turn,
            center: s.world,
            scale: f64::from(PT_PER_MM) / s.n,
        },
    };
    // Laid out as on paper: text at its cap height, labels at their paper distance.
    let mut space = annotations::AnnoSpace::sheet(&map, s.n);
    if let Some(n) = s.labels {
        space.world_per_paper = n;
    }
    // CAD model space (written with inserts) has no paper to cut text out of.
    space.knockout = !s.inserts;
    space.window = s.world_window().map(|crop| annotations::Window {
        crop,
        round: s.round,
    });
    space
}

/// Whether annotation `id` is drawn by where it shows and the view it is in (its kind's switch
/// and its layers apart).
fn shows(doc: &drift_core::Document, s: &Space, id: drift_core::AnnotationId) -> bool {
    let r = drift_core::AnnotationRef::Annotation(id);
    doc.shown(r).sheets && s.has(doc, r)
}

/// The grid lines a view's crop would cut a bubble off, each as it is drawn there: up to its
/// bubble, inside the crop.
fn cut_grids(doc: &drift_core::Document, s: &Space) -> BTreeMap<EntityId, Shape> {
    let space = anno_space(s);
    doc.annotations()
        .filter(|(id, _)| s.notes && shows(doc, s, *id))
        .filter_map(|(id, a)| {
            let drift_core::Annotation::Grid { line, .. } = a else {
                return None;
            };
            let style = doc.draft_style_for(drift_core::AnnotationRef::Annotation(id));
            let [a, b] = notes::grid_shown(doc, a, &style, &space)?.ends;
            let cut = Shape::Line { a, b };
            (doc.shape(*line) != Some(cut)).then_some((*line, cut))
        })
        .collect()
}

/// The marks of the openings the view draws: each in a ring on the side of its wall it doesn't
/// swing to, clear of its sill, upright and as big as a section mark's on the paper.
fn opening_marks(
    ed: &Editor,
    painter: &egui::Painter,
    s: &Space,
    space: &annotations::AnnoSpace,
) -> Vec<notes::Mark> {
    let doc = &ed.doc;
    let font = space.style(&doc.draft_style()).text;
    let r = crate::flags::flag_radius(font);
    let window = s.world_window();
    let mut marks = Vec::new();
    for (id, o) in doc.openings() {
        let (Some(mark), Some(frame), Some((edge, out))) =
            (&o.mark, ed.opening_frame(id), ed.opening_side(id))
        else {
            continue;
        };
        // (On the layer it is drawn on: its own, or its wall's.)
        let on = o.layer.or_else(|| Some(doc.wall(o.wall)?.layer));
        let drawn = on.and_then(|l| Some((l, doc.layer(l)?)));
        if s.out.opening(id) || !drawn.is_some_and(|(id, layer)| s.draws(id, layer)) {
            continue;
        }
        let middle = frame.point(DVec2::new(frame.width, frame.thickness) * 0.5);
        let seen = window.is_none_or(|w| {
            let half = w.size().x * 0.5;
            let inside = middle.cmpge(w.min).all() && middle.cmple(w.max).all();
            inside && !(s.round && middle.distance(w.center()) > half)
        });
        if !seen {
            continue;
        }
        let out = space.map.way(out) * (1.4 * r);
        let at = space.map.to_screen(edge) + out;
        crate::flags::ring(painter, at, mark, font, &mut marks);
    }
    marks
}

/// Dimensions and notes, drawn through a recorder at the drawing scale and mapped onto the
/// page.
fn annotations(ed: &Editor, painter: &egui::Painter, s: &Space, d: &mut Drawing) {
    note_fonts_known(ed);
    let doc = &ed.doc;
    let space = anno_space(s);
    let (map, pt_per_world) = (&space.map, space.map.camera.scale);
    let recorder = Recorder::new(painter);
    let colors = print_colors();
    // Laid out first, so dimensions on one line are drawn as one chain (#781).
    let mut dims: Vec<annotations::DimLayout> = Vec::new();
    // The ends of those of offsets' distances, which are of no constraint.
    let mut gaps: BTreeMap<usize, crate::cad_dims::Own> = BTreeMap::new();
    for (id, c) in doc.constraints() {
        // In a view of the drawing's on a sheet, by the rule the drawing has for it (as label
        // offsets from older files are read by); elsewhere (a model export, or the page a
        // drawing without sheets prints on, through a view it doesn't keep), by the space's
        // own settings.
        let prints = match s.view.filter(|v| doc.view(*v).is_some()) {
            Some(v) => s.dimensions && doc.view_could_print_with(v, id, s.out),
            None => {
                s.dimensions
                    && doc.shown(drift_core::AnnotationRef::Dimension(id)).sheets
                    && !s.leaves_out(doc, &c.entities().collect::<Vec<_>>())
            }
        };
        if !c.is_dimension() || !prints || !s.has(doc, drift_core::AnnotationRef::Dimension(id)) {
            continue;
        }
        if let Some(layout) = annotations::layout_dimension(
            painter,
            doc,
            Some(id),
            c,
            space.placement(doc, id).or_else(|| {
                // One that isn't placed is as far off as its text's size asks, but never
                // nearer than on the drawing for text drawn smaller here.
                let pt = f64::from(PT_PER_MM) / s.labels?.max(s.n);
                Some(annotations::default_offset(doc, c, pt))
            }),
            &space,
        ) {
            dims.push(layout);
        }
    }
    // Walls' thickness dimensions and offsets' distances, as on screen.
    for (_, q) in doc.property_dims().filter(|_| s.dimensions) {
        let layout = if let Some((c, at)) = drift_edit::walls::thickness_dimension(doc, q) {
            if s.leaves_out(doc, &c.entities().collect::<Vec<_>>()) {
                continue;
            }
            annotations::layout_dimension(painter, doc, None, &c, Some(at), &space)
        } else if let Some(gap) = drift_edit::offsets::distance_dimension(doc, q) {
            let pieces: Vec<_> = q
                .target
                .offset()
                .and_then(|x| doc.offset(x))
                .map(|o| o.made.curves.values().copied().collect())
                .unwrap_or_default();
            if s.leaves_out(doc, &pieces) {
                continue;
            }
            let layout = annotations::layout_gap(painter, doc, &gap, &space);
            if layout.is_some() {
                gaps.insert(dims.len(), crate::cad_dims::Own::Gap([gap.from, gap.to]));
            }
            layout
        } else if let Some(a) = q.target.array().and_then(|a| doc.array(a)) {
            // (Left out with its source, block copies and all.)
            if (a.source.is_empty() || s.leaves_out(doc, &a.source))
                && a.blocks.iter().all(|i| s.out.copy(*i))
            {
                continue;
            }
            if let Some(gap) = drift_edit::array_dims::row_dimension(doc, q) {
                let layout = annotations::layout_gap(painter, doc, &gap, &space);
                if layout.is_some() {
                    gaps.insert(dims.len(), crate::cad_dims::Own::Gap([gap.from, gap.to]));
                }
                layout
            } else if let Some(sweep) = drift_edit::array_dims::ring_dimension(doc, q) {
                let layout = annotations::layout_sweep(painter, doc, &sweep, &space);
                if layout.is_some() {
                    gaps.insert(dims.len(), crate::cad_dims::Own::Sweep(sweep));
                }
                layout
            } else {
                None
            }
        } else {
            None
        };
        dims.extend(layout);
    }
    crate::dim_merge::merge_lined_up(&mut dims, |_, l| {
        (
            l.driven,
            l.id.and_then(|id| {
                doc.style_override(drift_core::AnnotationRef::Dimension(id))
                    .color
            }),
        )
    });
    let to_page = |p: Pos2| s.at(map.to_world(p));
    let len = |v: f32| f64::from(v) / pt_per_world * s.k;
    if s.cad {
        d.dims.style = doc.draft_style();
        d.dims.units = doc.units();
    }
    // (Each onto the page by itself, so CAD knows which of the items are its.)
    for (k, layout) in dims.iter().enumerate() {
        let from = d.items.len();
        annotations::paint_dimension(&recorder, layout, AnnotationState::Normal, &colors);
        push_recorded(recorder.take(), &to_page, &len, s.clip, d);
        if s.cad {
            let items = from..d.items.len();
            let dim = crate::cad_dims::dimension(doc, layout, gaps.get(&k).copied(), &space, items);
            d.dims.push(dim);
        }
    }
    for layout in notes::layout_annotations(painter, doc, &space) {
        let style =
            space.style(&doc.draft_style_for(drift_core::AnnotationRef::Annotation(layout.id)));
        // Ordinates are dimensions; centre marks are linework, and always drawn.
        let shown = match doc.annotation(layout.id) {
            Some(drift_core::Annotation::Ordinate { .. }) => s.dimensions && s.kinds.dimensions,
            Some(drift_core::Annotation::Note { .. }) => s.notes && s.kinds.notes,
            Some(
                drift_core::Annotation::HoleCallout { .. }
                | drift_core::Annotation::ChamferCallout { .. },
            ) => s.notes && s.kinds.callouts,
            Some(
                drift_core::Annotation::Section { .. } | drift_core::Annotation::Elevation { .. },
            ) => s.notes && s.kinds.marks,
            Some(drift_core::Annotation::Spot { .. }) => s.notes && s.kinds.levels,
            // (On a layer that doesn't print, its line isn't there to name.)
            Some(drift_core::Annotation::Grid { line, .. }) => {
                s.notes
                    && s.kinds.grids
                    && doc
                        .get(*line)
                        .filter(|e| e.style != LineKind::Construction || s.construction)
                        .and_then(|e| Some((e, doc.layer(e.layer)?)))
                        .is_some_and(|(e, layer)| {
                            s.draws(e.layer, layer) && stroked(e.appearance, s.look(e.layer, layer))
                        })
            }
            _ => s.kinds.centres,
        };
        if !shown
            || !shows(doc, s, layout.id)
            || doc
                .annotation(layout.id)
                .is_some_and(|a| s.leaves_out(doc, &a.shown_with()))
        {
            continue;
        }
        let from = d.items.len();
        notes::paint_annotation(&recorder, &layout, AnnotationState::Normal, &colors, &style);
        push_recorded(recorder.take(), &to_page, &len, s.clip, d);
        if s.cad
            && let Some(drift_core::Annotation::Ordinate { .. }) = doc.annotation(layout.id)
        {
            let items = from..d.items.len();
            d.dims
                .push(crate::cad_dims::ordinate(doc, &layout, &space, items));
        }
    }
    if s.opening_marks {
        let marks = opening_marks(ed, painter, s, &space);
        notes::paint_marks(&recorder, &marks, colors.normal, colors.text_background);
        push_recorded(recorder.take(), &to_page, &len, s.clip, d);
    }
    d.layer(LayerInfo {
        name: ANNOTATION_LAYER.into(),
        color: Pen::BLACK,
        width: THIN,
        line_type: LineType::Continuous,
    });
}

/// A sheet's own annotations (#432), on the page: laid out on the paper at full size (each
/// dimension through its viewport, each note in paper space) by the code that lays them out
/// on screen, and never clipped to a view's frame. They are above everything else.
///
/// They go in the sheet's drawing order: unless they have been arranged, fills under lines
/// under notes and dimensions (a note's mask hides a line behind its text). Lines and fills
/// are each in their own weight, dashes and colour; what a recorder drew is thin and solid.
fn sheet_annotations(
    ed: &Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    sheet: &Sheet,
    facts: std::rc::Rc<drift_edit::legends::SheetFacts>,
    d: &mut Drawing,
) {
    note_fonts_known(ed);
    if sheet.annotations.is_empty() {
        return;
    }
    // The paper as a screen: a point per paper mm at 96 dpi, the origin at its middle.
    let pt = f64::from(PT_PER_MM);
    let paper = ScreenMap {
        rect: egui::Rect::from_center_size(Pos2::ZERO, egui::vec2(1.0, 1.0)),
        camera: Camera {
            turn: Default::default(),
            center: DVec2::ZERO,
            scale: pt,
        },
    };
    let colors = print_colors();
    let doc = &ed.doc;
    let arrow_size = doc.draft_style().arrow_size;
    let to_page = |p: Pos2| paper.to_world(p);
    let len = |v: f32| f64::from(v) / pt;
    let lines = |prims: Vec<(Pen, Prim)>, d: &mut Drawing| {
        for (pen, prim) in prims.into_iter().filter(|(_, p)| prim_is_finite(p)) {
            d.items.push(item(ANNOTATION_LAYER, pen, prim, None));
        }
    };
    let on = crate::sheet_notes::SheetFields::of(doc, sheet).with_facts(facts);
    // (Laid out together, so dimensions on one line are drawn as one chain.)
    for layout in crate::sheet_notes::layout_sheet_annotations_typing(painter, &on, &paper, None) {
        match sheet.annotations.get(&layout.id) {
            Some(SheetAnnotation::Line { shape, pen, ends }) => {
                lines(
                    crate::sheet_lines::page_prims(shape, pen, *ends, arrow_size),
                    d,
                );
            }
            Some(SheetAnnotation::Region {
                shape,
                fill,
                outline,
            }) => {
                sheet_region(patterns, sheet, shape, fill, d);
                if let Some(pen) = outline {
                    let none = [drift_core::LeaderEnd::None; 2];
                    lines(
                        crate::sheet_lines::page_prims(shape, pen, none, arrow_size),
                        d,
                    );
                }
            }
            Some(SheetAnnotation::Cloud(c)) => lines(crate::sheet_clouds::prims(doc, sheet, c), d),
            Some(SheetAnnotation::Table(t)) => {
                use crate::sheet_tables as tables;
                let (texts, boxes) = (tables::texts(&on, t), tables::boxes(&on, t));
                let height = tables::text_height(doc, t);
                drift_draft::table::draw_table(&texts, &boxes, height, ANNOTATION_LAYER, d);
                legend_swatches(ed, patterns, &tables::swatches(&on, t, &boxes), d);
            }
            Some(SheetAnnotation::Symbol { what, at, angle }) => {
                if let drift_core::PaperSymbol::Block { block, scale } = *what {
                    let ink = drift_core::Layer {
                        color: None,
                        weight: drift_core::LineWeight(25),
                        line_type: LineType::Continuous,
                        ..drift_core::Layer::new("0")
                    };
                    let as_drawn = (block, drift_core::blocks::AS_DRAWN);
                    block_symbol(ed, patterns, as_drawn, &ink, (*at, *angle, scale), d);
                } else {
                    let scale = crate::sheet_symbols::view_scale(doc, sheet, what);
                    lines(
                        crate::sheet_symbols::prims(doc, what, *at, *angle, scale),
                        d,
                    );
                }
            }
            _ => {
                let recorder = Recorder::new(painter);
                layout.paint(&recorder, AnnotationState::Normal, &colors);
                push_recorded(recorder.take(), &to_page, &len, None, d);
            }
        }
    }
    d.layer(LayerInfo {
        name: ANNOTATION_LAYER.into(),
        color: Pen::BLACK,
        width: THIN,
        line_type: LineType::Continuous,
    });
}

/// A sheet's paper to draw on, `k` paper mm to a unit of what is drawn; a pattern at its size
/// on paper is one there.
fn paper_space(out: &LeftOut, k: f64) -> Space<'_> {
    Space {
        world: DVec2::ZERO,
        page: DVec2::ZERO,
        k,
        n: 1.0 / k,
        labels: None,
        clip: None,
        inserts: false,
        cad: false,
        dimensions: false,
        notes: false,
        construction: false,
        out,
        thing_looks: None,
        view: None,
        only: None,
        no_layer: false,
        round: false,
        grids: None,
        groups: None,
        looks: None,
        fills: true,
        texts: true,
        opening_marks: false,
        kinds: Annotated::ALL,
        turn: drift_core::QuarterTurn::None,
        #[cfg(feature = "dwg")]
        apart: None,
    }
}

/// A filled area of the paper, its pattern at its size on paper. Only what is on the paper
/// is hatched.
fn sheet_region(
    patterns: &PatternLibrary,
    sheet: &Sheet,
    shape: &drift_core::PaperShape,
    fill: &drift_core::FillStyle,
    d: &mut Drawing,
) {
    let Some(region) = crate::sheet_lines::region_of(shape) else {
        return;
    };
    let paper = paper_space(&NOTHING, 1.0);
    let page = Bounds {
        min: DVec2::ZERO,
        max: sheet.size(),
    };
    paint_area(
        patterns,
        fill,
        &region,
        (&paper, Some(page)),
        ANNOTATION_LAYER,
        d,
    );
}

/// What a recorder drew, as page items on the annotation layer: `to_page` takes its screen
/// points to the page and `len` its screen lengths to page mm.
fn push_recorded(
    recorded: Vec<Recorded>,
    to_page: &dyn Fn(Pos2) -> DVec2,
    len: &dyn Fn(f32) -> f64,
    clip: Option<Bounds>,
    d: &mut Drawing,
) {
    let pen = Pen::new(THIN);
    let paper_pen = Pen {
        color: drift_core::Rgb([255, 255, 255]),
        ..pen
    };
    // Where the last text written ends.
    let mut line: Option<DVec2> = None;
    // Where the line of a note being written a piece at a time starts among the items: at a view's
    // edge it is there whole or not at all, as other text is.
    let mut row: Option<usize> = None;
    for r in recorded {
        if let Recorded::Text { piece: Some(p), .. } = &r {
            if p.starts {
                keep_whole(&mut row, clip, d);
            }
            row.get_or_insert(d.items.len());
        } else {
            keep_whole(&mut row, clip, d);
        }
        let paper_text = matches!(r, Recorded::Text { paper: true, .. });
        let pen = match &r {
            Recorded::Weighted(_, w) => Pen::new(crate::annotations::printed_mm(*w)),
            _ => pen,
        };
        let prim = match r {
            Recorded::Line(points, _) | Recorded::Weighted(points, _) => {
                let points: Vec<DVec2> = points.into_iter().map(to_page).collect();
                if points.len() == 2 {
                    Prim::Line(points[0], points[1])
                } else {
                    Prim::Polyline {
                        points,
                        closed: false,
                    }
                }
            }
            Recorded::Polygon(points) => {
                let ring: Vec<DVec2> = points.into_iter().map(to_page).collect();
                let triangles = (1..ring.len().saturating_sub(1))
                    .map(|k| [ring[0], ring[k], ring[k + 1]])
                    .collect();
                Prim::Fill {
                    rings: vec![ring],
                    triangles,
                    mask: false,
                }
            }
            Recorded::Mask(points) => Prim::Fill {
                rings: vec![points.into_iter().map(to_page).collect()],
                triangles: Vec::new(),
                mask: true,
            },
            Recorded::Band { outer, hole } => {
                // Paper in the hole (over what is under it), and the band round it filled
                // with the hole left open: a ring of rings for outputs that fill by rule, and
                // its triangles for those that can't leave a hole.
                let triangles = crate::flags::band_triangles(&outer, &hole)
                    .into_iter()
                    .map(|t| t.map(to_page))
                    .collect();
                let hole: Vec<DVec2> = hole.into_iter().map(to_page).collect();
                let paper = Prim::Fill {
                    rings: vec![hole.clone()],
                    triangles: Vec::new(),
                    mask: true,
                };
                if prim_is_finite(&paper) {
                    d.items.push(item(ANNOTATION_LAYER, pen, paper, clip));
                }
                Prim::Fill {
                    rings: vec![outer.into_iter().map(to_page).collect(), hole],
                    triangles,
                    mask: false,
                }
            }
            Recorded::Dot(at, r) => {
                let c = to_page(at);
                let r = len(r);
                let ring: Vec<DVec2> = (0..12)
                    .map(|k| c + DVec2::from_angle(f64::from(k) * std::f64::consts::TAU / 12.0) * r)
                    .collect();
                let triangles = (1..ring.len() - 1)
                    .map(|k| [ring[0], ring[k], ring[k + 1]])
                    .collect();
                Prim::Fill {
                    rings: vec![ring],
                    triangles,
                    mask: false,
                }
            }
            Recorded::Text {
                baseline,
                angle,
                size,
                text,
                bold,
                italic,
                paper: _,
                piece,
            } => {
                // Screen angles turn clockwise (y down); page angles counter-clockwise.
                let angle = -f64::from(angle);
                let crate::annotations::Piece {
                    font,
                    joined,
                    underline,
                    ..
                } = piece.unwrap_or_default();
                let style = notes::page_style(font.as_ref(), bold, italic);
                let height = len(size) * notes::page_cap(font.as_ref());
                let wide =
                    |t: &str| drift_draft::page::line_width_in(t, height, style, font.as_ref());
                // The pieces of a line follow each other as wide as they are on the page.
                let start = match line {
                    Some(next) if joined => next,
                    _ => to_page(baseline),
                };
                let along = DVec2::from_angle(angle);
                line = Some(start + along * wide(&text));
                let letters = text.trim_start();
                let at = start + along * wide(&text[..text.len() - letters.len()]);
                let letters = letters.trim_end().to_owned();
                let rule = underline.and_then(|on| notes::underlined(&text, on, &wide));
                if let Some(ends) = rule {
                    let down = along.perp() * (len(size) * f64::from(notes::UNDERLINE));
                    let [a, b] = ends.map(|x| start + along * x - down);
                    let rule = Prim::Line(a, b);
                    if prim_is_finite(&rule) {
                        d.items.push(item(ANNOTATION_LAYER, pen, rule, clip));
                    }
                }
                let whole = !joined && underline.is_none();
                Prim::Text {
                    at: if whole { start } else { at },
                    height,
                    angle,
                    align: Align::Left,
                    // (A line of its own is written as it always was, spaces and all.)
                    text: if whole { text } else { letters },
                    style,
                    font,
                }
            }
        };
        // (Nothing that isn't a number reaches a page: a place too far off to draw exactly
        // is left out rather than written as `inf` or `NaN`.)
        // Text cut out of a solid mark is written in the paper's colour.
        let pen = if paper_text { paper_pen } else { pen };
        let blank = matches!(&prim, Prim::Text { text, .. } if text.is_empty());
        if prim_is_finite(&prim) && !blank {
            d.items.push(item(ANNOTATION_LAYER, pen, prim, clip));
        }
    }
    keep_whole(&mut row, clip, d);
}

/// The line of text from `row` on, all of it if any is in `clip`, or none.
fn keep_whole(row: &mut Option<usize>, clip: Option<Bounds>, d: &mut Drawing) {
    let (Some(from), Some(clip)) = (row.take(), clip) else {
        return;
    };
    let mut all = Bounds::EMPTY;
    for it in d.items.iter().skip(from) {
        if let Prim::Text {
            at,
            height,
            angle,
            align,
            text,
            style,
            font,
        } = &it.prim
        {
            let wide = drift_draft::page::line_width_in(text, *height, *style, font.as_ref());
            let b = drift_draft::crop::text_box(*at, *height, *angle, *align, wide);
            all.include(b.min);
            all.include(b.max);
        }
    }
    if all.intersects(&clip) {
        for it in d.items.iter_mut().skip(from) {
            it.clip = None;
        }
    } else {
        d.items.truncate(from);
    }
}

/// Have the drawing's own font and its notes' at hand, for measuring its notes and dimensions
/// as they print.
pub(crate) fn fonts_known(ed: &Editor) {
    drift_draft::font::set_drawing_font(ed.drawing_font());
    note_fonts_known(ed);
}

/// Have the fonts notes have of their own at hand, bold ones too.
fn note_fonts_known(ed: &Editor) {
    for font in ed.doc.note_fonts() {
        ed.ensure_text_font(font, true);
    }
}

/// Whether every number of an annotation's page item is finite.
fn prim_is_finite(prim: &Prim) -> bool {
    match prim {
        Prim::Line(a, b) => a.is_finite() && b.is_finite(),
        Prim::Polyline { points, .. } => points.iter().all(|p| p.is_finite()),
        Prim::Fill {
            rings, triangles, ..
        } => {
            rings.iter().flatten().all(|p| p.is_finite())
                && triangles.iter().flatten().all(|p| p.is_finite())
        }
        Prim::Text {
            at, height, angle, ..
        } => at.is_finite() && height.is_finite() && angle.is_finite(),
        Prim::Circle { center, radius } => center.is_finite() && radius.is_finite(),
        Prim::Arc {
            center,
            radius,
            start,
            sweep,
        } => center.is_finite() && radius.is_finite() && start.is_finite() && sweep.is_finite(),
        _ => true,
    }
}

/// Everything in the view: the drawing stacked as the canvas draws it (or every fill under
/// every curve, as the drawing's rules say), then centre lines and annotations.
fn view(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    s: &Space,
    d: &mut Drawing,
) {
    linework(ed, patterns, s, d);
    centre_lines(ed, s, d);
    annotations(ed, painter, s, d);
}

/// The drawing itself, without its annotations.
fn linework(ed: &mut Editor, patterns: &PatternLibrary, s: &Space, d: &mut Drawing) {
    // (With inserts, copies are in blocks, and CAD's groups aren't written.)
    let groups = (!s.inserts).then(|| Groups::of(ed));
    let s = &Space {
        groups: groups.as_ref(),
        ..*s
    };
    if ed.doc.rules().stacked_fills {
        stacked(ed, patterns, s, d);
    } else {
        // (Without a stack the canvas draws every picture under the fills.)
        let placed: Vec<_> = ed.doc.underlays().map(|(id, _)| id).collect();
        pictures(ed, s, placed, d);
        fills(ed, patterns, s, d);
        geometry(ed, patterns, s, d);
    }
}

/// A sheet as printed, with its `views` (from `Document::placed_views`): each view of the
/// sketch at its scale, cropped to its frame (#258), under the views' titles, the border,
/// title block and revision table, in the sheet's colours.
pub fn sheet_drawing(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    sheet: &Sheet,
    views: &[PlacedView],
    number: (usize, usize),
) -> Drawing {
    let mut d = uncropped_sheet(ed, patterns, painter, sheet, views, number);
    d.crop_to_windows();
    d
}

/// [`sheet_drawing`] with each view's whole drawing in it, seen through its frame.
pub(crate) fn uncropped_sheet(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    sheet: &Sheet,
    views: &[PlacedView],
    number: (usize, usize),
) -> Drawing {
    let with = (patterns, painter);
    sheet_with(ed, with, sheet, views, number, &mut |ed, s, _, d| {
        view(ed, patterns, painter, s, d);
    })
}

/// What draws a view on a sheet (see [`sheet_with`]).
type DrawView<'a> = dyn FnMut(&mut Editor, &Space, (usize, bool), &mut Drawing) + 'a;

/// A sheet with whatever `draw` draws of each view: through the space, the view's place among
/// them and whether its own paper is under it already, onto the page so far.
fn sheet_with(
    ed: &mut Editor,
    (patterns, painter): (&PatternLibrary, &egui::Painter),
    sheet: &Sheet,
    views: &[PlacedView],
    number: (usize, usize),
    draw: &mut DrawView,
) -> Drawing {
    let mut d = Drawing::new(sheet.size());
    d.sheet = Some(drift_draft::page::PageName {
        label: match sheet.fields.number.trim() {
            "" => number.0.to_string(),
            n => n.to_owned(),
        },
        title: match crate::app::sheet_editor::sheet_label(sheet).trim() {
            "" => format!("Sheet {}", number.0),
            t => t.to_owned(),
        },
    });
    // The drawing's own font, for everything measured and written from here on.
    d.font = ed.drawing_font();
    drift_draft::font::set_drawing_font(d.font.clone());
    views_onto(ed, sheet, views, draw, &mut d);
    let views_end = d.items.len();
    let imperial = !ed.doc.units().length.is_metric();
    drift_draft::sheet::draw_views(sheet, views, &ed.doc.units(), &mut d);
    // (An unreadable logo was refused when it was chosen; one from a file is skipped.)
    let logo = Some(ed.doc.logo())
        .filter(|svg| !svg.is_empty())
        .and_then(|svg| drift_draft::logo::parse(svg).ok());
    let scale = drift_core::sheets::scale_text(views.iter().map(|v| v.scale), imperial);
    let shown = ed.doc.with_shown_revisions(sheet);
    drift_draft::sheet::draw_frame(
        &shown,
        ed.doc.project(),
        &scale,
        number,
        logo.as_ref(),
        &mut d,
    );
    let id = crate::sheet_notes::sheet_id_of(&ed.doc, sheet);
    let facts = ed.sheet_facts(id.unwrap_or_default(), sheet, &[]);
    sheet_annotations(ed, patterns, painter, sheet, facts, &mut d);
    // The rest in the sheet's colours: what the preview shows is what prints.
    d.set_colours_after(views_end, sheet.colours);
    d.fade_halftones();
    d
}

/// Views of a sheet by themselves, as the sheet has them and where it has them (paper mm):
/// each cropped to its frame, with its callouts, in its colours; without its title or border,
/// the sheet's frame and title block, or the sheet's own annotations. For a picture of a view.
pub fn views_drawing(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    sheet: &Sheet,
    views: &[PlacedView],
) -> Drawing {
    let mut d = Drawing::new(sheet.size());
    d.font = ed.drawing_font();
    drift_draft::font::set_drawing_font(d.font.clone());
    let draw: &mut DrawView = &mut |ed, s, _, d| view(ed, patterns, painter, s, d);
    views_onto(ed, sheet, views, draw, &mut d);
    // (The first view's own paper has nothing under it to cover: without it the page is
    // measured by what the view draws, not by its frame.)
    let paper = |i: &Item| {
        i.layer == drift_draft::sheet::FRAME_LAYER
            && matches!(i.prim, Prim::Fill { mask: true, .. })
    };
    if d.items.first().is_some_and(paper) {
        d.items.remove(0);
    }
    d.fade_halftones();
    d.crop_to_windows();
    d
}

/// Each of `views` onto a sheet's page, as `draw` draws it (see [`sheet_with`]).
fn views_onto(
    ed: &mut Editor,
    sheet: &Sheet,
    views: &[PlacedView],
    draw: &mut DrawView,
    d: &mut Drawing,
) {
    for (i, v) in views.iter().enumerate() {
        let frame = v.frame.bounds();
        let first = d.items.len();
        let papered =
            !(drift_draft::sheet::fills_drawing_area(sheet, frame) || v.clear && !v.is_round());
        if papered {
            // A framed view is a piece of paper of its own: it covers what is under it (unless
            // it is see-through).
            let c = [
                frame.min,
                DVec2::new(frame.max.x, frame.min.y),
                frame.max,
                DVec2::new(frame.min.x, frame.max.y),
            ];
            d.push(
                drift_draft::sheet::FRAME_LAYER,
                Pen::new(0.0),
                Prim::Fill {
                    rings: vec![c.to_vec()],
                    triangles: vec![[c[0], c[1], c[2]], [c[0], c[2], c[3]]],
                    mask: true,
                },
            );
        }
        let looks = Looks::of(&ed.doc, v);
        let out = ed.left_out(&v.hidden_layers, &v.hidden_things);
        let thing_looks =
            (!v.thing_looks.is_empty()).then(|| ed.doc.thing_looks_of(&v.thing_looks, &out));
        let space = Space {
            world: v.center,
            page: frame.center(),
            k: 1.0 / v.scale,
            n: v.scale,
            labels: None,
            clip: Some(frame),
            inserts: false,
            cad: false,
            dimensions: v.dimensions,
            notes: v.notes,
            construction: v.construction,
            out: &out,
            thing_looks: thing_looks.as_ref(),
            view: Some(v.id),
            only: None,
            no_layer: false,
            round: v.is_round(),
            grids: None,
            groups: None,
            looks: looks.as_ref(),
            fills: v.fills,
            texts: v.texts,
            opening_marks: v.opening_marks,
            kinds: Annotated::ALL,
            turn: v.turn,
            #[cfg(feature = "dwg")]
            apart: None,
        };
        let cut = cut_grids(&ed.doc, &space);
        let space = Space {
            grids: Some(&cut),
            ..space
        };
        draw(ed, &space, (i, papered), d);
        if v.is_round() {
            d.push(
                drift_draft::sheet::FRAME_LAYER,
                Pen::new(0.0),
                drift_draft::sheet::round_mask(frame),
            );
        }
        let callouts = ed.doc.detail_callouts(sheet, v);
        drift_draft::sheet::draw_callouts(v, &callouts, d);
        // In its own colours, or the sheet's; and all of it in halftone, if it is.
        let its = d.items.get_mut(first..).unwrap_or_default();
        drift_draft::page::recolour(its, v.colours.unwrap_or(sheet.colours));
        for item in its.iter_mut().filter(|_| v.halftone) {
            item.pen.halftone = true;
        }
    }
}

/// Run `f` (something that prints or exports the drawing) on the drawing as if a block
/// being edited in place had finished, so the block shows once, as it now stands; outside a
/// block edit, on `ed` itself. The edit in `ed` goes on untouched.
pub fn as_finished<R>(ed: &mut Editor, f: impl FnOnce(&mut Editor) -> R) -> R {
    match ed.finished_view() {
        Some(mut finished) => f(&mut finished),
        None => f(ed),
    }
}

/// Model space at true size (world millimetres), for DXF. Annotations are sized for the
/// document's drawing scale, and line type patterns scaled by it.
pub fn model_drawing(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
) -> Drawing {
    full_size(
        ed,
        patterns,
        painter,
        false,
        #[cfg(feature = "dwg")]
        None,
    )
}

/// Model space at full size, as [`model_drawing`]; for `cad` (DWG and DXF R2018) with fills
/// and hatches kept as areas and blocks' fills in their blocks, and what is `apart` for sheets'
/// views on layers of its own.
fn full_size(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    cad: bool,
    #[cfg(feature = "dwg")] apart: Option<&cad_sheets::Apart>,
) -> Drawing {
    let n = ed.doc.draft_style().scale;
    let mut d = Drawing::new(DVec2::ZERO);
    d.line_type_scale = n;
    let space = model_space(
        n,
        cad,
        #[cfg(feature = "dwg")]
        apart,
    );
    linework(ed, patterns, &space, &mut d);
    #[cfg(feature = "dwg")]
    let from = d.items.len();
    centre_lines(ed, &space, &mut d);
    annotations(ed, painter, &space, &mut d);
    #[cfg(feature = "dwg")]
    if let Some(apart) = apart {
        apart.declare(ed, &mut d);
        for it in &mut d.items[from..] {
            it.layer.clone_from(&apart.annotations);
        }
    }
    let b = d.bounds();
    if !b.is_empty() {
        d.size = b.max - b.min;
    }
    d
}

/// Model space at full size: how [`full_size`] puts the drawing on its page.
fn model_space<'a>(
    n: f64,
    cad: bool,
    #[cfg(feature = "dwg")] apart: Option<&'a cad_sheets::Apart>,
) -> Space<'a> {
    Space {
        world: DVec2::ZERO,
        page: DVec2::ZERO,
        k: 1.0,
        n,
        labels: None,
        clip: None,
        inserts: true,
        cad,
        dimensions: true,
        notes: true,
        construction: false,
        out: &NOTHING,
        thing_looks: None,
        view: None,
        only: None,
        no_layer: false,
        round: false,
        grids: None,
        groups: None,
        looks: None,
        fills: true,
        texts: true,
        opening_marks: false,
        kinds: Annotated::ALL,
        turn: drift_core::QuarterTurn::None,
        #[cfg(feature = "dwg")]
        apart,
    }
}

/// A drawing's dimensions, notes, marks and centre lines as the lines and text they are
/// drawn with, at full size (world millimetres), sized for the drawing's own scale: what a
/// drawing that links this one shows of them.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn annotation_items(ed: &Editor, painter: &egui::Painter) -> Vec<Item> {
    let mut d = Drawing::new(DVec2::ZERO);
    let space = model_space(
        ed.doc.draft_style().scale,
        false,
        #[cfg(feature = "dwg")]
        None,
    );
    centre_lines(ed, &space, &mut d);
    annotations(ed, painter, &space, &mut d);
    d.items
}

/// The CAD formats the model exports to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CadFormat {
    /// DWG R2018: AutoCAD 2018 and later, and the programs that read it.
    #[default]
    Dwg,
    /// DXF R2018: the same drawing as the DWG, as text.
    Dxf,
    /// DXF R12, which every program reads: laser cutters, CNC, older software.
    DxfR12,
}

impl CadFormat {
    pub const ALL: [CadFormat; 3] = [CadFormat::Dwg, CadFormat::Dxf, CadFormat::DxfR12];

    pub fn extension(self) -> &'static str {
        match self {
            CadFormat::Dwg => "dwg",
            CadFormat::Dxf | CadFormat::DxfR12 => "dxf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CadFormat::Dwg => "DWG (AutoCAD 2018 and later)",
            CadFormat::Dxf => "DXF (AutoCAD 2018)",
            CadFormat::DxfR12 => "DXF R12 (laser, CNC, older software)",
        }
    }

    /// What the format keeps.
    pub fn hint(self) -> &'static str {
        match self {
            CadFormat::Dwg => {
                "For AutoCAD, BricsCAD, DraftSight and the like: true curves, layers, blocks, \
                 fills and hatches, true colors and line weights"
            }
            CadFormat::Dxf => "The same drawing as the DWG, for programs that read DXF but not DWG",
            CadFormat::DxfR12 => {
                "Lines, arcs and polylines only, which every program reads: curves as fine \
                 polylines, fills as solid triangles, hatches as lines"
            }
        }
    }
}

/// The model at full size as a CAD file, in the document's units (`patterns` up to date
/// with the document's own).
pub fn cad_file(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    format: CadFormat,
) -> Result<Vec<u8>, String> {
    cad_file_noting(ed, patterns, painter, format).map(|(bytes, _)| bytes)
}

/// [`cad_file`], and what to say of what didn't go into it as it is in the drawing.
pub fn cad_file_noting(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    format: CadFormat,
) -> Result<(Vec<u8>, Option<String>), String> {
    let units = drift_io::dxf::DxfUnits::of(&ed.doc.units());
    match format {
        CadFormat::DxfR12 => {
            let d = model_drawing(ed, patterns, painter);
            Ok((drift_io::dxf::write(&d, units).into_bytes(), None))
        }
        #[cfg(feature = "dwg")]
        CadFormat::Dwg | CadFormat::Dxf => {
            let d = cad_drawing(ed, patterns, painter);
            let bytes = if format == CadFormat::Dwg {
                drift_io::cad::write_dwg(&d, units)
            } else {
                drift_io::cad::write_dxf(&d, units)
            }?;
            Ok((bytes, drawn_note(d.dims.drawn)))
        }
        #[cfg(not(feature = "dwg"))]
        _ => Err("this build of Drift writes DXF R12 only".into()),
    }
}

/// The model as [`cad_file_noting`] has it, and with it `sheets` as layouts whose viewports look at
/// it (DWG and DXF R2018; DXF R12 has no layouts).
#[cfg(feature = "dwg")]
pub fn cad_sheets_noting(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    format: CadFormat,
    sheets: &[drift_core::SheetId],
) -> Result<(Vec<u8>, Option<String>), String> {
    if format == CadFormat::DxfR12 || sheets.is_empty() {
        return cad_file_noting(ed, patterns, painter, format);
    }
    cad_sheets::write(ed, patterns, painter, format, sheets)
}

/// What to say of `n` dimensions that CAD has nothing to hold.
#[cfg(feature = "dwg")]
fn drawn_note(n: usize) -> Option<String> {
    Some(match n {
        0 => return None,
        1 => "1 dimension went out as lines and text: CAD can't hold it as a dimension".into(),
        n => {
            format!("{n} dimensions went out as lines and text: CAD can't hold them as dimensions")
        }
    })
}

/// Model space at full size for CAD (DWG and DXF R2018), as [`model_drawing`] for DXF R12
/// but with fills and hatches kept as areas and blocks' fills in their blocks.
#[cfg(feature = "dwg")]
pub fn cad_drawing(ed: &mut Editor, patterns: &PatternLibrary, painter: &egui::Painter) -> Drawing {
    full_size(ed, patterns, painter, true, None)
}

/// The margin (mm) round a model export's page.
pub const MODEL_MARGIN: f64 = 5.0;

/// Model space at true size (1 : 1) on a page fitted to it with a small margin, for SVG and
/// PDF: what prints of the sketch, or of `only` (the selection), with or without its
/// dimensions and notes. Annotations are sized for the document's drawing scale, as in DXF.
pub fn model_page(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    only: Option<&Scope>,
    annotate: bool,
) -> Drawing {
    let kinds = if annotate {
        Annotated::ALL
    } else {
        Annotated::BARE
    };
    model_page_showing(ed, patterns, painter, only, kinds)
}

/// [`model_page`] with the kinds of annotation chosen one by one (Export PNG's choices).
pub fn model_page_showing(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    only: Option<&Scope>,
    kinds: Annotated,
) -> Drawing {
    let n = ed.doc.draft_style().scale;
    model_page_for(ed, patterns, painter, only, kinds, n)
}

/// [`model_page`] with annotations and line types sized for 1 : `n`.
fn model_page_for(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    only: Option<&Scope>,
    kinds: Annotated,
    n: f64,
) -> Drawing {
    let mut d = Drawing::new(DVec2::ZERO);
    d.font = ed.drawing_font();
    drift_draft::font::set_drawing_font(d.font.clone());
    d.line_type_scale = n;
    let space = Space {
        world: DVec2::ZERO,
        page: DVec2::ZERO,
        k: 1.0,
        n,
        labels: None,
        clip: None,
        inserts: false,
        cad: false,
        dimensions: kinds.dimensions,
        notes: kinds.any_note(),
        construction: false,
        out: &NOTHING,
        thing_looks: None,
        view: None,
        only,
        no_layer: false,
        round: false,
        grids: None,
        groups: None,
        looks: None,
        fills: true,
        texts: true,
        opening_marks: false,
        kinds,
        turn: drift_core::QuarterTurn::None,
        #[cfg(feature = "dwg")]
        apart: None,
    };
    view(ed, patterns, painter, &space, &mut d);
    // Only the layers drawn on, in their order, each a group of its own.
    d.layers
        .retain(|l| d.items.iter().any(|i| i.layer == l.name));
    d.fitted(MODEL_MARGIN)
}

/// A window onto the sketch as a page of `size` mm: world point `center` at the page's
/// centre, at 1 : `scale`, with annotations sized for 1 : `n` and labels where they are in
/// the model (for pictures of the drawing, such as the assistant's renders).
#[allow(clippy::too_many_arguments)]
pub fn view_drawing(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    center: DVec2,
    scale: f64,
    n: f64,
    size: DVec2,
    dimensions: bool,
) -> Drawing {
    let mut d = Drawing::new(size);
    d.font = ed.drawing_font();
    drift_draft::font::set_drawing_font(d.font.clone());
    let space = Space {
        world: center,
        page: size / 2.0,
        k: 1.0 / scale,
        n,
        labels: Some(ed.doc.draft_style().scale),
        clip: None,
        inserts: false,
        cad: false,
        dimensions,
        notes: true,
        construction: false,
        out: &NOTHING,
        thing_looks: None,
        view: None,
        only: None,
        no_layer: false,
        round: false,
        grids: None,
        groups: None,
        looks: None,
        fills: true,
        texts: true,
        opening_marks: false,
        kinds: Annotated::ALL,
        turn: drift_core::QuarterTurn::None,
        #[cfg(feature = "dwg")]
        apart: None,
    };
    view(ed, patterns, painter, &space, &mut d);
    d
}

/// How a PDF of a drawing with no sheets places it (#245).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PdfPlacement {
    /// One A3 sheet with the drawing fitted on it, at the scale that takes.
    #[default]
    Fit,
    /// The drawing at true size (1 : 1) on a page fitted to it with a small margin
    /// ([`MODEL_MARGIN`]), as [`model_page`] with its dimensions and notes, but those sized
    /// for the paper (a drawing set to 1 : 50 doesn't print its text 50 times too big).
    TrueScale,
}

impl PdfPlacement {
    /// The page at 1 : 1 when that is the choice, there are no sheets and there is something
    /// to draw on it.
    pub(crate) fn true_scale_page(
        self,
        ed: &mut Editor,
        patterns: &PatternLibrary,
        painter: &egui::Painter,
    ) -> Option<Drawing> {
        if self != PdfPlacement::TrueScale || ed.doc.sheets().next().is_some() {
            return None;
        }
        let d = model_page_for(ed, patterns, painter, None, Annotated::ALL, 1.0);
        (!d.items.is_empty()).then_some(d)
    }
}

/// Pages made up to print a drawing without sheets are no sheets of its.
pub(crate) fn unnamed(pages: &mut [Drawing]) {
    for d in pages {
        d.sheet = None;
    }
}

/// Every sheet of the document as a page; with no sheets, as `placement` says: one A3 sheet
/// titled `title` with the drawing fitted on it (as the app prints), or the drawing at 1 : 1
/// on a page of its own size (an empty drawing gets the A3 sheet either way).
pub fn sheet_pages(
    ed: &mut Editor,
    patterns: &mut PatternLibrary,
    painter: &egui::Painter,
    title: &str,
    placement: PdfPlacement,
) -> Vec<Drawing> {
    patterns.update(ed.doc.custom_patterns());
    if let Some(d) = placement.true_scale_page(ed, patterns, painter) {
        return vec![d];
    }
    let doc = &ed.doc;
    let mut sheets: Vec<(Sheet, Vec<PlacedView>)> = doc
        .sheets()
        .map(|(_, s)| (s.clone(), doc.placed_views(s)))
        .collect();
    let none = sheets.is_empty();
    if none {
        let mut sheet = Sheet::new("Sheet 1");
        if doc.project().name.trim().is_empty() {
            sheet.fields.title = title.to_owned();
        }
        let imperial = !doc.units().length.is_metric();
        let (view, port) = sheet_view(ed.bounds(), &sheet, imperial, ed.doc.draft_style().scale);
        let placed = PlacedView::new(port.view, &view, &port);
        sheets.push((sheet, vec![placed]));
    }
    let count = sheets.len();
    let mut pages: Vec<Drawing> = sheets
        .iter()
        .enumerate()
        .map(|(i, (s, views))| sheet_drawing(ed, patterns, painter, s, views, (i + 1, count)))
        .collect();
    if none {
        unnamed(&mut pages);
    }
    pages
}

/// A PDF's first page as read back: its size (mm) and the lengths of its straight strokes
/// (mm), to check a print's scale (#245).
#[cfg(test)]
pub(crate) fn pdf_page_and_lines(pdf: &[u8]) -> (DVec2, Vec<f64>) {
    use drift_io::vector::Seg;
    let art = drift_io::pdf_import::read_artwork(pdf, 1, "page").expect("a PDF page");
    let mut lines = Vec::new();
    for sub in art.paths.iter().flat_map(|p| &p.subpaths) {
        let mut from = sub.start;
        for seg in &sub.segs {
            if let Seg::Line(to) = *seg {
                lines.push(from.distance(to));
            }
            from = seg.end();
        }
        if sub.closed {
            lines.push(from.distance(sub.start));
        }
    }
    (art.size, lines)
}

/// [`pdf_page_and_lines`] with only the longest line.
#[cfg(test)]
pub(crate) fn pdf_page_and_longest_line(pdf: &[u8]) -> (DVec2, f64) {
    let (size, lines) = pdf_page_and_lines(pdf);
    (size, lines.into_iter().fold(0.0, f64::max))
}

/// Centre a view on `b` (the sketch with its dimension labels, in world mm) at the largest
/// preferred scale that fits its frame, which stays as it is on the paper.
pub fn fit_view(b: Bounds, view: &mut PlacedView, imperial: bool) {
    if b.is_empty() {
        return;
    }
    // A good margin of air around the drawing.
    let extent = view.turn.sides(b.size() * 1.1);
    view.scale = drift_core::sheets::fit_scale(extent, view.frame.size * 0.9, imperial);
    view.center = b.center();
}

/// A sheet's first view of `b` (world mm): filling the drawing area clear of the title block,
/// centred on it, at the drawing scale `preferred` if it fits there (so the sheet prints what
/// the canvas shows), else the largest preferred scale that fits.
pub fn sheet_view(b: Bounds, sheet: &Sheet, imperial: bool, preferred: f64) -> (View, Viewport) {
    let clear = drift_draft::sheet::view_area(sheet);
    let extent = if b.is_empty() {
        clear.size()
    } else {
        b.size() * 1.1
    };
    let scale = drift_core::sheets::new_view_scale(extent, clear.size() * 0.9, imperial, preferred);
    let center = if b.is_empty() {
        DVec2::ZERO
    } else {
        b.center()
    };
    let half = clear.size() * scale * 0.5;
    let crop = Bounds {
        min: center - half,
        max: center + half,
    };
    (
        View::new("", crop, scale),
        Viewport::new(drift_core::ViewId(0), clear.center()),
    )
}

/// Where on `sheet` a frame of `size` (paper mm) goes, among the views already there
/// (`placed`): to the right of them, top-aligned with the drawing area, if it fits, else in
/// the middle.
pub fn place_frame(sheet: &Sheet, placed: &[PlacedView], size: DVec2) -> DVec2 {
    let area = drift_draft::sheet::view_area(sheet);
    let size = size.min(area.size());
    // To the right of the frames already placed (a frame filling the area leaves no room).
    let taken = placed
        .iter()
        .map(|v| v.frame.bounds().max.x)
        .fold(area.min.x, f64::max);
    let gap = 12.0;
    let at = if taken + gap + size.x <= area.max.x {
        DVec2::new(taken + gap + size.x * 0.5, area.max.y - gap - size.y * 0.5)
    } else {
        area.center()
    };
    at.max(area.min + size * 0.5).min(area.max - size * 0.5)
}

// ---------------------------------------------------------------------------------------------
// Painting a drawing on screen (the sheet preview)

/// The textures of pictures drawn with egui (a sheet's views), by where their pixels are
/// kept: made once, and let go when the pixels are.
#[derive(Clone, Default)]
struct PictureTextures(std::sync::Arc<egui::mutex::Mutex<TexturesByPixels>>);

/// A texture and the pixels it was made from, by where those are kept.
type TexturesByPixels =
    std::collections::HashMap<usize, (std::sync::Weak<Vec<u8>>, egui::TextureHandle)>;

/// A picture's texture, at most as big as the GPU takes (cut down by whole steps).
fn picture_texture(
    ctx: &egui::Context,
    picture: &drift_draft::page::PicturePrim,
) -> Option<egui::TextureHandle> {
    let (w, h) = (picture.width as usize, picture.height as usize);
    if w == 0 || h == 0 || picture.rgba.len() != w * h * 4 {
        return None;
    }
    let cache = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<PictureTextures>(egui::Id::NULL)
            .clone()
    });
    let mut cache = cache.0.lock();
    cache.retain(|_, (pixels, _)| pixels.strong_count() > 0);
    let key = std::sync::Arc::as_ptr(&picture.rgba) as usize;
    if let Some((_, texture)) = cache.get(&key) {
        return Some(texture.clone());
    }
    let most = ctx.input(|i| i.max_texture_side).max(1);
    let step = w.max(h).div_ceil(most).max(1);
    let image = if step == 1 {
        egui::ColorImage::from_rgba_unmultiplied([w, h], &picture.rgba)
    } else {
        let (sw, sh) = (w.div_ceil(step), h.div_ceil(step));
        let mut small = Vec::with_capacity(sw * sh * 4);
        for y in 0..sh {
            for x in 0..sw {
                let at = ((y * step) * w + x * step) * 4;
                small.extend_from_slice(&picture.rgba[at..at + 4]);
            }
        }
        egui::ColorImage::from_rgba_unmultiplied([sw, sh], &small)
    };
    let texture = ctx.load_texture(
        format!("drift_picture_{key:x}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    cache.insert(
        key,
        (std::sync::Arc::downgrade(&picture.rgba), texture.clone()),
    );
    Some(texture)
}

/// A picture, drawn with egui: what shows of it as a fan of triangles, each corner taking
/// the pixel it lies on.
fn paint_picture(
    p: &egui::Painter,
    picture: &drift_draft::page::PicturePrim,
    to_screen: &impl Fn(DVec2) -> Pos2,
) {
    let det = picture.across.perp_dot(picture.down);
    if det.abs() < 1e-12 || picture.opacity <= 0.0 {
        return;
    }
    let Some(texture) = picture_texture(p.ctx(), picture) else {
        return;
    };
    let alpha = (picture.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
    let mut mesh = egui::Mesh::with_texture(texture.id());
    let outline = picture.outline();
    for q in &outline {
        let r = *q - picture.at;
        let uv = egui::pos2(
            (r.perp_dot(picture.down) / det) as f32,
            (picture.across.perp_dot(r) / det) as f32,
        );
        mesh.vertices.push(egui::epaint::Vertex {
            pos: to_screen(*q),
            uv,
            color: tint,
        });
    }
    for k in 1..outline.len().saturating_sub(1) as u32 {
        mesh.add_triangle(0, k, k + 1);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Draw `d` with egui: `to_screen` maps page mm to screen points, `px` is points per mm.
pub fn paint_drawing(
    painter: &egui::Painter,
    d: &Drawing,
    to_screen: impl Fn(DVec2) -> Pos2,
    px: f32,
) {
    paint_drawing_on(painter, d, to_screen, px, false);
}

/// [`paint_drawing`] on white paper, or on `dark` paper (see [`crate::sheet_paper`]).
pub(crate) fn paint_drawing_on(
    painter: &egui::Painter,
    d: &Drawing,
    to_screen: impl Fn(DVec2) -> Pos2,
    px: f32,
    dark: bool,
) {
    let d = &d.exploded();
    let mut last = (Pen::BLACK, crate::sheet_paper::shown(Pen::BLACK, dark));
    // A painter per window the items are seen through (kept while the window is the same).
    let mut window: Option<(Bounds, egui::Painter)> = None;
    for it in drift_draft::page::without_hatches(&d.items) {
        let it = &*it;
        if let Some(c) = it.clip
            && window.as_ref().is_none_or(|(w, _)| *w != c)
        {
            let (a, b) = (to_screen(c.min), to_screen(c.max));
            let rect = egui::Rect::from_two_pos(a, b).intersect(painter.clip_rect());
            window = Some((c, painter.with_clip_rect(rect)));
        }
        let p = match (&it.clip, &window) {
            (Some(_), Some((_, clipped))) => clipped,
            _ => painter,
        };
        // (Most items are of one colour with the one before.)
        if last.0 != it.pen.color {
            last = (it.pen.color, crate::sheet_paper::shown(it.pen.color, dark));
        }
        let color = last.1;
        let stroke = egui::Stroke::new((it.pen.width as f32 * px).max(0.6), color);
        let dashes: Vec<f32> = drift_draft::page::dash_pattern(it.pen.line_type)
            .iter()
            .map(|v| (v * d.line_type_scale) as f32 * px)
            .collect();
        // Strokes end and turn round, as in the PDF: a dot at each end (and, for `corners`,
        // at each corner), so lines that meet look joined.
        let round = |pts: &[Pos2], corners: bool| {
            if stroke.width < 1.5 {
                return;
            }
            let r = stroke.width / 2.0;
            match pts {
                [] => {}
                [first, .., last] if !corners => {
                    p.circle_filled(*first, r, color);
                    p.circle_filled(*last, r, color);
                }
                _ => {
                    for q in pts {
                        p.circle_filled(*q, r, color);
                    }
                }
            }
        };
        let line = |pts: Vec<Pos2>, corners: bool| {
            if dashes.len() >= 2 && dashes[0] > 1.0 {
                let phase = it.pen.dash_offset * f64::from(px);
                crate::overlay::dashed_from(p, &pts, stroke, &dashes, phase);
            } else {
                round(&pts, corners);
                stroke_path(p, &pts, false, stroke);
            }
        };
        // Chords within a tenth of a pixel of the curve.
        let tol = drift_core::tolerance::FLATTEN_PX / f64::from(px);
        let arc_points = |c: DVec2, r: f64, start: f64, sweep: f64| -> Vec<Pos2> {
            Shape::Arc {
                center: c,
                radius: r,
                start,
                sweep,
            }
            .flatten(tol)
            .into_iter()
            .map(&to_screen)
            .collect()
        };
        match &it.prim {
            Prim::Picture(picture) => paint_picture(p, picture, &to_screen),
            Prim::Line(a, b) => line(vec![to_screen(*a), to_screen(*b)], false),
            Prim::Polyline { points, closed } => {
                let mut pts: Vec<Pos2> = points.iter().map(|q| to_screen(*q)).collect();
                if *closed && let Some(first) = pts.first().copied() {
                    pts.push(first);
                }
                line(pts, true);
            }
            Prim::Circle { center, radius } => line(
                arc_points(*center, *radius, 0.0, std::f64::consts::TAU),
                false,
            ),
            Prim::Arc {
                center,
                radius,
                start,
                sweep,
            } => line(arc_points(*center, *radius, *start, *sweep), false),
            Prim::Ellipse { .. } | Prim::Bezier { .. } => line(
                drift_draft::page::prim_points_within(&it.prim, tol)
                    .into_iter()
                    .map(&to_screen)
                    .collect(),
                false,
            ),
            Prim::Fill {
                rings,
                triangles,
                mask,
            } => {
                let fill = if *mask {
                    crate::sheet_paper::shown(Rgb([0xff; 3]), dark)
                } else {
                    color
                };
                if triangles.is_empty() {
                    if let Some(ring) = rings.first() {
                        let pts = ring.iter().map(|q| to_screen(*q)).collect();
                        p.add(egui::Shape::convex_polygon(pts, fill, egui::Stroke::NONE));
                    }
                } else {
                    let mut mesh = egui::Mesh::default();
                    for t in triangles {
                        let base = mesh.vertices.len() as u32;
                        for q in t {
                            mesh.colored_vertex(to_screen(*q), fill);
                        }
                        mesh.add_triangle(base, base + 1, base + 2);
                    }
                    p.add(egui::Shape::mesh(mesh));
                    // A fill cut at a view's window isn't smoothed along the window's edge
                    // (where its cut rings run to and fro, #258): the window cuts it there.
                    let screen = |r: &[DVec2]| r.iter().map(|q| to_screen(*q)).collect();
                    let mut edges = Vec::new();
                    for r in rings {
                        match it
                            .clip
                            .and_then(|w| drift_draft::crop::off_window_edge(r, w))
                        {
                            Some(runs) => edges.extend(runs.iter().map(|run| (screen(run), false))),
                            None => edges.push((screen(r), true)),
                        }
                    }
                    smooth_edges(p, edges, fill);
                }
            }
            // Sketch text in its own font: its glyphs, filled.
            Prim::Text {
                at,
                height,
                angle,
                text,
                style,
                font: Some(font),
                ..
            } => {
                let contours = drift_draft::outline::styled_text_contours(
                    text,
                    font,
                    *style,
                    *height,
                    *at,
                    angle.to_degrees(),
                );
                fill_outlines(p, &contours, &to_screen, color);
            }
            Prim::Text {
                at,
                height,
                angle,
                align,
                text,
                style,
                font: None,
            } => {
                let cap = d
                    .font
                    .as_ref()
                    .map_or(CAP_HEIGHT, |f| f.face(style.bold).cap_ratio());
                let size = (*height / cap) as f32 * px;
                if size < 1.5 {
                    continue;
                }
                // Past a size egui's font atlas can't hold a glyph of, the text's outlines,
                // filled (as the PDF has them).
                if size > MAX_GLYPH_PX {
                    let builtin;
                    let face = match &d.font {
                        Some(f) => f.face(style.bold),
                        None => {
                            let data = drift_draft::outline::builtin_font(false);
                            let Some(f) = drift_draft::font::Face::new(data, 0) else {
                                continue;
                            };
                            builtin = f;
                            &builtin
                        }
                    };
                    let width = face.width(text, *height, style.tracking);
                    let shift = match align {
                        Align::Left => 0.0,
                        Align::Center => width / 2.0,
                        Align::Right => width,
                    };
                    let start = *at - DVec2::from_angle(*angle) * shift;
                    let contours = drift_draft::outline::contours_in(
                        &face.data,
                        face.index,
                        text,
                        *height,
                        start,
                        angle.to_degrees(),
                        style.tracking,
                    );
                    let contours = if style.italic {
                        drift_draft::outline::slanted(contours, start, *angle)
                    } else {
                        contours
                    };
                    fill_outlines(p, &contours, &to_screen, color);
                    continue;
                }
                let family = crate::fonts::drafting_font(size, style.bold).family;
                let job = egui::text::LayoutJob::single_section(
                    text.clone(),
                    egui::TextFormat {
                        font_id: egui::FontId::new(size, family),
                        color,
                        extra_letter_spacing: style.tracking as f32 * size,
                        italics: style.italic,
                        ..Default::default()
                    },
                );
                let galley = p.layout_job(job);
                let Some(first) = galley.rows.first().and_then(|r| r.row.glyphs.first()) else {
                    continue;
                };
                let ascent = galley.rows[0].pos.y + first.pos.y;
                // Tracking trails the last letter too; it isn't part of the measure.
                let width = galley.size().x - style.tracking as f32 * size;
                let shift = match align {
                    Align::Left => 0.0,
                    Align::Center => width / 2.0,
                    Align::Right => width,
                };
                let screen_angle = -(*angle as f32);
                let rot = egui::emath::Rot2::from_angle(screen_angle);
                let pos = to_screen(*at) - rot * egui::vec2(shift, ascent);
                p.add(egui::epaint::TextShape::new(pos, galley, color).with_angle(screen_angle));
            }
            Prim::Insert { .. } | Prim::Hatch(_) => {}
        }
    }
}

/// The largest font size (in screen points) text is laid out at with egui: a glyph much
/// bigger doesn't fit egui's font atlas (and panics it).
const MAX_GLYPH_PX: f32 = 128.0;

/// Glyph contours in page mm, filled.
fn fill_outlines(
    p: &egui::Painter,
    contours: &[Vec<drift_core::Shape>],
    to_screen: impl Fn(DVec2) -> Pos2,
    color: Color32,
) {
    let rings = drift_draft::outline::contour_rings(contours);
    let mut mesh = egui::Mesh::default();
    for t in drift_draft::logo::triangulate(&rings, false) {
        let base = mesh.vertices.len() as u32;
        for q in t {
            mesh.colored_vertex(to_screen(q), color);
        }
        mesh.add_triangle(base, base + 1, base + 2);
    }
    p.add(egui::Shape::mesh(mesh));
    let rings = rings
        .iter()
        .map(|r| (r.iter().map(|q| to_screen(*q)).collect(), true))
        .collect();
    smooth_edges(p, rings, color);
}

/// A filled mesh's edges, smoothed (#301): egui feathers the edges of the shapes it
/// tessellates, not of a mesh handed to it, and the window has no multisampling. Each ring
/// (outer or hole, in screen points) is stroked one pixel wide in the fill's colour, so its
/// edge comes out as smooth as a line; the fill grows by half a pixel. A ring under a pixel
/// across, or outside what the painter shows, isn't stroked: nothing would show. Each comes
/// with whether it is a whole ring (closed) or a run of one's edges.
pub(crate) fn smooth_edges(p: &egui::Painter, rings: Vec<(Vec<Pos2>, bool)>, color: Color32) {
    let pixel = 1.0 / p.pixels_per_point();
    let stroke = egui::Stroke::new(pixel, color);
    let clip = p.clip_rect();
    for (ring, closed) in rings {
        let bounds = egui::Rect::from_points(&ring);
        if ring.len() >= if closed { 3 } else { 2 }
            && bounds.width().max(bounds.height()) >= pixel
            && bounds.intersects(clip)
        {
            stroke_path(p, &ring, closed, stroke);
        }
    }
}

/// Stroke `points` (a ring when `closed`) with egui, split where egui's joins go wrong
/// (#427). egui mitres every corner of a ring however sharp, the mitre growing without end
/// as the corner closes up, and cuts a sharp corner of an open line off with a notch; and two
/// points that zooming out has brought within a hair of each other give a corner pointing
/// any way at all. So near-duplicate points are dropped, and the path is drawn as runs that
/// meet at its sharp corners (turning more than a right angle), each run ending square
/// there: only the gentle corners inside a run are joined. (A stroke wide enough to show
/// it gets a dot at its corners from the caller, as before.)
pub(crate) fn stroke_path(p: &egui::Painter, points: &[Pos2], closed: bool, stroke: egui::Stroke) {
    for (run, closed) in join_safe_runs(points, closed) {
        p.add(if closed {
            egui::Shape::closed_line(run, stroke)
        } else {
            egui::Shape::line(run, stroke)
        });
    }
}

/// `points` (a ring when `closed`) as the runs [`stroke_path`] draws: each a path and
/// whether it is still a whole ring (one with no sharp corner).
pub(crate) fn join_safe_runs(points: &[Pos2], closed: bool) -> Vec<(Vec<Pos2>, bool)> {
    // Points closer than this (screen points) are one.
    const SAME: f32 = 0.01;
    let mut pts: Vec<Pos2> = Vec::with_capacity(points.len());
    for q in points {
        if pts.last().is_none_or(|l| l.distance(*q) > SAME) {
            pts.push(*q);
        }
    }
    if closed {
        while pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) <= SAME {
            pts.pop();
        }
    }
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let sharp = |i: usize| -> bool {
        let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        (b - a).dot(c - b) < 0.0
    };
    if !closed {
        let mut runs = Vec::new();
        let mut start = 0;
        for i in 1..n - 1 {
            if sharp(i) {
                runs.push((pts[start..=i].to_vec(), false));
                start = i;
            }
        }
        runs.push((pts[start..].to_vec(), false));
        return runs;
    }
    if n < 3 {
        return vec![(pts, false)];
    }
    let corners: Vec<usize> = (0..n).filter(|&i| sharp(i)).collect();
    let Some(&first) = corners.first() else {
        return vec![(pts, true)];
    };
    // Open runs from each sharp corner to the next, round the ring.
    let mut runs = Vec::with_capacity(corners.len());
    for (k, &from) in corners.iter().enumerate() {
        let to = corners.get(k + 1).copied().unwrap_or(first + n);
        let run: Vec<Pos2> = (from..=to).map(|i| pts[i % n]).collect();
        runs.push((run, false));
    }
    runs
}

#[cfg(test)]
mod tests {
    use drift_core::{Appearance, Document, Fill, Layer, SheetColours, SketchText, View, Viewport};

    use super::*;

    #[test]
    fn strokes_split_at_sharp_corners_and_drop_near_duplicate_points() {
        let p = |x: f32, y: f32| Pos2::new(x, y);
        // A square ring: right-angle corners, which egui joins well, stay one ring.
        let square = [p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
        assert_eq!(join_safe_runs(&square, true), vec![(square.to_vec(), true)]);
        // A thin spike (a logo's sharp mitred corner, #427): the ring becomes open runs
        // meeting at its sharp corners (the spike's tip, and its base, which turns just
        // past a right angle), so egui mitres none of them.
        let spike = [p(0.0, 0.0), p(100.0, 1.0), p(0.0, 2.0)];
        let runs = join_safe_runs(&spike, true);
        assert!(runs.iter().all(|(_, closed)| !closed));
        assert_eq!(
            runs,
            vec![
                (vec![p(0.0, 0.0), p(100.0, 1.0)], false),
                (vec![p(100.0, 1.0), p(0.0, 2.0)], false),
                (vec![p(0.0, 2.0), p(0.0, 0.0)], false),
            ]
        );
        // An open line turning back on itself is two runs, meeting at the turn.
        let hairpin = [p(0.0, 0.0), p(10.0, 0.0), p(0.0, 0.5)];
        assert_eq!(
            join_safe_runs(&hairpin, false),
            vec![
                (vec![p(0.0, 0.0), p(10.0, 0.0)], false),
                (vec![p(10.0, 0.0), p(0.0, 0.5)], false),
            ]
        );
        // Zoomed out, points a hair apart are one point, not a corner pointing anywhere;
        // nor is a ring's last point back on its first.
        let crowded = [
            p(0.0, 0.0),
            p(10.0, 0.0),
            p(10.001, 0.001),
            p(10.0, 10.0),
            p(0.0, 10.0),
            p(0.0, 0.0),
        ];
        assert_eq!(
            join_safe_runs(&crowded, true),
            vec![(square.to_vec(), true)]
        );
        // A path all in one spot has nothing to stroke.
        assert!(join_safe_runs(&[p(1.0, 1.0), p(1.0, 1.0)], false).is_empty());
    }

    /// How far past `ring`'s bounds egui's mesh for `shapes` reaches (points).
    fn overreach(shapes: Vec<egui::Shape>, ring: &[Pos2]) -> f32 {
        use egui::epaint::{Mesh, TessellationOptions, Tessellator};
        let mut t = Tessellator::new(1.0, TessellationOptions::default(), [1, 1], Vec::new());
        let mut mesh = Mesh::default();
        for shape in shapes {
            t.tessellate_shape(shape, &mut mesh);
        }
        let bounds = egui::Rect::from_points(ring);
        mesh.vertices
            .iter()
            .map(|v| (bounds.min - v.pos).max(v.pos - bounds.max).max_elem())
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_sharp_logo_corner_has_no_mitre_spike() {
        let p = |x: f32, y: f32| Pos2::new(x, y);
        let stroke = egui::Stroke::new(1.0, Color32::BLACK);
        // A serif-like sliver: a corner of a few degrees, as logo lettering has.
        let ring = [p(0.0, 0.0), p(60.0, 0.5), p(0.0, 1.0)];
        // egui's own ring mitres the tip far out past the shape (#427)...
        let mitred = overreach(vec![egui::Shape::closed_line(ring.to_vec(), stroke)], &ring);
        assert!(mitred > 20.0, "{mitred}");
        // ...the split runs stay within a stroke and its feather of it.
        let runs = join_safe_runs(&ring, true);
        let shapes = runs
            .into_iter()
            .map(|(run, closed)| {
                if closed {
                    egui::Shape::closed_line(run, stroke)
                } else {
                    egui::Shape::line(run, stroke)
                }
            })
            .collect();
        let split = overreach(shapes, &ring);
        assert!(split <= 1.5, "{split}");
    }

    /// Two tables with their chairs tucked in, as the drawing's rules stack them or not.
    /// Two tables with their chairs tucked in, and the number of one's chair curves, of
    /// its other curves, and of its chairs' fills.
    fn tables(stacked: bool) -> (Editor, usize, usize, usize) {
        let e = drift_edit::library::all()
            .iter()
            .find(|e| e.name.starts_with("Dining Table – "))
            .expect("a table");
        let mut ed = Editor::new(Document::new());
        let mut rules = ed.doc.rules();
        rules.stacked_fills = stacked;
        ed.doc.set_rules(rules);
        ed.place_library(e, DVec2::ZERO, 0.0, false);
        ed.place_library(e, DVec2::new(3000.0, 0.0), 0.0, false);
        ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
        let overhang = ed.copy_values().into_iter().find(|v| v.name == "Overhang");
        ed.set_copy_value(overhang.expect("Overhang").variable, "8 in")
            .unwrap();
        let copy = ed.doc.instances().next().expect("a copy").0;
        let items = ed.doc.instance_items(copy);
        let under = items.iter().filter(|i| i.under).count();
        let over = items.len() - under;
        assert!(under > 0 && over == 4);
        let seats = ed
            .doc
            .drawn_block(ed.doc.instance(copy).unwrap())
            .unwrap()
            .1;
        let seats = seats.iter().filter(|f| f.under).count();
        assert!(seats > 0);
        (ed, under, over, seats)
    }

    /// #820: what a copy's yes/no value hides isn't printed or exported. Two cabinet doors,
    /// each hatched, the second with its knob unticked: PDF and SVG (copies drawn out) have
    /// one knob, and DWG and DXF a block with the knob and its hatch and one without.
    #[test]
    fn what_a_copy_hides_is_not_printed_or_exported() {
        let mut ed = Editor::new(Document::new());
        ed.doc.begin();
        let p = [(0.0, 0.0), (600.0, 0.0), (600.0, 400.0), (0.0, 400.0)]
            .map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
        let mut door: Vec<EntityId> = (0..4)
            .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        let c = ed.doc.add_point(DVec2::new(500.0, 200.0));
        let knob = ed.doc.add_circle(c, 30.0).unwrap();
        ed.commit("Door");
        ed.add_fill_at(DVec2::new(100.0, 100.0)).expect("the panel");
        ed.add_fill_at(DVec2::new(500.0, 200.0)).expect("the knob");
        ed.selected_fills.clear();
        ed.selection = [knob].into();
        ed.show_picked_by_new("Knob", true).unwrap();
        door.push(knob);
        ed.selection = door.into_iter().collect();
        let first = ed.make_block("Door").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        ed.place_instance(block, DVec2::new(2000.0, 0.0), 0.0, false);
        let value = ed.copy_values()[0].variable;
        ed.set_copy_value(value, "no").unwrap();

        let circles = |items: &[Item]| {
            items
                .iter()
                .filter(|i| matches!(i.prim, Prim::Circle { .. }))
                .count()
        };
        let fills = |items: &[Item]| {
            items
                .iter()
                .filter(|i| matches!(i.prim, Prim::Fill { .. } | Prim::Hatch(_)))
                .count()
        };
        // Printed (PDF, SVG): every copy drawn out (its hatches as their lines).
        let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
        assert_eq!(circles(&d.items), 1);

        let svg = drift_io::svg::write(&d);
        assert_eq!(svg.matches("<circle").count(), 1, "{svg}");
        assert!(!drift_io::pdf::write(&[d], "Doors").is_empty());
        // CAD (DWG, DXF): a block for each set of values shown.
        let d = cad_drawing(&mut ed, &PatternLibrary::default(), &painter());
        let mut knobs: Vec<usize> = d.blocks.iter().map(|b| circles(&b.items)).collect();
        knobs.sort_unstable();
        assert_eq!(knobs, [0, 1]);
        let mut filled: Vec<usize> = d.blocks.iter().map(|b| fills(&b.items)).collect();
        filled.sort_unstable();
        assert_eq!(filled, [1, 2]);
        let dxf = drift_io::dxf::write(&d, drift_io::dxf::DxfUnits::MM);
        assert_eq!(dxf.matches("\nCIRCLE\n").count(), 1);
        #[cfg(feature = "dwg")]
        for bytes in [
            drift_io::cad::write_dwg(&d, drift_io::dxf::DxfUnits::MM),
            drift_io::cad::write_dxf(&d, drift_io::dxf::DxfUnits::MM),
        ] {
            assert!(bytes.is_ok_and(|b| !b.is_empty()));
        }
    }

    /// An array's spacing shown as a dimension is printed, and a dimension in CAD files.
    #[test]
    fn an_arrays_spacing_is_printed_and_exported() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let a = ed.doc.add_point(DVec2::ZERO);
        let b = ed.doc.add_point(DVec2::new(0.0, 20.0));
        let line = ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
        let layout = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: drift_core::Sizing::Spacing {
                count: 3.0.into(),
                spacing: 37.0.into(),
            },
            clear: false,
            across: None,
        };
        let draft = ed.array_draft(&[line], &[], layout, Default::default());
        let id = ed.make_array(draft).unwrap();
        let out = |ed: &mut Editor| {
            let page = model_page(ed, &PatternLibrary::default(), &painter(), None, true);
            let cad = cad_drawing(ed, &PatternLibrary::default(), &painter());
            (page.items.len(), cad.dims.list.len())
        };
        let (without, none) = out(&mut ed);
        assert!(ed.show_array_dimension(id, false, true));
        let (with, one) = out(&mut ed);
        assert!(with > without + 3, "{without} {with}");
        assert_eq!((none, one), (0, 1));
    }

    /// A ring's angle is an angle to CAD, or lines when it is more than a turn.
    #[test]
    fn a_rings_angle_is_printed_and_exported() {
        for (degrees, count) in [(90.0, 1), (-60.0, 1), (270.0, 1), (-200.0, 1), (450.0, 0)] {
            let mut ed = Editor::default();
            ed.doc.begin();
            let a = ed.doc.add_point(DVec2::new(20.0, 0.0));
            let b = ed.doc.add_point(DVec2::new(30.0, 0.0));
            let line = ed.doc.add_line(a, b).unwrap();
            ed.commit("Line");
            let layout = drift_core::ArrayLayout::Circular {
                center: [0.0.into(), 0.0.into()],
                count: 4.0.into(),
                angle: degrees.into(),
            };
            let draft = ed.array_draft(&[line], &[], layout, Default::default());
            let id = ed.make_array(draft).unwrap();
            let items = |ed: &mut Editor| {
                let page = model_page(ed, &PatternLibrary::default(), &painter(), None, true);
                page.items.len()
            };
            let without = items(&mut ed);
            assert!(ed.show_array_dimension(id, false, true));
            assert!(items(&mut ed) > without + 3);
            let cad = cad_drawing(&mut ed, &PatternLibrary::default(), &painter());
            assert_eq!(cad.dims.list.len(), count, "{degrees}");
            for d in &cad.dims.list {
                let value = d.what.value().unwrap().to_degrees();
                assert!((value - f64::abs(degrees)).abs() < 1e-6, "{value}");
            }
        }
    }

    /// A view that hides an array, of curves or of block copies, leaves out its dimension.
    #[test]
    fn an_arrays_dimension_is_hidden_with_it() {
        use drift_core::ViewThing;
        for blocks in [false, true] {
            let mut ed = Editor::default();
            ed.doc.begin();
            let [a, b, c, d] =
                [0.0, 20.0, -20.0, -30.0].map(|y| ed.doc.add_point(DVec2::new(0.0, y)));
            let line = ed.doc.add_line(a, b).unwrap();
            ed.doc.add_line(c, d).unwrap();
            ed.commit("Lines");
            let layout = drift_core::ArrayLayout::Linear {
                direction: 0.0.into(),
                sizing: drift_core::Sizing::Spacing {
                    count: 3.0.into(),
                    spacing: 37.0.into(),
                },
                clear: false,
                across: None,
            };
            let draft = if blocks {
                ed.selection = [line].into();
                let copy = ed.make_block("D").unwrap();
                ed.array_draft(&[], &[copy], layout, Default::default())
            } else {
                ed.array_draft(&[line], &[], layout, Default::default())
            };
            let id = ed.make_array(draft).unwrap();
            assert!(ed.show_array_dimension(id, false, true));
            let a = ed.doc.array(id).unwrap();
            let curves = a.source.iter().chain(a.made.curves.values());
            let copies = a.blocks.iter().chain(a.made.blocks.values());
            let things: Vec<ViewThing> = curves
                .map(|e| ViewThing::Curve(*e))
                .chain(copies.map(|i| ViewThing::Copy(*i)))
                .collect();
            let crop = Bounds {
                min: DVec2::new(-20.0, -40.0),
                max: DVec2::new(100.0, 40.0),
            };
            let (d, f) = side_by_side(ed.doc.clone(), crop, &|v: &mut View| {
                v.hidden_things = things.iter().copied().collect();
            });
            let shown = f.map(|f| {
                let of = |i: &&Item| {
                    i.clip == Some(f)
                        && matches!(&i.prim, Prim::Text { text, .. } if text.contains("37"))
                };
                d.items.iter().filter(of).count()
            });
            assert_eq!(shown, [0, 1], "blocks: {blocks}");
        }
    }

    fn paper_patches(items: &[Item]) -> Vec<usize> {
        items
            .iter()
            .enumerate()
            .filter(|(_, i)| match &i.prim {
                Prim::Fill { mask, .. } => *mask,
                Prim::Hatch(h) => h.paper,
                _ => false,
            })
            .map(|(k, _)| k)
            .collect()
    }

    /// A drawing with one free note.
    fn noted(text: &str, style: drift_core::NoteStyle) -> Editor {
        let mut doc = drift_core::Document::new();
        let note = drift_core::Annotation::Note {
            text: text.to_owned(),
            at: DVec2::new(30.0, 20.0),
            leaders: Vec::new(),
            style,
        };
        doc.add_annotation(note).unwrap();
        Editor::new(doc)
    }

    /// A picture of the model draws the kinds of annotation that are on and leaves the
    /// others out, one by one; with none on, the drawing alone.
    #[test]
    fn a_model_page_draws_the_kinds_of_annotation_chosen() {
        let v = DVec2::new;
        let mut ed = noted("SEE DETAIL A", drift_core::NoteStyle::default());
        ed.doc.begin();
        let (a, b) = (
            ed.doc.add_point(v(0.0, 0.0)),
            ed.doc.add_point(v(100.0, 0.0)),
        );
        ed.doc.add_line(a, b).unwrap();
        let length = drift_core::Constraint::Distance { a, b, value: 100.0 };
        ed.doc.add_constraint(length).unwrap();
        let c = ed.doc.add_point(v(50.0, 60.0));
        let hole = ed.doc.add_circle(c, 5.0).unwrap();
        for mark in [
            drift_core::Annotation::Section {
                a: v(-20.0, 40.0),
                b: v(120.0, 40.0),
                via: Vec::new(),
                label: "A".into(),
                sheet: String::new(),
                flip: false,
                view: None,
                set: Default::default(),
            },
            drift_core::Annotation::HoleCallout {
                curve: hole,
                at: v(20.0, 20.0),
                suffix: "THRU".into(),
            },
            drift_core::Annotation::CentreMark { curve: hole },
        ] {
            ed.doc.add_annotation(mark).unwrap();
        }
        ed.commit("Annotated");
        let count = |ed: &mut Editor, kinds: Annotated| {
            let d = model_page_showing(ed, &PatternLibrary::default(), &painter(), None, kinds);
            d.items.len()
        };
        let none = Annotated {
            centres: false,
            ..Annotated::BARE
        };
        let bare = count(&mut ed, none);
        let all = count(&mut ed, Annotated::ALL);
        assert!(bare >= 2, "the line and the circle are drawn: {bare}");
        // Each kind adds something of its own, and together they are everything.
        let mut each = 0;
        for kinds in [
            Annotated {
                dimensions: true,
                ..none
            },
            Annotated {
                notes: true,
                ..none
            },
            Annotated {
                callouts: true,
                ..none
            },
            Annotated {
                marks: true,
                ..none
            },
            Annotated {
                centres: true,
                ..none
            },
        ] {
            let with = count(&mut ed, kinds);
            assert!(with > bare, "{kinds:?} draws nothing");
            each += with - bare;
        }
        assert_eq!(each, all - bare, "the kinds together are all of them");
        // Kinds the drawing has none of change nothing.
        let unused = Annotated {
            grids: true,
            levels: true,
            ..none
        };
        assert_eq!(count(&mut ed, unused), bare);
        // The one switch other exports go by is all of them, or the centre marks alone.
        let page = |ed: &mut Editor, on| {
            model_page(ed, &PatternLibrary::default(), &painter(), None, on)
                .items
                .len()
        };
        assert_eq!(page(&mut ed, true), all);
        let centres = Annotated {
            centres: true,
            ..none
        };
        assert_eq!(page(&mut ed, false), count(&mut ed, centres));
    }

    /// A line of a note with bold and underlined words is a text for each, one after another as
    /// wide as they are on the page, with a line under what is underlined; and in a font of the
    /// note's own, its capitals are as high as any.
    #[test]
    fn a_notes_parts_follow_each_other_on_the_page() {
        use drift_core::note_runs::RunKind;
        for font in [None, Some(drift_core::TextFont::Mono)] {
            let mut style = drift_core::NoteStyle {
                height: Some(3.5),
                font: font.clone(),
                ..Default::default()
            };
            style.set_part(RunKind::Bold, 4..10, true);
            style.set_part(RunKind::Underline, 4..10, true);
            let mut ed = noted("SEE DETAIL A", style);
            let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, true);
            let mut ends: Option<f64> = None;
            let mut said = Vec::new();
            for it in &d.items {
                let Prim::Text {
                    at,
                    height,
                    text,
                    style,
                    font: of,
                    ..
                } = &it.prim
                else {
                    continue;
                };
                assert_eq!(*of, font);
                assert!((height - 3.5).abs() < 0.02, "{height}");
                let wide = |t: &str, bold| {
                    let style = drift_draft::page::TextStyle { bold, ..*style };
                    drift_draft::page::line_width_in(t, *height, style, of.as_ref())
                };
                if let Some(end) = ends {
                    let gap = at.x - end;
                    assert!(gap > 0.0 && gap < wide("  ", false), "{text}: {gap}");
                }
                ends = Some(at.x + wide(text.trim_end(), style.bold));
                // (The monospaced font has no bold.)
                assert_eq!(style.bold, font.is_none() && text == "DETAIL");
                said.push(text.trim().to_owned());
            }
            assert_eq!(said, ["SEE", "DETAIL", "A"]);
            let lines = d.items.iter().filter(|i| matches!(i.prim, Prim::Line(..)));
            assert_eq!(lines.count(), 1, "one line under DETAIL");
        }
    }

    /// A line of a note at the edge of a view is there whole or not at all, however many parts it
    /// is written in.
    #[test]
    fn a_notes_line_is_whole_at_a_views_edge() {
        let mut style = drift_core::NoteStyle::default();
        style.set_part(drift_core::note_runs::RunKind::Underline, 4..10, true);
        let ed = noted("SEE DETAIL A", style);
        let painter = painter();
        let map = crate::overlay::ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: 4.0,
            },
        };
        let space = crate::annotations::AnnoSpace::sheet(&map, 1.0);
        let layout = notes::layout_annotations(&painter, &ed.doc, &space).remove(0);
        let recorder = Recorder::new(&painter);
        let colors = AnnotationColors::new(false);
        let look = crate::annotations::DimStyle::default();
        notes::paint_annotation(&recorder, &layout, AnnotationState::Normal, &colors, &look);
        let all = recorder.take();
        // (The note's middle is at 30, 20.)
        let written = |min: f64, max: f64| {
            let clip = Bounds {
                min: DVec2::new(min, 0.0),
                max: DVec2::new(max, 40.0),
            };
            let mut d = Drawing::new(DVec2::ZERO);
            let to_page = |p: Pos2| map.to_world(p);
            let len = |v: f32| f64::from(v) / 4.0;
            push_recorded(all.clone(), &to_page, &len, Some(clip), &mut d);
            assert!(d.items.iter().all(|i| i.clip.is_none()));
            d.items.len()
        };
        assert_eq!(written(-100.0, 100.0), 4, "three texts and a line");
        assert_eq!(written(30.0, 100.0), 4, "all of a line that is part in");
        assert_eq!(written(80.0, 100.0), 0);
    }

    /// Printed, every table's chairs' paper fills come first, then the chairs, then the
    /// paper tops, then their outlines (each copy's own, or with fills stacked each top with
    /// what is over it).
    #[test]
    fn chairs_print_under_the_table_tops() {
        for stacked in [true, false] {
            let (mut ed, under, over, seats) = tables(stacked);
            let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
            let paper = paper_patches(&d.items);
            let mut want: Vec<usize> = (0..2 * seats).collect();
            want.extend([2 * (seats + under), 2 * (seats + under) + 1]);
            assert_eq!(
                paper, want,
                "stacked {stacked}: the chairs' fills, the chairs, the tops"
            );
            assert_eq!(
                d.items.len(),
                2 * (seats + under + over + 1),
                "stacked {stacked}"
            );
        }
    }

    /// For CAD, each block definition holds its chairs' fills, its chairs, its top, then
    /// its outline.
    #[cfg(feature = "dwg")]
    #[test]
    fn a_cad_block_holds_its_chairs_under_its_top() {
        for stacked in [true, false] {
            let (mut ed, under, over, seats) = tables(stacked);
            let d = cad_drawing(&mut ed, &PatternLibrary::default(), &painter());
            assert_eq!(d.blocks.len(), 1, "stacked {stacked}");
            let items = &d.blocks[0].items;
            let mut want: Vec<usize> = (0..seats).collect();
            want.push(seats + under);
            assert_eq!(paper_patches(items), want, "stacked {stacked}");
            assert_eq!(items.len(), seats + under + 1 + over, "stacked {stacked}");
            // Nothing of the copies is drawn loose.
            assert_eq!(d.items.len(), 2, "stacked {stacked}: two inserts");
        }
    }

    /// A paper fill on the canvas is the canvas's own background.
    #[test]
    fn paper_on_screen_is_the_canvas_background() {
        for dark in [true, false] {
            let background = drift_render::Palette::themed(dark).background;
            assert_eq!(
                drift_edit::fills::paper_color(dark).0,
                background[..3],
                "dark {dark}"
            );
        }
    }

    /// A painter for laying out text, on a context that never draws.
    fn painter() -> egui::Painter {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        // A first frame loads the fonts; its font atlas is never uploaded.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        egui::Painter::new(
            ctx,
            egui::LayerId::background(),
            egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 1000.0)),
        )
    }

    fn line(doc: &mut Document, a: [f64; 2], b: [f64; 2], layer: LayerId) -> EntityId {
        let (a, b) = (
            doc.add_point(DVec2::from_array(a)),
            doc.add_point(DVec2::from_array(b)),
        );
        let l = doc.add_line(a, b).unwrap();
        for e in [a, b, l] {
            doc.set_entity_layer(e, layer).unwrap();
        }
        l
    }

    /// On `Guides`: a drawn line, a centre line, a construction line and circle, and a red
    /// construction line. On `Import`: a square of construction curves an import filled.
    fn sheet(construction: bool, colours: SheetColours) -> Drawing {
        let mut doc = Document::new();
        let guides = doc.add_layer(Layer::new("Guides"));
        let import = doc.add_layer(Layer::new("Import"));
        line(&mut doc, [0.0, 0.0], [100.0, 0.0], guides);
        let centre = line(&mut doc, [50.0, -10.0], [50.0, 60.0], guides);
        doc.set_style(centre, LineKind::Center);
        let diagonal = line(&mut doc, [0.0, 0.0], [100.0, 50.0], guides);
        doc.set_style(diagonal, LineKind::Construction);
        let middle = doc.add_point(DVec2::new(50.0, 25.0));
        doc.set_entity_layer(middle, guides).unwrap();
        let circle = doc.add_circle(middle, 20.0).unwrap();
        doc.set_entity_layer(circle, guides).unwrap();
        doc.set_style(circle, LineKind::Construction);
        let red = line(&mut doc, [0.0, 50.0], [100.0, 50.0], guides);
        doc.set_style(red, LineKind::Construction);
        let look = Appearance {
            color: Some(Rgb([200, 0, 0])),
            ..Default::default()
        };
        doc.set_appearance(red, look).unwrap();
        let c = [[110.0, 0.0], [130.0, 0.0], [130.0, 20.0], [110.0, 20.0]];
        let mut edges = Vec::new();
        for i in 0..4 {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            let edge = line(&mut doc, a, b, import);
            doc.set_style(edge, LineKind::Construction);
            edges.push(edge);
        }
        let mut fill = Fill::new(edges, DVec2::new(120.0, 10.0), FillKind::Solid);
        fill.layer = import;
        doc.add_fill(fill);
        let mut view = View::new(
            "Plan",
            Bounds {
                min: DVec2::new(-20.0, -20.0),
                max: DVec2::new(150.0, 80.0),
            },
            1.0,
        );
        view.construction = construction;
        let id = doc.add_view(view);
        let mut sheet = Sheet::new("A-101");
        sheet.colours = colours;
        sheet
            .viewports
            .push(Viewport::new(id, DVec2::new(200.0, 150.0)));
        doc.add_sheet(sheet.clone());
        let views = doc.placed_views(&sheet);
        let mut ed = Editor::new(doc);
        sheet_drawing(
            &mut ed,
            &PatternLibrary::default(),
            &painter(),
            &sheet,
            &views,
            (1, 1),
        )
    }

    fn on<'a>(d: &'a Drawing, layer: &'a str) -> impl Iterator<Item = &'a Item> {
        d.items.iter().filter(move |i| i.layer == layer)
    }

    /// Hairline dashes: how construction curves print.
    fn dashed(d: &Drawing, layer: &str) -> Vec<Item> {
        on(d, layer)
            .filter(|i| i.pen.line_type == LineType::Dashed && i.pen.width == HAIRLINE)
            .cloned()
            .collect()
    }

    /// A hatch far too big to hatch whole, seen in part by a view, prints its lines where
    /// the view shows it, not a light tint (#345).
    #[test]
    fn a_big_hatch_seen_in_part_prints_its_lines() {
        let mut doc = Document::new();
        let slab = doc.add_layer(Layer::new("Slab"));
        // 2 km square: ANSI31 at 3.175 apart needs some 890,000 lines for all of it.
        let k = 2_000_000.0;
        let c = [[0.0, 0.0], [k, 0.0], [k, k], [0.0, k]];
        let edges: Vec<EntityId> = (0..4)
            .map(|i| line(&mut doc, c[i], c[(i + 1) % 4], slab))
            .collect();
        let mut hatch = drift_core::Hatch::new("ANSI31");
        hatch.model = true;
        doc.add_fill(Fill::new(
            edges,
            DVec2::new(10.0, 10.0),
            FillKind::Hatch(hatch),
        ));
        // A view of a 200 mm corner of it.
        let corner = Bounds {
            min: DVec2::new(-20.0, -20.0),
            max: DVec2::new(180.0, 180.0),
        };
        let id = doc.add_view(View::new("Corner", corner, 1.0));
        let mut sheet = Sheet::new("S-1");
        sheet
            .viewports
            .push(Viewport::new(id, DVec2::new(200.0, 150.0)));
        doc.add_sheet(sheet.clone());
        let views = doc.placed_views(&sheet);
        let mut ed = Editor::new(doc);
        let patterns = PatternLibrary::default();
        let d = sheet_drawing(&mut ed, &patterns, &painter(), &sheet, &views, (1, 1));
        // (The fill on a layer of its own, apart from the slab's outline.)
        let (_, f) = ed.doc.fills().next().unwrap();
        let layer = ed.doc.layer(f.layer).unwrap().name.clone();
        assert_ne!(layer, "Slab");
        let lines = on(&d, &layer)
            .filter(|i| matches!(i.prim, Prim::Line(..)))
            .count();
        let tints = on(&d, &layer)
            .filter(|i| matches!(i.prim, Prim::Fill { .. }))
            .count();
        assert_eq!(tints, 0, "no tint for the hatch");
        // About 180·√2 / 3.175 ≈ 80 lines cross the 180 mm square in the corner.
        assert!((40..400).contains(&lines), "{lines} lines");
    }

    /// A linked view is nothing to a DXF: the file is the one its lines alone would give,
    /// and guides, being construction, aren't in it.
    #[test]
    fn a_linked_view_leaves_nothing_in_a_dxf() {
        use drift_core::{Link, LinkSource, LinkedView, ViewPlace, ViewRange};
        let mut doc = Document::new();
        let profile = doc.add_layer(Layer::new("Profile"));
        let drawn = line(&mut doc, [0.0, 0.0], [100.0, 40.0], profile);
        let plain = doc.clone();
        let view = LinkedView {
            from: ViewPlace::new(DVec2::ZERO, DVec2::X).unwrap(),
            to: ViewPlace::new(DVec2::new(0.0, -500.0), DVec2::X).unwrap(),
            reach: [0.0, 100.0],
            mark: None,
            range: ViewRange {
                near: 0.0,
                depth: 100.0,
                crop: [0.0, 100.0],
            },
            auto: true,
        };
        let view = doc.add_linked_view(view).unwrap();
        for p in doc.defining_points([drawn]) {
            doc.add_link(Link::new(view, LinkSource::Point(p))).unwrap();
        }
        assert_eq!(drift_geom::links::regenerate(&mut doc).created, 2);
        let layers = doc.layers().count();
        assert_eq!(layers, plain.layers().count(), "guides add no layer");
        let formats = [
            CadFormat::DxfR12,
            #[cfg(feature = "dwg")]
            CadFormat::Dxf,
        ];
        for format in formats {
            let [with, without] = [&doc, &plain].map(|doc| {
                let mut ed = Editor::new(doc.clone());
                let patterns = PatternLibrary::default();
                cad_file(&mut ed, &patterns, &painter(), format).unwrap()
            });
            assert!(with == without, "the {} differs", format.label());
        }
    }

    #[test]
    fn the_model_exports_at_true_size_on_a_fitted_page() {
        let mut doc = Document::new();
        let profile = doc.add_layer(Layer::new("Profile"));
        let mut off = Layer::new("Off");
        off.printable = false;
        let off = doc.add_layer(off);
        let base = line(&mut doc, [0.0, 0.0], [100.0, 0.0], profile);
        let side = line(&mut doc, [100.0, 0.0], [100.0, 40.0], profile);
        let guide = line(&mut doc, [-500.0, 0.0], [500.0, 0.0], profile);
        doc.set_style(guide, LineKind::Construction);
        line(&mut doc, [0.0, 0.0], [0.0, 900.0], off);
        let ends: Vec<EntityId> = doc.defining_points([base]).into_iter().collect();
        doc.add_constraint(drift_core::Constraint::Distance {
            a: ends[0],
            b: ends[1],
            value: 100.0,
        })
        .unwrap();
        let mut ed = Editor::new(doc);
        let painter = painter();
        let patterns = PatternLibrary::default();
        let page = |ed: &mut Editor, only: Option<&Scope>, annotate| {
            model_page(ed, &patterns, &painter, only, annotate)
        };
        // Without its dimension: the two lines, 1 : 1, 5 mm in from the page's edges. The
        // construction line, points and the layer that doesn't print are left out.
        let bare = page(&mut ed, None, false);
        assert_eq!(bare.size, DVec2::new(110.0, 50.0));
        assert_eq!(bare.items.len(), 2);
        assert!(bare.items.iter().all(|i| i.layer == "Profile"));
        assert!(bare.items.contains(&item(
            "Profile",
            bare.items[0].pen,
            Prim::Line(DVec2::new(5.0, 5.0), DVec2::new(105.0, 5.0)),
            None,
        )));
        assert_eq!(
            bare.layers
                .iter()
                .map(|l| l.name.as_str())
                .collect::<Vec<_>>(),
            ["Profile"]
        );
        // With it, on a layer of its own.
        let dimensioned = page(&mut ed, None, true);
        assert!(on(&dimensioned, ANNOTATION_LAYER).count() > 0);
        // Only the picked line (the dimension on the other one isn't on it).
        ed.selection = [side].into();
        let only = Scope::of_selection(&ed, None).expect("a pick");
        let picked = page(&mut ed, Some(&only), true);
        assert_eq!(picked.items.len(), 1, "{:?}", picked.items);
        assert_eq!(picked.size, DVec2::new(10.0, 50.0));
        ed.selection.clear();
        assert!(Scope::of_selection(&ed, None).is_none());
    }

    #[test]
    fn construction_stays_off_sheets_unless_the_view_shows_it() {
        let d = sheet(false, SheetColours::Colour);
        assert!(dashed(&d, "Guides").is_empty());
        // The drawn line and the centre line print as before.
        assert_eq!(on(&d, "Guides").count(), 2);
        assert!(on(&d, "Guides").any(|i| i.pen.line_type == LineType::Center));
        assert!(
            on(&d, "Import").all(|i| matches!(i.prim, Prim::Fill { .. })),
            "an import's fill, without its edges"
        );
    }

    #[test]
    fn a_view_can_show_construction_as_light_dashes() {
        let d = sheet(true, SheetColours::Colour);
        let guides = dashed(&d, "Guides");
        assert_eq!(guides.len(), 3, "the diagonal, the circle and the red line");
        assert!(guides.iter().any(|i| matches!(i.prim, Prim::Circle { .. })));
        let grey = guides
            .iter()
            .filter(|i| i.pen.color == CONSTRUCTION_GREY)
            .count();
        assert_eq!(grey, 2);
        assert!(
            guides.iter().any(|i| i.pen.color == Rgb([200, 0, 0])),
            "a curve's own colour is kept"
        );
        // Clipped to the view's frame like the rest of it.
        assert!(guides.iter().all(|i| i.clip.is_some()));
        // The drawn and centre lines are unchanged; points and an import's fill edges stay
        // out.
        assert_eq!(on(&d, "Guides").count(), 5);
        assert!(on(&d, "Import").all(|i| matches!(i.prim, Prim::Fill { .. })));
        assert!(
            !d.items
                .iter()
                .any(|i| matches!(i.prim, Prim::Line(a, b) if a == b))
        );
    }

    #[test]
    fn construction_follows_the_sheets_colours() {
        let mono = sheet(true, SheetColours::BlackWhite);
        let guides = dashed(&mono, "Guides");
        assert_eq!(guides.len(), 3);
        assert!(guides.iter().all(|i| i.pen.color == Pen::BLACK));
        let grey = sheet(true, SheetColours::Greyscale);
        let v = drift_core::sheets::luminance(CONSTRUCTION_GREY);
        assert!(
            dashed(&grey, "Guides")
                .iter()
                .any(|i| i.pen.color == Rgb([v, v, v]))
        );
    }

    /// The closed paths painted in `color`, as point lists.
    fn rings_painted(shapes: &[egui::epaint::ClippedShape], color: Color32) -> Vec<Vec<Pos2>> {
        shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Path(p)
                    if p.closed && p.stroke.color == egui::epaint::ColorMode::Solid(color) =>
                {
                    Some(p.points.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// A logo on a sheet (a square with a square hole, filled even–odd) is painted as a mesh
    /// and, over it, both its rings stroked a pixel wide in its colour: egui smooths a
    /// stroke's edges but not a mesh's (#301).
    #[test]
    fn a_sheet_fill_has_smoothed_edges() {
        let logo = drift_draft::logo::parse(
            r##"<svg viewBox="0 0 4 4"><path d="m0 0l4 0 0 4-4 0zM1 1h2v2h-2z" fill="#204080" fill-rule="evenodd"/></svg>"##,
        )
        .unwrap();
        let mut d = Drawing::new(DVec2::new(100.0, 100.0));
        let area = Bounds {
            min: DVec2::new(10.0, 10.0),
            max: DVec2::new(50.0, 50.0),
        };
        assert!(logo.draw(&mut d, "Logo", area) > 0.0);
        let Some(Prim::Fill {
            rings, triangles, ..
        }) = d.items.first().map(|i| &i.prim)
        else {
            panic!("the logo is a fill");
        };
        assert_eq!(rings.len(), 2);
        assert!(!triangles.is_empty(), "drawn as a mesh");
        let color = Color32::from_rgb(0x20, 0x40, 0x80);
        let ctx = egui::Context::default();
        let to_screen = |p: DVec2| Pos2::new(p.x as f32 * 4.0, 400.0 - p.y as f32 * 4.0);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_drawing(ui.painter(), &d, to_screen, 4.0);
        });
        out.textures_delta.clear();
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Mesh(_))),
            "the fill"
        );
        let painted = rings_painted(&out.shapes, color);
        assert_eq!(painted.len(), 2, "both rings stroked");
        for (ring, path) in rings.iter().zip(&painted) {
            let want: Vec<Pos2> = ring.iter().map(|q| to_screen(*q)).collect();
            assert_eq!(path, &want, "along the ring");
        }
        let width = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Path(p) => Some(p.stroke.width),
                _ => None,
            })
            .unwrap();
        assert!(
            (width - 1.0 / ctx.pixels_per_point()).abs() < 1e-6,
            "{width}"
        );
    }

    /// A fill under a pixel across on screen, or outside what the painter shows, gets no edge
    /// stroke (#301: on a big drawing's sheet at fit, most fills are specks).
    #[test]
    fn a_fill_too_small_or_out_of_sight_is_not_stroked() {
        let logo = drift_draft::logo::parse(
            r##"<svg viewBox="0 0 4 4"><path d="m0 0l4 0 0 4-4 0zM1 1h2v2h-2z" fill="#204080" fill-rule="evenodd"/></svg>"##,
        )
        .unwrap();
        let mut d = Drawing::new(DVec2::new(100.0, 100.0));
        let area = Bounds {
            min: DVec2::new(10.0, 10.0),
            max: DVec2::new(50.0, 50.0),
        };
        logo.draw(&mut d, "Logo", area);
        let color = Color32::from_rgb(0x20, 0x40, 0x80);
        let ctx = egui::Context::default();
        let strokes = |zoom: f32, clip: Option<egui::Rect>| {
            let to_screen = |p: DVec2| Pos2::new(p.x as f32 * zoom, 400.0 - p.y as f32 * zoom);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let p = match clip {
                    Some(c) => ui.painter().with_clip_rect(c),
                    None => ui.painter().clone(),
                };
                paint_drawing(&p, &d, to_screen, zoom);
            });
            out.textures_delta.clear();
            rings_painted(&out.shapes, color).len()
        };
        assert_eq!(strokes(4.0, None), 2, "both rings at a size that shows");
        // 40 mm at 0.02 points per mm: under a pixel.
        assert_eq!(strokes(0.02, None), 0, "a speck");
        let elsewhere = egui::Rect::from_min_size(Pos2::new(500.0, 0.0), egui::vec2(100.0, 100.0));
        assert_eq!(strokes(4.0, Some(elsewhere)), 0, "out of sight");
    }

    /// What painting a sheet of many fills costs (#301 strokes their edges): 2,000 discs of
    /// 64 sides, each a mesh, painted and tessellated as a frame of the sheet preview does.
    /// `cargo test --release -p drift-app perf_sheet_fills -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn perf_sheet_fills() {
        let mut d = Drawing::new(DVec2::new(420.0, 297.0));
        for k in 0..2000 {
            let c = DVec2::new(10.0 + (k % 50) as f64 * 8.0, 10.0 + (k / 50) as f64 * 7.0);
            let ring: Vec<DVec2> = (0..64)
                .map(|i| c + DVec2::from_angle(std::f64::consts::TAU * i as f64 / 64.0) * 3.0)
                .collect();
            let triangles = (1..63).map(|i| [ring[0], ring[i], ring[i + 1]]).collect();
            d.push(
                "Fills",
                Pen::new(0.0).with_color(Rgb([40, 90, 160])),
                Prim::Fill {
                    rings: vec![ring],
                    triangles,
                    mask: false,
                },
            );
        }
        let ctx = egui::Context::default();
        let to_screen = |p: DVec2| Pos2::new(p.x as f32 * 3.0, 900.0 - p.y as f32 * 3.0);
        let mut times = Vec::new();
        for _ in 0..15 {
            let start = std::time::Instant::now();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint_drawing(ui.painter(), &d, to_screen, 3.0);
            });
            out.textures_delta.clear();
            let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
            std::hint::black_box(meshes);
            times.push(start.elapsed().as_secs_f64() * 1e3);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "PERF sheet_fills_frame median_ms={:.2} min_ms={:.2} max_ms={:.2}",
            times[times.len() / 2],
            times[0],
            times[times.len() - 1]
        );
    }

    /// Sheet text zoomed far in (issue #81): past what egui's font atlas holds, it is drawn
    /// as filled outlines, where the laid-out text would have been.
    #[test]
    fn text_zoomed_to_the_maximum_is_outlined() {
        let mut d = Drawing::new(DVec2::new(420.0, 297.0));
        let at = DVec2::new(100.0, 50.0);
        d.text("T", Pen::new(0.25), at, 5.0, Align::Center, "HELLO");
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        // The preview's largest zoom: 200 points per mm, so 5 mm capitals are ~1400 px.
        for zoom in [1.0_f32, 200.0] {
            let to_screen = |p: DVec2| {
                let v = (p - at) * f64::from(zoom);
                Pos2::new(500.0 + v.x as f32, 500.0 - v.y as f32)
            };
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint_drawing(ui.painter(), &d, to_screen, zoom);
            });
            out.textures_delta.clear();
            let mut text = 0;
            let mut points = Vec::new();
            for s in &out.shapes {
                match &s.shape {
                    egui::Shape::Text(t) => {
                        text += 1;
                        for r in &t.galley.rows {
                            for g in &r.row.glyphs {
                                assert!(g.font_height <= MAX_GLYPH_PX * 2.0, "{zoom}");
                            }
                        }
                    }
                    egui::Shape::Mesh(m) => points.extend(m.vertices.iter().map(|v| v.pos)),
                    _ => {}
                }
            }
            if zoom > 100.0 {
                assert_eq!(text, 0);
                assert!(!points.is_empty());
                // Its letters' edges smoothed too (#301).
                assert!(!rings_painted(&out.shapes, Color32::BLACK).is_empty());
                // Centred on `at`, standing on its baseline.
                let r = egui::Rect::from_points(&points);
                assert!((r.center().x - 500.0).abs() < 0.02 * r.width(), "{r:?}");
                assert!((r.bottom() - 500.0).abs() < 0.05 * r.height(), "{r:?}");
            } else {
                assert_eq!(text, 1);
            }
        }
    }

    #[test]
    fn the_preview_prints_and_exports_as_shown() {
        // PDF, SVG and print are made from the sheet's drawing: the construction is in each.
        let d = sheet(true, SheetColours::Colour);
        let svg = drift_io::svg::write(&d);
        let dashes = svg.matches("stroke-dasharray").count();
        assert!(dashes >= 3, "{svg}");
        let off = drift_io::svg::write(&sheet(false, SheetColours::Colour));
        assert!(off.matches("stroke-dasharray").count() < dashes);
    }

    /// A bold, italic sketch text (#502) exports so: its lines carry the style, SVG names
    /// the weight and slant, DXF slants it, and PDF fills the heavier, leaning letters.
    #[test]
    fn bold_and_italic_texts_export_as_set() {
        let export = |bold: bool, italic: bool| {
            let mut doc = Document::new();
            let mut t = SketchText::new("ROOM 101", DVec2::new(10.0, 10.0), 5.0);
            t.bold = bold;
            t.italic = italic;
            doc.add_text(t);
            let mut ed = Editor::new(doc);
            model_drawing(&mut ed, &PatternLibrary::default(), &painter())
        };
        let styles = |d: &Drawing| -> Vec<drift_draft::page::TextStyle> {
            d.items
                .iter()
                .filter_map(|i| match &i.prim {
                    Prim::Text { style, .. } => Some(*style),
                    _ => None,
                })
                .collect()
        };
        let (plain, styled) = (export(false, false), export(true, true));
        assert!(styles(&plain).iter().all(|s| !s.bold && !s.italic));
        let set = styles(&styled);
        assert!(!set.is_empty() && set.iter().all(|s| s.bold && s.italic));

        let svg = drift_io::svg::write(&styled);
        assert!(svg.contains(r#"font-weight="700""#) && svg.contains(r#"font-style="italic""#));
        assert!(!drift_io::svg::write(&plain).contains("font-weight"));

        let dxf = drift_io::dxf::write(&styled, drift_io::dxf::DxfUnits::MM);
        assert!(
            dxf.contains(
                "
 51
"
            ),
            "an oblique angle"
        );
        assert!(
            !drift_io::dxf::write(&plain, drift_io::dxf::DxfUnits::MM).contains(
                "
 51
"
            )
        );

        // In the built-in sans, PDF fills its letters: the bold ones differ from the plain.
        let pdf = |d: &Drawing| drift_io::pdf::write(std::slice::from_ref(d), "Plan");
        assert_ne!(pdf(&plain), pdf(&export(true, false)));
        assert_ne!(pdf(&plain), pdf(&export(false, true)));
    }

    /// #607: CAD has no block drawn with values, so a parametric block is defined once
    /// for each set of values a copy shows, each under a name of its own.
    #[test]
    fn a_parametric_block_exports_one_definition_for_each_set_shown() {
        let item = |w: f64| drift_core::BlockItem {
            hidden: false,
            under: false,
            shape: Shape::Line {
                a: DVec2::ZERO,
                b: DVec2::new(w, 0.0),
            },
            style: Default::default(),
            appearance: Default::default(),
        };
        let set = |name: &str, w: f64| drift_core::ValueSet {
            name: name.into(),
            items: vec![item(w)],
            ..Default::default()
        };
        let mut doc = Document::new();
        let block = doc.add_block(drift_core::Block {
            name: "Table".into(),
            items: vec![item(600.0)],
            sketch: Some(Document::new().into()),
            sets: [
                (1, set("Wide", 900.0)),
                (2, set("", 750.0)),
                (3, set("Unused", 10.0)),
            ]
            .into(),
            ..Default::default()
        });
        for (n, shown) in [0, 1, 1, 2].into_iter().enumerate() {
            let mut copy = drift_core::Instance::new(block, DVec2::new(n as f64 * 2000.0, 0.0));
            copy.set = shown;
            doc.add_instance(copy).unwrap();
        }
        let mut ed = Editor::new(doc);
        let d = cad_drawing(&mut ed, &PatternLibrary::default(), &painter());
        let mut names: Vec<&str> = d.blocks.iter().map(|b| b.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["Table", "Table - 2", "Table - Wide"]);
        let wide = d.blocks.iter().find(|b| b.name == "Table - Wide").unwrap();
        assert!(
            wide.items.iter().any(|it| matches!(
                &it.prim,
                Prim::Line(a, b) if (a.distance(*b) - 900.0).abs() < 1e-6
            )),
            "{:?}",
            wide.items
        );
        let inserts = |name: &str| {
            d.items
                .iter()
                .filter(|it| matches!(&it.prim, Prim::Insert { block, .. } if block == name))
                .count()
        };
        assert_eq!(
            (
                inserts("Table"),
                inserts("Table - Wide"),
                inserts("Table - 2")
            ),
            (1, 2, 1)
        );
    }

    /// A grid line through a plan at 1:50 and at 1:10 on one sheet: its bubble is the same
    /// ring of paper in both, just past the line's end, and it goes with the view's notes and
    /// with the line's layer.
    #[test]
    fn a_grid_bubble_is_the_same_size_on_paper_in_views_at_two_scales() {
        let mut doc = Document::new();
        let grids = doc.add_layer(drift_core::Layer::new("Grid"));
        let (p, q) = (
            doc.add_point(DVec2::new(0.0, 0.0)),
            doc.add_point(DVec2::new(0.0, 500.0)),
        );
        let line = doc.add_line(p, q).unwrap();
        doc.set_style(line, drift_core::LineKind::Center);
        doc.set_entity_layer(line, grids).unwrap();
        doc.add_annotation(drift_core::Annotation::Grid {
            line,
            name: "A".into(),
            heads: [false, true],
            shift: [0.0; 2],
        })
        .unwrap();
        let crop = Bounds {
            min: DVec2::new(-1000.0, -1000.0),
            max: DVec2::new(1000.0, 1500.0),
        };
        let mut sheet = Sheet::new("A-101");
        sheet.title_block = drift_core::TitleBlock::None;
        for (scale, x) in [(50.0, 80.0), (10.0, 280.0)] {
            let view = doc.add_view(drift_core::View::new("Plan", crop, scale));
            sheet
                .viewports
                .push(drift_core::Viewport::new(view, DVec2::new(x, 150.0)));
        }
        let sheet = doc.add_sheet(sheet);
        let mut ed = Editor::new(doc);
        // Each ring as printed: its middle, its size, and its name's height.
        let rings = |ed: &mut Editor| -> Vec<(DVec2, f64, f64)> {
            let s = ed.doc.sheet(sheet).unwrap().clone();
            let views = ed.doc.placed_views(&s);
            let patterns = PatternLibrary::default();
            let d = sheet_drawing(ed, &patterns, &painter(), &s, &views, (1, 1));
            let names = d.items.iter().filter_map(|i| match &i.prim {
                Prim::Text { text, height, .. } if text == "A" => Some(*height),
                _ => None,
            });
            let bands = d.items.iter().filter_map(|i| match &i.prim {
                Prim::Fill {
                    rings, mask: false, ..
                } if rings.len() == 2 => {
                    let b: Bounds = rings[0].iter().map(|p| Bounds::from_point(*p)).collect();
                    Some(((b.min + b.max) * 0.5, b.size().x))
                }
                _ => None,
            });
            bands.zip(names).map(|((c, w), h)| (c, w, h)).collect()
        };
        let found = rings(&mut ed);
        assert_eq!(found.len(), 2, "{found:?}");
        let ((c50, w50, h50), (c10, w10, h10)) = (found[0], found[1]);
        assert!((w50 - w10).abs() < 1e-3 && w50 > 5.0, "{w50} and {w10}");
        assert!((h50 - h10).abs() < 1e-3, "{h50} and {h10}");
        // The ring stands on the line's end, half its size on.
        let s = ed.doc.sheet(sheet).unwrap().clone();
        for (view, (c, w)) in ed.doc.placed_views(&s).iter().zip([(c50, w50), (c10, w10)]) {
            let end = view.to_paper(DVec2::new(0.0, 500.0));
            let gap = c - (end + DVec2::new(0.0, w / 2.0));
            assert!(gap.length() < 0.05, "{c:?} past {end:?}");
        }
        // Without the view's notes, or its line's layer, it isn't drawn there.
        let views: Vec<_> = ed.doc.views().map(|(id, v)| (id, v.clone())).collect();
        let mut quiet = views[0].1.clone();
        quiet.notes = false;
        ed.doc.set_view(views[0].0, quiet);
        assert_eq!(rings(&mut ed).len(), 1);
        let mut bare = views[1].1.clone();
        bare.hidden_layers.insert(grids);
        ed.doc.set_view(views[1].0, bare);
        assert_eq!(rings(&mut ed).len(), 0);
        // Nor on a layer that doesn't print.
        for (id, v) in views {
            ed.doc.set_view(id, v);
        }
        assert_eq!(rings(&mut ed).len(), 2);
        let mut layer = ed.doc.layer(grids).unwrap().clone();
        layer.printable = false;
        ed.doc.set_layer(grids, layer);
        assert_eq!(rings(&mut ed).len(), 0);
    }

    /// The ends of a line on the paper, if it is drawn.
    type DrawnLine = Option<(DVec2, DVec2)>;

    /// A grid line across a plan, its bubbles as printed there: each ring's middle and radius on
    /// the paper, and the line as it is drawn.
    fn cropped_grid(
        ends: (DVec2, DVec2),
        shift: [f64; 2],
        view: drift_core::View,
    ) -> (Vec<(DVec2, f64)>, DrawnLine, Bounds) {
        let mut doc = Document::new();
        let (p, q) = (doc.add_point(ends.0), doc.add_point(ends.1));
        let line = doc.add_line(p, q).unwrap();
        doc.set_style(line, drift_core::LineKind::Center);
        doc.add_annotation(drift_core::Annotation::Grid {
            line,
            name: "A".into(),
            heads: [true, true],
            shift,
        })
        .unwrap();
        let mut sheet = Sheet::new("A-101");
        sheet.title_block = drift_core::TitleBlock::None;
        let view = doc.add_view(view);
        sheet
            .viewports
            .push(drift_core::Viewport::new(view, DVec2::new(200.0, 150.0)));
        let sheet = doc.add_sheet(sheet);
        let mut ed = Editor::new(doc);
        let s = ed.doc.sheet(sheet).unwrap().clone();
        let views = ed.doc.placed_views(&s);
        let frame = views[0].frame.bounds();
        let patterns = PatternLibrary::default();
        let d = sheet_drawing(&mut ed, &patterns, &painter(), &s, &views, (1, 1));
        let rings = d.items.iter().filter_map(|i| match &i.prim {
            Prim::Fill {
                rings, mask: false, ..
            } if rings.len() == 2 => {
                let b: Bounds = rings[0].iter().map(|p| Bounds::from_point(*p)).collect();
                Some(((b.min + b.max) * 0.5, b.size().x / 2.0))
            }
            _ => None,
        });
        let drawn = d.items.iter().find_map(|i| match &i.prim {
            Prim::Line(a, b) if i.pen.line_type == LineType::Center => Some((*a, *b)),
            _ => None,
        });
        (rings.collect(), drawn, frame)
    }

    fn crop_100(notes: bool) -> drift_core::View {
        let crop = Bounds {
            min: DVec2::splat(-1000.0),
            max: DVec2::splat(1000.0),
        };
        let mut view = drift_core::View::new("Plan", crop, 20.0);
        view.notes = notes;
        view
    }

    #[test]
    fn a_grid_bubble_moves_in_to_the_views_crop() {
        let v = DVec2::new;
        let far = (v(300.0, -5000.0), v(300.0, 5000.0));
        let (rings, line, frame) = cropped_grid(far, [0.0; 2], crop_100(true));
        assert_eq!(rings.len(), 2, "{rings:?}");
        let r = rings[0].1;
        // Each touches the crop's edge from inside, on the line, which stops at them.
        let x = rings[0].0.x;
        assert!((x - (frame.center().x + 15.0)).abs() < 0.05, "{x}");
        assert!(
            rings[0].0.distance(v(x, frame.min.y + r)) < 0.05,
            "{rings:?}"
        );
        assert!(
            rings[1].0.distance(v(x, frame.max.y - r)) < 0.05,
            "{rings:?}"
        );
        let (a, b) = line.expect("the line");
        assert!((a.y - (frame.min.y + 2.0 * r)).abs() < 0.05, "{a:?}");
        assert!((b.y - (frame.max.y - 2.0 * r)).abs() < 0.05, "{b:?}");
        // On an elbow the whole of it comes in, and the bubble keeps its distance.
        let (rings, line, _) = cropped_grid(far, [0.0, -8.0], crop_100(true));
        assert!(
            rings[1].0.distance(v(x + 8.0, frame.max.y - r)) < 0.05,
            "{rings:?}"
        );
        let b = line.expect("the line").1;
        assert!((b.y - (frame.max.y - 2.5 * r - 8.0)).abs() < 0.05, "{b:?}");
        // An end whose bubble is inside already stays there; so does its line.
        let near = (v(300.0, -500.0), v(300.0, 5000.0));
        let (rings, line, _) = cropped_grid(near, [0.0; 2], crop_100(true));
        let foot = frame.center().y - 25.0;
        assert!((rings[0].0.y - (foot - r)).abs() < 0.05, "{rings:?}");
        assert!((line.expect("the line").0.y - foot).abs() < 1e-6);
        // Without notes there is no bubble, and the line runs on to the crop.
        let (rings, line, _) = cropped_grid(far, [0.0; 2], crop_100(false));
        let (a, b) = line.expect("the line");
        assert!(rings.is_empty());
        assert!(
            a.y <= frame.min.y + 1e-6 && b.y >= frame.max.y - 1e-6,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn a_grid_bubble_stays_in_a_round_detail_and_on_a_slanting_line() {
        let v = DVec2::new;
        let mut round = crop_100(true);
        let mut of = drift_core::Detail::new(drift_core::ViewId(99), "A");
        of.shape = drift_core::DetailShape::Circle;
        round.detail = Some(of);
        let far = (v(300.0, -5000.0), v(300.0, 5000.0));
        let (rings, _, frame) = cropped_grid(far, [0.0; 2], round);
        let r = rings[0].1;
        for (c, _) in &rings {
            let off = c.distance(frame.center()) + r;
            assert!((off - 50.0).abs() < 0.05, "{c:?} is {off} out");
        }
        let slant = (v(-5000.0, -4000.0), v(5000.0, 4000.0));
        let (rings, line, frame) = cropped_grid(slant, [0.0; 2], crop_100(true));
        let (a, b) = line.expect("the line");
        for ((c, _), end) in rings.iter().zip([a, b]) {
            let half = (*c - frame.center()).abs() + r;
            assert!((half.max_element() - 50.0).abs() < 0.05, "{c:?}");
            assert!(
                (c.distance(end) - r).abs() < 0.05,
                "it stands on the line's end"
            );
        }
        // Set too far to one side for the crop, it comes back as far as fits.
        let (rings, _, frame) = cropped_grid(far, [0.0, -60.0], crop_100(true));
        let c = rings[1].0;
        assert!(
            c.x + r <= frame.max.x + 0.01 && c.x > frame.center().x + 16.0,
            "{c:?}"
        );
        assert!((c.y + r - frame.max.y).abs() < 0.05, "{c:?}");
        // A line outside the crop doesn't put its bubble in it.
        let outside = (v(1010.0, -5000.0), v(1010.0, 5000.0));
        let (rings, _, frame) = cropped_grid(outside, [0.0, 15.0], crop_100(true));
        let seen = |c: DVec2| (c - frame.center()).abs().max_element() < 50.0;
        assert!(!rings.iter().any(|(c, _)| seen(*c)), "{rings:?}");
        // With room for one bubble alone, one of the two is there.
        let mut small = crop_100(true);
        small.size = v(2000.0, 3.0 * r * 20.0);
        let (rings, _, frame) = cropped_grid(far, [0.0; 2], small);
        let half = frame.size() * 0.5;
        let whole = |c: DVec2| ((c - frame.center()).abs() + r).cmple(half + 0.01).all();
        assert_eq!(
            rings.iter().filter(|(c, _)| whole(*c)).count(),
            1,
            "{rings:?}"
        );
        // One that only runs along the edge, with no room for a bubble, is left alone.
        let edge = (v(999.0, -5000.0), v(999.0, 5000.0));
        let (_, line, frame) = cropped_grid(edge, [0.0; 2], crop_100(true));
        assert!(line.expect("the line").1.y >= frame.max.y - 1e-6);
    }

    /// A solid flag prints as one filled teardrop with its label and sheet in the paper's
    /// colour (white) over it; a ring's text prints in ink, over paper inside the ring.
    #[test]
    fn mark_styles_print_their_text_in_ink_or_cut_out() {
        for style in drift_core::MarkStyle::ALL {
            let mut doc = Document::new();
            doc.set_draft_style(drift_core::DraftStyle {
                mark: style,
                ..drift_core::DraftStyle::default()
            });
            doc.add_annotation(drift_core::Annotation::Elevation {
                set: Default::default(),
                more: Vec::new(),
                at: DVec2::ZERO,
                angle: 30.0,
                label: "1".into(),
                sheet: "A-401".into(),
                view: None,
            })
            .unwrap();
            let mut ed = Editor::new(doc);
            let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, true);
            let texts: Vec<(&str, drift_core::Rgb)> = d
                .items
                .iter()
                .filter_map(|i| match &i.prim {
                    Prim::Text { text, .. } => Some((text.as_str(), i.pen.color)),
                    _ => None,
                })
                .collect();
            let ink = if style == drift_core::MarkStyle::Solid {
                drift_core::Rgb([255, 255, 255])
            } else {
                Pen::BLACK
            };
            assert_eq!(texts, vec![("1", ink), ("A-401", ink)], "{style:?}");
            // The label is bold, the sheet regular.
            let bold: Vec<bool> = d
                .items
                .iter()
                .filter_map(|i| match &i.prim {
                    Prim::Text { style, .. } => Some(style.bold),
                    _ => None,
                })
                .collect();
            assert_eq!(bold, vec![true, false], "{style:?}");
            // A ring has paper inside it; the solid teardrop has none.
            let masks = paper_patches(&d.items).len();
            assert_eq!(masks, usize::from(style != drift_core::MarkStyle::Solid));
        }
    }

    /// CAD model space has no paper (its background is the program's, black or white), so
    /// nothing is cut out there: a solid flag is written as a ring, every text in ink, and
    /// a ring's band as solids round an open hole (DXF R12 skips paper patches, so a filled
    /// teardrop would hide its own text).
    #[test]
    fn marks_in_cad_model_space_need_no_paper() {
        for style in drift_core::MarkStyle::ALL {
            let mut doc = Document::new();
            doc.set_draft_style(drift_core::DraftStyle {
                mark: style,
                ..drift_core::DraftStyle::default()
            });
            doc.add_annotation(drift_core::Annotation::Elevation {
                set: Default::default(),
                more: Vec::new(),
                at: DVec2::ZERO,
                angle: 30.0,
                label: "1".into(),
                sheet: "A-401".into(),
                view: None,
            })
            .unwrap();
            let mut ed = Editor::new(doc);
            let d = model_drawing(&mut ed, &PatternLibrary::default(), &painter());
            let texts: Vec<(&str, drift_core::Rgb)> = d
                .items
                .iter()
                .filter_map(|i| match &i.prim {
                    Prim::Text { text, .. } => Some((text.as_str(), i.pen.color)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                texts,
                vec![("1", Pen::BLACK), ("A-401", Pen::BLACK)],
                "{style:?}"
            );
            // The flag's band: the teardrop and its hole, filled by rule or by triangles
            // that cover the band alone (none over the hole's middle).
            let bands: Vec<_> = d
                .items
                .iter()
                .filter_map(|i| match &i.prim {
                    Prim::Fill {
                        rings,
                        triangles,
                        mask: false,
                    } if rings.len() == 2 => Some((rings, triangles)),
                    _ => None,
                })
                .collect();
            assert_eq!(bands.len(), 1, "{style:?}");
            let (rings, triangles) = bands[0];
            let hole = &rings[1];
            let c = hole.iter().fold(DVec2::ZERO, |a, p| a + *p) / hole.len() as f64;
            let inner = (hole[0] - c).length();
            assert!(!triangles.is_empty());
            for t in triangles {
                let mid = (t[0] + t[1] + t[2]) / 3.0;
                assert!((mid - c).length() > inner * 0.99, "{style:?}");
            }
            // And as DXF: solids and ink text (ACI 7), nothing white.
            let dxf = drift_io::dxf::write(&d, drift_io::dxf::DxfUnits::of(&ed.doc.units()));
            assert!(dxf.contains("SOLID"));
            assert!(!dxf.contains("\n 62\n255\n") && !dxf.contains("\n62\n255\n"));
        }
    }

    /// The page of one sheet in `colours` with two views of the same model side by side, the
    /// first set up by `set`. On `Walls` (red, 0.35 mm): a plain line, one blue of its own, a
    /// text, a solid fill, a white-out and a copy of a block; on `Doors`, a line.
    fn two_views(
        colours: SheetColours,
        set: impl Fn(&mut View, [LayerId; 2]),
    ) -> (Drawing, [Bounds; 2]) {
        two_ports(colours, set, |_| {})
    }

    /// [`two_views`], with the views as `place` sets them on the sheet.
    fn two_ports(
        colours: SheetColours,
        set: impl Fn(&mut View, [LayerId; 2]),
        place: impl Fn(&mut [Viewport]),
    ) -> (Drawing, [Bounds; 2]) {
        let mut doc = Document::new();
        let mut walls = Layer::new("Walls");
        walls.color = Some(Rgb([200, 0, 0]));
        walls.weight = drift_core::LineWeight(35);
        let layers = [doc.add_layer(walls), doc.add_layer(Layer::new("Doors"))];
        // (What isn't a curve is made on the current layer.)
        doc.set_current_layer(layers[0]).unwrap();
        line(&mut doc, [0.0, 0.0], [100.0, 0.0], layers[0]);
        let own = line(&mut doc, [0.0, 10.0], [100.0, 10.0], layers[0]);
        let blue = Appearance {
            color: Some(Rgb([0, 0, 220])),
            ..Default::default()
        };
        doc.set_appearance(own, blue).unwrap();
        line(&mut doc, [0.0, 20.0], [100.0, 20.0], layers[1]);
        doc.add_text(SketchText::new("WALL", DVec2::new(0.0, 30.0), 5.0));
        for (x, kind) in [(0.0, FillKind::Solid), (30.0, FillKind::Paper)] {
            let c = [[x, 40.0], [x + 20.0, 40.0], [x + 20.0, 60.0], [x, 60.0]];
            let edges = (0..4)
                .map(|i| line(&mut doc, c[i], c[(i + 1) % 4], layers[0]))
                .collect();
            doc.add_fill(Fill::new(edges, DVec2::new(x + 10.0, 50.0), kind));
        }
        let block = drift_core::Block {
            name: "Post".into(),
            items: vec![drift_core::BlockItem {
                shape: Shape::Circle {
                    center: DVec2::ZERO,
                    radius: 3.0,
                },
                style: LineKind::Solid,
                appearance: Appearance::default(),
                under: false,
                hidden: false,
            }],
            ..Default::default()
        };
        let block = doc.add_block(block);
        doc.add_instance(drift_core::Instance::new(block, DVec2::new(80.0, 50.0)))
            .unwrap();
        let crop = Bounds {
            min: DVec2::new(-10.0, -10.0),
            max: DVec2::new(110.0, 70.0),
        };
        let mut sheet = Sheet::new("A-101");
        sheet.colours = colours;
        for (k, x) in [100.0, 260.0].into_iter().enumerate() {
            let mut view = View::new("Plan", crop, 1.0);
            if k == 0 {
                set(&mut view, layers);
            }
            let id = doc.add_view(view);
            let port = Viewport::new(id, DVec2::new(x, 150.0));
            sheet.viewports.push(port);
        }
        place(&mut sheet.viewports);
        doc.add_sheet(sheet.clone());
        let views = doc.placed_views(&sheet);
        let frames = [0, 1].map(|k| views[k].frame.bounds());
        let mut ed = Editor::new(doc);
        let patterns = PatternLibrary::default();
        let d = sheet_drawing(&mut ed, &patterns, &painter(), &sheet, &views, (1, 1));
        (d, frames)
    }

    /// What of `layer` is drawn in the view framed by `frame`.
    fn seen<'a>(d: &'a Drawing, layer: &str, frame: Bounds) -> Vec<&'a Item> {
        d.items
            .iter()
            .filter(|i| i.layer == layer && i.clip == Some(frame))
            .collect()
    }

    fn look(set: impl Fn(&mut drift_core::LayerLook)) -> drift_core::LayerLook {
        let mut look = drift_core::LayerLook::default();
        set(&mut look);
        look
    }

    #[test]
    fn a_view_draws_a_layer_in_its_own_colour_and_another_view_does_not() {
        let (plain, frames) = two_views(SheetColours::Colour, |_, _| {});
        let green = Rgb([0, 150, 0]);
        let (d, _) = two_views(SheetColours::Colour, |v, [walls, _]| {
            let its = look(|l| {
                l.color = Some(green);
                l.weight = Some(drift_core::LineWeight(70));
                l.line_type = Some(LineType::Dashed);
            });
            v.layer_looks.insert(walls, its);
        });
        let red = Rgb([200, 0, 0]);
        let of = |items: &[&Item], c: Rgb| items.iter().filter(|i| i.pen.color == c).count();
        let (was, now) = (
            seen(&plain, "Walls", frames[0]),
            seen(&d, "Walls", frames[0]),
        );
        assert!(was.len() >= 12, "{}", was.len());
        assert_eq!(was.len(), now.len());
        // Whatever was the layer's red is green: its lines, text, fill and block copy. The
        // line blue of its own stays blue, and the white-out white.
        assert!(of(&was, red) >= 11);
        assert_eq!((of(&now, red), of(&now, green)), (0, of(&was, red)));
        assert_eq!(of(&now, Rgb([0, 0, 220])), 1);
        let whites = |items: &[&Item]| {
            let mask = |i: &&&Item| matches!(i.prim, Prim::Fill { mask: true, .. });
            items.iter().filter(mask).count()
        };
        assert_eq!((whites(&was), whites(&now)), (1, 1));
        let lines = now.iter().filter(|i| matches!(i.prim, Prim::Line(..)));
        for i in lines {
            assert_eq!((i.pen.width, i.pen.line_type), (0.7, LineType::Dashed));
        }
        // The other layer, and the other view, are as they were.
        assert_eq!(
            seen(&d, "Doors", frames[0]),
            seen(&plain, "Doors", frames[0])
        );
        for layer in ["Walls", "Doors"] {
            assert_eq!(seen(&d, layer, frames[1]), seen(&plain, layer, frames[1]));
        }
    }

    #[test]
    fn a_halftoned_layer_prints_grey() {
        for colours in [
            SheetColours::Colour,
            SheetColours::Greyscale,
            SheetColours::BlackWhite,
        ] {
            let (plain, frames) = two_views(colours, |_, _| {});
            let (d, _) = two_views(colours, |v, [walls, doors]| {
                for layer in [walls, doors] {
                    v.layer_looks.insert(layer, look(|l| l.halftone = true));
                }
            });
            for layer in ["Walls", "Doors"] {
                let (was, now) = (seen(&plain, layer, frames[0]), seen(&d, layer, frames[0]));
                assert_eq!(was.len(), now.len());
                for (a, b) in was.iter().zip(&now) {
                    // Each colour as printed, half way to the paper: a white-out stays white.
                    assert_eq!(b.pen.color, on_paper(a.pen.color, 0.5), "{colours:?}");
                    assert_eq!(b.pen.width, a.pen.width);
                }
                assert_eq!(seen(&d, layer, frames[1]), seen(&plain, layer, frames[1]));
            }
            // Black is a mid grey, on a black and white sheet too.
            let door = seen(&d, "Doors", frames[0])[0].pen.color;
            assert_eq!(door, Rgb([128; 3]), "{colours:?}");
            assert!(d.items.iter().all(|i| !i.pen.halftone), "none left to do");
        }
    }

    #[test]
    fn a_view_without_fills_or_text_leaves_out_those_alone() {
        let (plain, frames) = two_views(SheetColours::Colour, |_, _| {});
        let fill = |i: &&Item| matches!(i.prim, Prim::Fill { .. });
        let text = |i: &&Item| matches!(i.prim, Prim::Text { .. });
        for (fills, texts) in [(false, true), (true, false), (false, false)] {
            let (d, _) = two_views(SheetColours::Colour, |v, _| {
                (v.fills, v.texts) = (fills, texts);
            });
            let was = seen(&plain, "Walls", frames[0]);
            let kept: Vec<&Item> = was
                .into_iter()
                .filter(|i| (fills || !fill(i)) && (texts || !text(i)))
                .collect();
            assert_eq!(seen(&d, "Walls", frames[0]), kept, "{fills} {texts}");
            assert_eq!(
                seen(&d, "Walls", frames[1]),
                seen(&plain, "Walls", frames[1])
            );
        }
    }

    /// A 1:`n` view of a wall along x with a door in it, opening down (or `up`), on a sheet.
    fn door_page(n: f64, set: impl Fn(&mut Document, &mut View)) -> Drawing {
        let mut doc = Document::new();
        let layer = doc.add_layer(Layer::new("Walls"));
        let wall_line = line(&mut doc, [0.0, 0.0], [6000.0, 0.0], layer);
        let path = drift_core::Path {
            curves: vec![wall_line],
            closed: false,
        };
        let path = doc.add_path(path).unwrap();
        let wall = doc
            .add_wall(drift_core::Wall::new(path, 200.0, layer))
            .unwrap();
        let mut o = drift_core::Opening::new(wall, 0, 1000.0);
        o.facing = drift_core::WallFace::Right;
        o.symbol = drift_core::Symbol::Library {
            family: "door.single".into(),
            type_name: String::new(),
        };
        doc.add_opening(o).unwrap();
        let mut view = View::new(
            "Plan",
            Bounds {
                min: DVec2::new(-500.0, -2000.0),
                max: DVec2::new(6500.0, 2000.0),
            },
            n,
        );
        view.opening_marks = true;
        set(&mut doc, &mut view);
        let id = doc.add_view(view);
        let mut sheet = Sheet::new("A-101");
        let port = Viewport::new(id, DVec2::new(200.0, 150.0));
        sheet.viewports.push(port);
        doc.add_sheet(sheet.clone());
        drift_geom::walls::regenerate(&mut doc);
        let views = doc.placed_views(&sheet);
        let mut ed = Editor::new(doc);
        let patterns = PatternLibrary::default();
        sheet_drawing(&mut ed, &patterns, &painter(), &sheet, &views, (1, 1))
    }

    /// Where "D01" is written on `d`, and how high.
    fn marked(d: &Drawing) -> Vec<(DVec2, f64)> {
        let texts = d.items.iter().filter_map(|i| match &i.prim {
            Prim::Text {
                text, at, height, ..
            } if text == "D01" => Some((*at, *height)),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn a_view_with_opening_marks_on_draws_d01_at_the_door() {
        let d = door_page(50.0, |_, _| {});
        let at = marked(&d);
        assert_eq!(at.len(), 1, "{at:?}");
        // The door is in the middle of the wall, which is at the view's middle: its mark is
        // above, as it opens down, clear of the wall and near it.
        let (at, height) = at[0];
        assert!((at.x - 200.0).abs() < 6.0, "{at:?}");
        assert!(at.y > 150.0 + 2.0 && at.y < 150.0 + 20.0, "{at:?}");
        // The same size on paper at another scale.
        let (_, other) = marked(&door_page(100.0, |_, _| {}))[0];
        assert!((height - other).abs() < 1e-3, "{height} {other}");
        // On the other side when it opens the other way.
        let up = door_page(50.0, |doc, _| {
            let (id, mut o) = doc.openings().next().map(|(i, o)| (i, o.clone())).unwrap();
            o.facing = o.facing.flipped();
            doc.set_opening(id, o).unwrap();
        });
        assert!(marked(&up)[0].0.y < 148.0);
        // A casement's sash swings out past the other face: its mark is on the room's side.
        let below = |family: &str| {
            let d = door_page(50.0, |doc, _| {
                let (id, mut o) = doc.openings().next().map(|(i, o)| (i, o.clone())).unwrap();
                o.symbol = drift_core::Symbol::Library {
                    family: family.into(),
                    type_name: String::new(),
                };
                doc.set_opening(id, o).unwrap();
            });
            marked(&d)[0].0.y < 150.0
        };
        assert!(below("window.casement") && below("window.casement-pair"));
        assert!(!below("door.double") && !below("opening.cased"));
        // Not with the switch off, out of the crop, or on a layer the view or the drawing
        // leaves out.
        let layer = |doc: &Document| doc.walls().next().unwrap().1.layer;
        type Set<'a> = &'a dyn Fn(&mut Document, &mut View);
        let none: [(&str, Set); 5] = [
            ("off", &|_, v| v.opening_marks = false),
            ("out of the crop", &|_, v| v.size.x = 100.0),
            ("elsewhere", &|_, v| v.center.x = 9000.0),
            ("hidden in the view", &|doc, v| {
                v.hidden_layers.insert(layer(doc));
            }),
            ("not printed", &|doc, _| {
                let id = layer(doc);
                let mut l = doc.layer(id).unwrap().clone();
                l.printable = false;
                doc.set_layer(id, l);
            }),
        ];
        for (what, set) in none {
            let d = door_page(50.0, |doc, v| {
                if what == "out of the crop" {
                    v.center.x = 1000.0;
                }
                set(doc, v);
            });
            assert!(marked(&d).is_empty(), "{what}");
        }
    }

    /// `d`'s items that aren't in a view: the sheet's own.
    fn around(d: &Drawing) -> Vec<&Item> {
        d.items.iter().filter(|i| i.clip.is_none()).collect()
    }

    #[test]
    fn one_view_greyscale_beside_one_in_colour_on_a_colour_sheet() {
        let titled = |ports: &mut [Viewport]| ports.iter_mut().for_each(|p| p.title = true);
        for sheet in SheetColours::ALL {
            let (plain, frames) = two_ports(sheet, |_, _| {}, titled);
            for own in SheetColours::ALL {
                let (d, _) = two_ports(
                    sheet,
                    |_, _| {},
                    |ports| {
                        titled(ports);
                        ports[0].colours = Some(own);
                    },
                );
                // As a sheet in those colours has it; the other view, titles and all else as
                // they were.
                let (want, _) = two_ports(own, |_, _| {}, titled);
                for layer in ["Walls", "Doors"] {
                    assert_eq!(seen(&d, layer, frames[0]), seen(&want, layer, frames[0]));
                    assert_eq!(seen(&d, layer, frames[1]), seen(&plain, layer, frames[1]));
                }
                assert_eq!(around(&d), around(&plain), "{sheet:?} {own:?}");
                assert!(d == plain || own != sheet);
            }
        }
        let greys = |d: &Drawing, frame| {
            let of = seen(d, "Walls", frame);
            of.iter()
                .all(|i| i.pen.color.0.iter().all(|c| *c == i.pen.color.0[0]))
        };
        let (d, frames) = two_ports(
            SheetColours::Colour,
            |_, _| {},
            |ports| {
                ports[0].colours = Some(SheetColours::Greyscale);
            },
        );
        assert!(greys(&d, frames[0]) && !greys(&d, frames[1]));
    }

    #[test]
    fn a_halftone_view_is_at_half_strength_once() {
        for colours in SheetColours::ALL {
            let layer_too = |v: &mut View, [walls, _]: [LayerId; 2]| {
                v.layer_looks.insert(walls, look(|l| l.halftone = true));
            };
            let (plain, frames) = two_views(colours, |_, _| {});
            let half = |ports: &mut [Viewport]| ports[0].halftone = true;
            let (d, _) = two_ports(colours, |_, _| {}, half);
            let (both, _) = two_ports(colours, layer_too, half);
            assert_eq!(d, both, "a layer that is halftone too isn't halved again");
            for layer in ["Walls", "Doors"] {
                let (was, now) = (seen(&plain, layer, frames[0]), seen(&d, layer, frames[0]));
                assert_eq!(was.len(), now.len());
                for (a, b) in was.iter().zip(&now) {
                    assert_eq!(b.pen.color, on_paper(a.pen.color, 0.5));
                }
                assert_eq!(seen(&d, layer, frames[1]), seen(&plain, layer, frames[1]));
            }
        }
    }

    /// The paper of framed views on `d`, by where each comes among its items.
    fn papers(d: &Drawing) -> Vec<usize> {
        let paper = |i: &Item| {
            let mask = matches!(i.prim, Prim::Fill { mask: true, .. });
            mask && i.layer == drift_draft::sheet::FRAME_LAYER
        };
        (0..d.items.len()).filter(|k| paper(&d.items[*k])).collect()
    }

    #[test]
    fn a_clear_view_shows_the_view_under_it() {
        // The second a little over the first.
        let over = |clear: bool| {
            two_ports(
                SheetColours::Colour,
                |_, _| {},
                move |ports| {
                    ports[1].at = ports[0].at + DVec2::new(15.0, 10.0);
                    ports[1].clear = clear;
                },
            )
        };
        let last_of = |d: &Drawing, frame: Bounds| {
            let its = |i: &Item| i.clip == Some(frame);
            d.items.iter().rposition(its).unwrap()
        };
        let (d, frames) = over(false);
        assert_eq!(papers(&d).len(), 2);
        assert!(
            papers(&d)[1] > last_of(&d, frames[0]),
            "it hides the one under it"
        );
        // In an SVG too, which groups by layer: all that is seen through the first one's
        // window, then the second one's paper, then what is seen through its own.
        let svg = drift_io::svg::write(&d);
        let first = svg.rfind("url(#view1)").expect("the first view");
        let second = svg.find("url(#view2)").expect("the second view");
        assert!(first < second, "{svg}");
        let between = &svg[first..second];
        let paper = between.rfind("#ffffff").expect("the second view's paper");
        assert!(between[..paper].contains("</g>"), "{between}");
        let (d, _) = over(true);
        // Nothing of the paper's comes after what is under it, and all of both is there.
        assert_eq!(papers(&d).len(), 1);
        assert!(papers(&d)[0] < last_of(&d, frames[0]));
        for frame in frames {
            assert_eq!(
                seen(&d, "Walls", frame).len(),
                seen(&d, "Walls", frames[0]).len()
            );
        }
        // Its white-out still hides what is under it.
        let white = |i: &&Item| matches!(i.prim, Prim::Fill { mask: true, .. });
        assert_eq!(
            seen(&d, "Walls", frames[1])
                .into_iter()
                .filter(white)
                .count(),
            1
        );
        // A round detail keeps its paper, which hides its corners.
        let round = |v: &mut View, _: [LayerId; 2]| {
            v.size = DVec2::splat(60.0);
            v.detail = Some(drift_core::Detail {
                shape: drift_core::DetailShape::Circle,
                ..drift_core::Detail::new(drift_core::ViewId(1), "A")
            });
        };
        let page =
            |clear: bool| two_ports(SheetColours::Colour, round, move |p| p[0].clear = clear).0;
        assert_eq!(page(true), page(false));
    }

    /// A mark left out below a scale is off a view's page past it, and in the model still.
    #[test]
    fn a_mark_past_its_scale_is_off_the_page_and_in_the_model() {
        use drift_core::{Annotation, MarkSet, Sheet, View, Viewport};
        let v = DVec2::new;
        for (limit, drawn) in [(50.0, true), (20.0, false)] {
            let mut doc = Document::new();
            let mut style = doc.draft_style();
            style.scale = 50.0;
            doc.set_draft_style(style);
            doc.add_annotation(Annotation::Elevation {
                at: v(500.0, 500.0),
                angle: 0.0,
                label: "77".into(),
                sheet: String::new(),
                view: None,
                more: Vec::new(),
                set: MarkSet {
                    coarsest: Some(limit),
                    note: "SIM".into(),
                    ..Default::default()
                },
            })
            .unwrap();
            let crop = drift_core::Bounds {
                min: v(0.0, 0.0),
                max: v(1000.0, 1000.0),
            };
            let view = doc.add_view(View::new("Plan", crop, 50.0));
            let mut sheet = Sheet::new("A-101");
            sheet.viewports.push(Viewport::new(view, v(100.0, 100.0)));
            let id = doc.add_sheet(sheet);
            let sheet = doc.sheet(id).unwrap().clone();
            let views = doc.placed_views(&sheet);
            let mut ed = Editor::new(doc);
            let has = |d: &Drawing| {
                let is = |i: &drift_draft::page::Item| matches!(&i.prim, Prim::Text { text, .. } if text == "77");
                d.items.iter().any(is)
            };
            let library = PatternLibrary::default();
            let page = sheet_drawing(&mut ed, &library, &painter(), &sheet, &views, (1, 1));
            assert_eq!(has(&page), drawn, "1:{limit}");
            assert!(has(&model_drawing(&mut ed, &library, &painter())));
        }
    }

    /// The page of a sheet with two views of `doc` side by side, the first set up by `set`, and
    /// the views' frames.
    fn side_by_side(
        mut doc: Document,
        crop: Bounds,
        set: &dyn Fn(&mut View),
    ) -> (Drawing, [Bounds; 2]) {
        let mut sheet = Sheet::new("A-101");
        for (k, x) in [100.0, 260.0].into_iter().enumerate() {
            let mut view = View::new("Plan", crop, crop.size().x / 120.0);
            view.opening_marks = true;
            if k == 0 {
                set(&mut view);
            }
            let id = doc.add_view(view);
            sheet
                .viewports
                .push(Viewport::new(id, DVec2::new(x, 150.0)));
        }
        doc.add_sheet(sheet.clone());
        let views = doc.placed_views(&sheet);
        let frames = [0, 1].map(|k| views[k].frame.bounds());
        let mut ed = Editor::new(doc);
        let patterns = PatternLibrary::default();
        let d = sheet_drawing(&mut ed, &patterns, &painter(), &sheet, &views, (1, 1));
        (d, frames)
    }

    /// How many items of `d` are seen through `frame`.
    fn through(d: &Drawing, frame: Bounds) -> usize {
        d.items.iter().filter(|i| i.clip == Some(frame)).count()
    }

    #[test]
    fn a_line_hidden_in_one_view_is_drawn_in_the_other() {
        use drift_core::ViewThing;
        let mut doc = Document::new();
        let id = line(&mut doc, [0.0, 0.0], [100.0, 0.0], LayerId::DEFAULT);
        let keep = line(&mut doc, [0.0, 0.0], [0.0, 50.0], LayerId::DEFAULT);
        let mut text = SketchText::new("HALL", DVec2::new(20.0, 20.0), 5.0);
        text.layer = LayerId::DEFAULT;
        let text = doc.add_text(text);
        let ends =
            |doc: &Document, e| -> Vec<EntityId> { doc.get(e).unwrap().kind.points().collect() };
        // One dimension on the line alone, one on an end it shares with a line that stays.
        let (a, b) = (ends(&doc, id), ends(&doc, keep));
        let mut dims = Vec::new();
        for (p, q) in [(a[0], a[1]), (a[1], b[1])] {
            let c = drift_core::Constraint::Distance {
                a: p,
                b: q,
                value: 100.0,
            };
            dims.push(doc.add_constraint(c).unwrap());
        }
        let crop = Bounds {
            min: DVec2::new(-20.0, -20.0),
            max: DVec2::new(120.0, 70.0),
        };
        for stacked in [false, true] {
            let mut doc = doc.clone();
            let mut rules = doc.rules();
            rules.stacked_fills = stacked;
            doc.set_rules(rules);
            let (plain, frames) = side_by_side(doc.clone(), crop, &|_| {});
            let hide = |things: &'static [fn([EntityId; 2], drift_core::TextId) -> ViewThing]| {
                side_by_side(doc.clone(), crop, &|v: &mut View| {
                    v.hidden_things = things.iter().map(|t| t([id, keep], text)).collect();
                })
                .0
            };
            let lines = |d: &Drawing, f: Bounds| {
                let on = |i: &&Item| i.clip == Some(f) && i.layer != ANNOTATION_LAYER;
                d.items
                    .iter()
                    .filter(on)
                    .filter(|i| matches!(i.prim, Prim::Line(..)))
                    .count()
            };
            assert_eq!([0, 1].map(|k| lines(&plain, frames[k])), [2, 2]);
            let d = hide(&[|e, _| ViewThing::Curve(e[0])]);
            assert_eq!([0, 1].map(|k| lines(&d, frames[k])), [1, 2], "{stacked}");
            // Its own dimension goes with it, and the other stays.
            let words = |d: &Drawing, f: Bounds, s: &str| {
                let is = |i: &&Item| {
                    i.clip == Some(f)
                        && matches!(&i.prim, Prim::Text { text, .. } if text.contains(s))
                };
                d.items.iter().filter(is).count()
            };
            assert_eq!(
                words(&plain, frames[0], "100") - words(&d, frames[0], "100"),
                1
            );
            assert!(words(&d, frames[0], "100") >= 1 || words(&plain, frames[0], "100") == 1);
            // Something else hidden takes nothing with it.
            let d = hide(&[|_, t| ViewThing::Text(t)]);
            assert_eq!([0, 1].map(|k| words(&d, frames[k], "HALL")), [0, 1]);
            assert_eq!(through(&plain, frames[0]) - through(&d, frames[0]), 1);
        }
        // The model's own page has it all.
        let mut ed = Editor::new(doc);
        let whole = model_drawing(&mut ed, &PatternLibrary::default(), &painter());
        assert!(
            whole
                .items
                .iter()
                .any(|i| matches!(&i.prim, Prim::Text { text, .. } if text == "HALL"))
        );
    }

    #[test]
    fn a_thing_restyled_in_one_view_beats_its_own_color_there() {
        use drift_core::ViewThing;
        let green = Rgb([0, 150, 0]);
        let its = look(|l| {
            l.color = Some(green);
            l.weight = Some(drift_core::LineWeight(70));
            l.line_type = Some(LineType::Dashed);
            l.halftone = true;
        });
        // (The line blue of its own is the second drawn: `two_views`.)
        let own = ViewThing::Curve(EntityId(6));
        let (plain, frames) = two_views(SheetColours::Colour, |_, _| {});
        let (d, _) = two_views(SheetColours::Colour, |v, _| {
            v.thing_looks.insert(own, its);
        });
        let blue = |d: &Drawing, k: usize| {
            let of = |i: &&&Item| i.pen.color == Rgb([0, 0, 220]);
            seen(d, "Walls", frames[k]).iter().filter(of).count()
        };
        assert_eq!([0, 1].map(|k| blue(&plain, k)), [1, 1]);
        assert_eq!([0, 1].map(|k| blue(&d, k)), [0, 1]);
        let changed: Vec<Pen> = seen(&d, "Walls", frames[0])
            .iter()
            .zip(seen(&plain, "Walls", frames[0]))
            .filter(|(a, b)| a.pen != b.pen)
            .map(|(a, _)| a.pen)
            .collect();
        assert_eq!(changed.len(), 1);
        assert_eq!(
            (changed[0].width, changed[0].line_type),
            (0.7, LineType::Dashed)
        );
        // (At half strength, its green is lighter.)
        assert!(changed[0].color != green && changed[0].color.0[1] > changed[0].color.0[0]);
    }

    /// Two walls joined at a corner and a door in the first.
    fn corner() -> (Document, [drift_core::WallId; 2], drift_core::OpeningId) {
        let mut doc = Document::new();
        let p = [[0.0, 0.0], [4000.0, 0.0], [4000.0, 3000.0]]
            .map(|[x, y]| doc.add_point(DVec2::new(x, y)));
        let mut wall = |a, b| {
            let l = doc.add_line(a, b).unwrap();
            doc.set_style(l, LineKind::Construction);
            let path = drift_core::Path {
                curves: vec![l],
                closed: false,
            };
            let path = doc.add_path(path).unwrap();
            doc.add_wall(drift_core::Wall::new(path, 200.0, LayerId::DEFAULT))
                .unwrap()
        };
        let walls = [wall(p[0], p[1]), wall(p[1], p[2])];
        let mut door = drift_core::Opening::new(walls[0], 0, 900.0);
        door.at = drift_core::OpeningAt::from_start(1000.0);
        door.mark = Some("D77".into());
        let door = doc.add_opening(door).unwrap();
        drift_geom::walls::regenerate(&mut doc);
        (doc, walls, door)
    }

    #[cfg(feature = "dwg")]
    #[test]
    fn heights_and_sills_change_nothing_exported() {
        let (doc, walls, door) = corner();
        let mut high = doc.clone();
        high.set_wall_height(Some(2700.0.into())).unwrap();
        let mut wall = high.wall(walls[1]).unwrap().clone();
        wall.height = Some(1100.0.into());
        high.set_wall(walls[1], wall).unwrap();
        let mut o = high.opening(door).unwrap().clone();
        o.sill = Some(900.0.into());
        high.set_opening(door, o).unwrap();
        assert_ne!(high, doc);
        let (mut was, mut now) = (Editor::new(doc), Editor::new(high));
        let patterns = PatternLibrary::default();
        for format in [CadFormat::Dwg, CadFormat::Dxf, CadFormat::DxfR12] {
            let write = |ed| cad_file(ed, &patterns, &painter(), format).unwrap();
            assert!(write(&mut was) == write(&mut now), "{format:?}");
        }
    }

    /// The area (mm²) of what is filled on a model page.
    fn filled_area(d: &Drawing) -> f64 {
        let tri = |t: &[DVec2; 3]| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() * 0.5;
        let of = |i: &Item| match &i.prim {
            Prim::Fill {
                triangles,
                mask: false,
                ..
            } => triangles.iter().map(tri).sum(),
            _ => 0.0,
        };
        d.items.iter().map(of).sum()
    }

    #[test]
    fn a_picked_wall_is_exported_with_its_faces_its_door_and_its_fill() {
        let (doc, walls, _) = corner();
        let centre = |ed: &Editor, w| ed.wall_curves(w);
        let mut ed = Editor::new(doc);
        let patterns = PatternLibrary::default();
        let painter = painter();
        let page = |ed: &mut Editor| {
            let only = Scope::of_selection(ed, None);
            model_page(ed, &patterns, &painter, only.as_ref(), false)
        };
        let whole = page(&mut ed);
        let lines = |d: &Drawing| {
            let is = |i: &&Item| !matches!(i.prim, Prim::Fill { .. });
            d.items.iter().filter(is).count()
        };
        assert!(lines(&whole) > 0 && filled_area(&whole) > 0.0);
        // Both walls picked (by their centrelines, which don't print): all of it.
        ed.selection = walls.iter().flat_map(|w| centre(&ed, *w)).collect();
        let both = page(&mut ed);
        assert_eq!(lines(&both), lines(&whole));
        assert!((filled_area(&both) - filled_area(&whole)).abs() < 1.0);
        assert_eq!(both.size, whole.size);
        // The one without the door: its faces, and its part of the fill they share, square
        // to the mitre.
        ed.selection = centre(&ed, walls[1]).into_iter().collect();
        let one = page(&mut ed);
        assert!(
            lines(&one) > 0 && lines(&one) < lines(&whole),
            "{}",
            lines(&one)
        );
        let left = filled_area(&one);
        assert!((left - 200.0 * 3000.0).abs() < 1.0, "{left}");
        assert!(one.size.x < 1000.0 && one.size.y > 2900.0, "{}", one.size);
        // The one with it: the door's symbol comes along.
        ed.selection = centre(&ed, walls[0]).into_iter().collect();
        let other = page(&mut ed);
        assert!(
            lines(&other) > lines(&one),
            "{} {}",
            lines(&other),
            lines(&one)
        );
        assert!(other.size.x > 3900.0, "{}", other.size);
    }

    #[test]
    fn views_by_themselves_are_as_their_sheet_has_them_without_the_sheet() {
        let (doc, ..) = corner();
        let crop = Bounds {
            min: DVec2::new(-500.0, -1500.0),
            max: DVec2::new(4500.0, 3500.0),
        };
        let mut doc = doc;
        let mut sheet = Sheet::new("A-101");
        for x in [100.0, 260.0] {
            let id = doc.add_view(View::new("Plan", crop, crop.size().x / 120.0));
            sheet
                .viewports
                .push(Viewport::new(id, DVec2::new(x, 150.0)));
        }
        doc.add_sheet(sheet.clone());
        let views = doc.placed_views(&sheet);
        let frames = [0, 1].map(|k| views[k].frame.bounds());
        let mut ed = Editor::new(doc);
        let patterns = PatternLibrary::default();
        let whole = sheet_drawing(&mut ed, &patterns, &painter(), &sheet, &views, (1, 1));
        let one = views_drawing(&mut ed, &patterns, &painter(), &sheet, &views[1..]);
        // Everything of the second view, where the sheet has it, and nothing else: no title,
        // no title block, nothing of the first.
        assert_eq!(through(&one, frames[1]), through(&whole, frames[1]));
        assert!(through(&one, frames[1]) > 0);
        assert_eq!(through(&one, frames[0]), 0);
        assert!(
            !one.items
                .iter()
                .any(|i| matches!(i.prim, Prim::Text { .. }))
        );
        assert!(
            whole
                .items
                .iter()
                .any(|i| matches!(i.prim, Prim::Text { .. }))
        );
        let b = one.bounds();
        let (f, near) = (frames[1], DVec2::splat(0.2));
        assert!((f.min - near).cmple(b.min).all() && (f.max + near).cmpge(b.max).all());
    }

    #[test]
    fn a_hidden_wall_takes_its_door_and_its_part_of_the_fill() {
        use drift_core::ViewThing;
        let (doc, walls, door) = corner();
        let crop = Bounds {
            min: DVec2::new(-500.0, -1500.0),
            max: DVec2::new(4500.0, 3500.0),
        };
        let page = |t: ViewThing| {
            side_by_side(doc.clone(), crop, &move |v: &mut View| {
                v.hidden_things.insert(t);
            })
        };
        let (plain, frames) = side_by_side(doc.clone(), crop, &|_| {});
        let filled = |d: &Drawing, f: Bounds| -> f64 {
            // (Not the ring of the door's mark.)
            let on = |i: &&Item| i.clip == Some(f) && i.layer != ANNOTATION_LAYER;
            let n = crop.size().x / 120.0;
            let tri = |t: &[DVec2; 3]| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() * 0.5 * n * n;
            let of = |i: &Item| match &i.prim {
                Prim::Fill {
                    triangles,
                    mask: false,
                    ..
                } => triangles.iter().map(tri).sum(),
                _ => 0.0,
            };
            d.items.iter().filter(on).map(of).sum()
        };
        let marks = |d: &Drawing, f: Bounds| {
            let is = |i: &&Item| {
                i.clip == Some(f) && matches!(&i.prim, Prim::Text { text, .. } if text == "D77")
            };
            d.items.iter().filter(is).count()
        };
        assert_eq!([0, 1].map(|k| marks(&plain, frames[k])), [1, 1]);
        let whole = filled(&plain, frames[0]);
        // The wall with the door: the other's fill alone is left, square to its mitre.
        let (d, _) = page(ViewThing::Wall(walls[0]));
        assert_eq!([0, 1].map(|k| marks(&d, frames[k])), [0, 1]);
        let left = filled(&d, frames[0]);
        assert!((left - 200.0 * 3000.0).abs() < 1.0, "{left}");
        assert!((filled(&d, frames[1]) - whole).abs() < 1.0);
        // The door alone: its symbol and mark go, and the wall keeps its cut.
        let (d, _) = page(ViewThing::Opening(door));
        assert_eq!([0, 1].map(|k| marks(&d, frames[k])), [0, 1]);
        assert!((filled(&d, frames[0]) - whole).abs() < 1.0);
        assert!(through(&d, frames[0]) < through(&plain, frames[0]));
    }

    #[test]
    fn a_dimension_prints_at_its_own_line_weight() {
        use drift_core::{AnnotationRef, Constraint, LineWeight, StyleOverride};
        let mut p = crate::sheet_notes::tests::plan();
        // The model's own in the view, and the sheet's: each with a neighbour as they come.
        let c = Constraint::Distance {
            a: p.a,
            b: p.b,
            value: 1000.0,
        };
        let own = StyleOverride {
            line_weight: Some(LineWeight(50)),
            ..Default::default()
        };
        for (y, own) in [(15.0, own), (25.0, StyleOverride::default())] {
            let id = p.ed.doc.add_constraint(c).unwrap();
            p.ed.place_dimension(id, DVec2::new(0.0, y));
            p.ed.doc
                .set_style_override(AnnotationRef::Dimension(id), own);
        }
        let on_sheet = p.dimension();
        let doc = &mut p.ed.doc;
        let mut a = doc.sheet_annotation(p.sheet, on_sheet).unwrap().clone();
        a.set_look(StyleOverride {
            line_weight: Some(LineWeight::HAIRLINE),
            ..Default::default()
        });
        doc.set_sheet_annotation(p.sheet, on_sheet, a).unwrap();
        let painter = crate::sheet_notes::tests::painter();
        let mut patterns = PatternLibrary::default();
        let pages = sheet_pages(&mut p.ed, &mut patterns, &painter, "", PdfPlacement::Fit);
        // How thick the lines square to the measured one are, by how far off it they reach.
        let mut widths: Vec<(i64, f64)> = pages[0]
            .items
            .iter()
            .filter(|i| i.layer == ANNOTATION_LAYER)
            .filter_map(|i| match i.prim {
                Prim::Line(a, b) if (a.x - b.x).abs() < 1e-6 => {
                    let far = |p: DVec2| p.y - 150.0;
                    let far = if far(a).abs() > far(b).abs() {
                        far(a)
                    } else {
                        far(b)
                    };
                    Some((far.round() as i64, i.pen.width))
                }
                _ => None,
            })
            .collect();
        widths.sort_by(|a, b| a.partial_cmp(b).unwrap());
        widths.dedup();
        assert_eq!(widths, [(-12, HAIRLINE), (17, 0.5), (27, THIN)]);
    }

    /// A 2 × 2 picture: red, green; blue, half-clear grey.
    const FOUR: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 90, 90, 90, 128,
    ];
    const TINY_JPEG: &[u8] = include_bytes!("../../drift-io/tests/fixtures/tiny.jpg");

    /// A drawing with a PNG 40 square at (10, 10) and a JPEG 30 × 15 at (60, 10), turned a
    /// quarter about its corner and cut to its first pixel, at 60% strength.
    fn with_pictures() -> Editor {
        let mut ed = Editor::new(Document::new());
        let png = drift_io::picture::png_file(2, 2, &FOUR, None);
        let png = drift_io::picture::read_picture(&png).unwrap();
        ed.place_picture("four.png", png, DVec2::new(10.0, 10.0), 40.0)
            .unwrap();
        let jpeg = drift_io::picture::read_picture(TINY_JPEG).unwrap();
        let id = ed
            .place_picture("photo.jpg", jpeg, DVec2::new(60.0, 10.0), 30.0)
            .unwrap();
        ed.update_underlay(id, "test", |u| {
            u.angle = 90.0;
            u.opacity = 0.6;
        });
        // (Turned, its first pixel runs from the corner up 15 and left 15.)
        ed.crop_underlay(id, Some((DVec2::new(60.0, 10.0), DVec2::new(45.0, 25.0))))
            .unwrap();
        ed
    }

    fn pictures_of(d: &Drawing) -> Vec<&drift_draft::page::PicturePrim> {
        d.items
            .iter()
            .filter_map(|i| match &i.prim {
                Prim::Picture(p) => Some(&**p),
                _ => None,
            })
            .collect()
    }

    /// An Illustrator file leaves pictures out, and has the rest of the page.
    #[test]
    fn an_illustrator_file_has_all_but_the_pictures() {
        let mut ed = with_pictures();
        ed.doc.begin();
        let a = ed.doc.add_point(DVec2::new(10.0, 10.0));
        let b = ed.doc.add_point(DVec2::new(50.0, 10.0));
        ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
        let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
        assert_eq!(pictures_of(&d).len(), 2);
        let art = drift_io::ai::read(&drift_io::ai::write(&d).unwrap().0, "page").unwrap();
        let import = drift_io::vector::to_import(&art, &Default::default());
        assert_eq!(import.entities.len(), 1);
    }

    /// #755: placed pictures are on the page where they are in the drawing, cut to their
    /// crop, in the order they stack.
    #[test]
    fn placed_pictures_are_on_the_exported_page_where_they_are() {
        let mut ed = with_pictures();
        let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
        // The page fits what shows: x 10 to 60, y 10 to 50, and the margin round it.
        let m = MODEL_MARGIN;
        assert!(
            d.size.distance(DVec2::new(50.0 + 2.0 * m, 40.0 + 2.0 * m)) < 1e-9,
            "{:?}",
            d.size
        );
        let shift = DVec2::splat(m - 10.0);
        let pictures = pictures_of(&d);
        assert_eq!(pictures.len(), 2);
        let (png, jpeg) = (pictures[0], pictures[1]);
        assert!(
            png.at.distance(DVec2::new(10.0, 50.0) + shift) < 1e-9,
            "{:?}",
            png.at
        );
        assert!(png.across.distance(DVec2::new(40.0, 0.0)) < 1e-9);
        assert!(png.down.distance(DVec2::new(0.0, -40.0)) < 1e-9);
        assert!(png.region.is_none() && png.jpeg.is_none());
        assert_eq!(png.opacity, 1.0);
        // The JPEG, turned: its top-left pixel's corner is left of its corner, its rows run
        // up and its columns right.
        assert!(
            jpeg.at.distance(DVec2::new(45.0, 10.0) + shift) < 1e-9,
            "{:?}",
            jpeg.at
        );
        assert!(
            jpeg.across.distance(DVec2::new(0.0, 30.0)) < 1e-9,
            "{:?}",
            jpeg.across
        );
        assert!(
            jpeg.down.distance(DVec2::new(15.0, 0.0)) < 1e-9,
            "{:?}",
            jpeg.down
        );
        assert_eq!(jpeg.opacity, 0.6);
        let region = jpeg.region.as_ref().expect("cropped");
        let mut b = Bounds::EMPTY;
        region.iter().for_each(|p| b.include(*p));
        assert!(
            b.min.distance(DVec2::new(45.0, 10.0) + shift) < 1e-9,
            "{b:?}"
        );
        assert!(
            b.max.distance(DVec2::new(60.0, 25.0) + shift) < 1e-9,
            "{b:?}"
        );

        // Hidden, on a layer that doesn't print, or beneath the drawing: not on the page.
        let ids: Vec<_> = ed.doc.underlays().map(|(id, _)| id).collect();
        ed.update_underlay(ids[0], "test", |u| u.visible = false);
        ed.update_underlay(ids[1], "test", |u| u.layer = None);
        let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
        assert!(pictures_of(&d).is_empty());
    }

    /// #755: a PDF holds each picture once, a JPEG as the file it is and a PNG's clear parts
    /// as a soft mask, and draws them in place: clipped to the crop, at their strength.
    #[test]
    fn placed_pictures_export_to_pdf() {
        let mut ed = with_pictures();
        let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
        let pdf = drift_io::pdf::write(&[d.clone(), d], "Pictures");
        let parsed = lopdf::Document::load_mem(&pdf).expect("a PDF that reads");
        let images: Vec<&lopdf::Stream> = parsed
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .filter(|s| {
                s.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(&b"Image"[..])
            })
            .collect();
        // Two pictures and the PNG's mask, though they are on two pages.
        assert_eq!(images.len(), 3);
        let filter = |s: &lopdf::Stream| {
            s.dict
                .get(b"Filter")
                .and_then(|o| o.as_name())
                .ok()
                .map(<[u8]>::to_vec)
        };
        let jpeg = images
            .iter()
            .find(|s| filter(s).as_deref() == Some(b"DCTDecode"))
            .expect("the JPEG as it is");
        assert_eq!(jpeg.content, TINY_JPEG);
        let png = images
            .iter()
            .find(|s| s.dict.has(b"SMask"))
            .expect("the PNG with its mask");
        assert_eq!(
            png.decompressed_content().unwrap(),
            [255, 0, 0, 0, 255, 0, 0, 0, 255, 90, 90, 90]
        );
        let mask = images
            .iter()
            .find(|s| !s.dict.has(b"SMask") && filter(s).as_deref() == Some(b"FlateDecode"))
            .expect("the mask");
        assert_eq!(mask.decompressed_content().unwrap(), [255, 255, 255, 128]);
        for page in parsed.page_iter() {
            let content = parsed.get_page_content(page);
            let content = String::from_utf8_lossy(&content);
            // 40 mm is 113.386 points: the PNG's square, its rows down from the top.
            let m = MODEL_MARGIN;
            let at = |x: f64, y: f64| {
                let pt = |v: f64| {
                    let s = format!("{:.3}", v * 72.0 / 25.4);
                    s.trim_end_matches('0').trim_end_matches('.').to_owned()
                };
                format!("{} {}", pt(x - 10.0 + m), pt(y - 10.0 + m))
            };
            let whole = format!("q\n113.386 0 0 113.386 {} cm\n/Im0 Do\nQ", at(10.0, 10.0));
            assert!(content.contains(&whole), "{content}");
            // The JPEG: clipped, at 60% (153 of 255), turned.
            assert!(
                content.contains("h W n\n/Ga153 gs\n0 85.039 -42.52 0 "),
                "{content}"
            );
            assert!(content.contains("/Im1 Do"), "{content}");
        }
    }

    /// #755: an SVG holds the pictures in itself, a JPEG as its file, placed by a matrix and
    /// a cropped one in a clip path.
    #[test]
    fn placed_pictures_export_to_svg() {
        let mut ed = with_pictures();
        let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
        let svg = drift_io::svg::write(&d);
        let m = MODEL_MARGIN;
        // The PNG: 2 pixels over 40 mm, its top-left corner at the top of the page's margin.
        let png = format!(
            r#"<g><image width="2" height="2" preserveAspectRatio="none" transform="matrix(20 0 0 20 {m} {m})" href="data:image/png;base64,"#
        );
        assert!(svg.contains(&png), "{svg}");
        assert!(
            svg.contains(r#"href="data:image/jpeg;base64,/9j/"#),
            "{svg}"
        );
        assert!(
            svg.contains(r#"<clipPath id="crop"#) && svg.contains(r##" clip-path="url(#crop"##)
        );
        assert!(svg.contains(r#" opacity="0.6">"#), "{svg}");
        // It reads back as XML, pictures and all.
        assert!(roxmltree::Document::parse(&svg).is_ok());
    }

    /// #755: a PNG of the drawing shows the pictures' pixels where they are, and nothing of
    /// what a crop hides.
    #[test]
    fn placed_pictures_export_to_png() {
        let mut ed = with_pictures();
        let d = model_page(&mut ed, &PatternLibrary::default(), &painter(), None, false);
        let size = crate::agent::raster::PngSize::Width(600);
        let ground = crate::agent::raster::Ground::White;
        let (pixmap, _) = crate::agent::raster::model_picture(&d, 1.0, size, ground, None).unwrap();
        let k = f64::from(pixmap.width()) / d.size.x;
        let m = MODEL_MARGIN;
        let at = |x: f64, y: f64| {
            let (px, py) = ((x - 10.0 + m) * k, (d.size.y - (y - 10.0 + m)) * k);
            let c = pixmap.pixel(px as u32, py as u32).unwrap();
            [c.red(), c.green(), c.blue()]
        };
        // The PNG's four pixels, each in the middle of its quarter (the last half-clear grey
        // on white).
        assert_eq!(at(15.0, 45.0), [255, 0, 0]);
        assert_eq!(at(45.0, 45.0), [0, 255, 0]);
        assert_eq!(at(15.0, 15.0), [0, 0, 255]);
        let grey = at(45.0, 15.0);
        assert!(grey.iter().all(|v| (170..=176).contains(v)), "{grey:?}");
        // The JPEG's first pixel, red at 60% on white; above its crop, white paper.
        // (Clear of the PNG, which it overlaps from 45 to 50.)
        let red = at(56.0, 17.0);
        assert!(red[0] > 240 && (90..125).contains(&red[1]), "{red:?}");
        assert_eq!(at(56.0, 32.0), [255, 255, 255]);
    }
}
