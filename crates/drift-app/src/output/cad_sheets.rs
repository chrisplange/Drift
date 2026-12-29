//! Sheets in a DWG or DXF: the model once, and each sheet a layout whose views are viewports onto
//! it.
//!
//! A viewport shows the model less the layers frozen in it, each layer with a look of its own
//! there. What a view shows otherwise than that can say (a thing it hides or restyles, a hatch
//! sized on paper at another scale) is, in the file, on a layer of its own beside the thing's,
//! "Walls (by view)"; the views that need it so freeze those layers, and have what is on them
//! drawn on the paper by the code that prints it. So are a view's dimensions and notes, always.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{
    Bounds, DVec2, EntityId, FillId, FillKind, InstanceId, Layer, LayerId, LineKind, PlacedView,
    Rgb, SheetColours, SheetId, TextId,
};
use drift_draft::page::{Drawing, HALFTONE, Item, LayerInfo, Pen, Prim, on_paper};
use drift_edit::editor::Editor;
use drift_edit::fills::PatternLibrary;
use drift_edit::stack::FillRef;
use drift_io::cad::cad_name;
use drift_io::cad::layouts::{Layout, LayoutView, write_layouts};
use eframe::egui;

use super::{
    ANNOTATION_LAYER, CadFormat, DEFAULT_FILL, HAIRLINE, Looks, PAPER, Scope, Space, annotations,
    by_block, centre_lines, drawn_note, full_size, linework, pen_for, sheet_with,
};

/// What of the model is on layers of its own in the file, for views to leave out and draw
/// themselves; and what those layers are called.
#[derive(Debug, Default)]
pub(super) struct Apart {
    scope: Scope,
    names: BTreeMap<LayerId, String>,
    /// The layer of the model's own dimensions and notes, which shows in no viewport.
    pub(super) annotations: String,
}

impl Apart {
    /// The layer something on `id` is on here, if it is one `of` these.
    pub(super) fn layer(&self, id: LayerId, of: impl Fn(&Scope) -> bool) -> Option<&str> {
        let name = self.names.get(&id).filter(|_| of(&self.scope));
        name.map(String::as_str)
    }

    /// Say how its layers look: as those they are beside.
    pub(super) fn declare(&self, ed: &Editor, d: &mut Drawing) {
        for (id, name) in &self.names {
            if let Some(layer) = ed.doc.layer(*id) {
                d.layer(LayerInfo {
                    name: name.clone(),
                    ..info(layer)
                });
            }
        }
        if self.annotations != ANNOTATION_LAYER {
            d.layer(LayerInfo {
                name: self.annotations.clone(),
                color: Pen::BLACK,
                width: super::THIN,
                line_type: drift_core::LineType::Continuous,
            });
        }
    }
}

/// A layer as the file has it.
fn info(layer: &Layer) -> LayerInfo {
    LayerInfo {
        name: layer.name.clone(),
        color: layer.color.unwrap_or(Pen::BLACK),
        width: layer.weight.mm(),
        line_type: layer.line_type,
    }
}

/// `name`, or `name (2)`, ...: one that none of `taken` is, whatever the case.
fn free_name(name: &str, taken: &mut BTreeSet<String>) -> String {
    let named = |k: usize| match k {
        1 => name.to_owned(),
        k => format!("{name} ({k})"),
    };
    let free = |n: &String| !taken.contains(&cad_name(n).to_lowercase());
    let name = (1..).map(named).find(free).unwrap_or_default();
    taken.insert(cad_name(&name).to_lowercase());
    name
}

/// Something of the model that is drawn, and can be left out, by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Thing {
    Curve(EntityId),
    Text(TextId),
    Copy(InstanceId),
    Fill(FillId),
}

/// A thing in its place in the drawing order.
struct Drawn {
    thing: Thing,
    layer: LayerId,
    bounds: Bounds,
    /// It hides what is under it.
    covers: bool,
}

fn covers(kind: &FillKind) -> bool {
    match kind {
        FillKind::Paper | FillKind::Solid => true,
        FillKind::Hatch(h) => h.background.is_some(),
    }
}

/// What the model draws, bottom first, as [`linework`] does. (A copy is there for its fills, and
/// again for its lines.)
fn drawing_order(ed: &mut Editor) -> Vec<Drawn> {
    let shapes = ed.fill_shapes();
    let copies = ed.copy_fills();
    let stack = ed.doc.rules().stacked_fills.then(|| ed.stack());
    let ed = &*ed;
    let doc = &ed.doc;
    let mut all = Vec::new();
    let mut add = |thing, layer: LayerId, bounds: Bounds, covers| {
        let shows = doc.layer(layer).is_some_and(|l| l.visible && l.printable);
        if shows && !bounds.is_empty() {
            all.push(Drawn {
                thing,
                layer,
                bounds,
                covers,
            });
        }
    };
    let fill = |r: FillRef, add: &mut dyn FnMut(Thing, LayerId, Bounds, bool)| match r {
        FillRef::Fill(id) => {
            if let (Some(f), Some(shape)) = (doc.fill(id), shapes.get(&id)) {
                let b = shape.region.bounds;
                add(Thing::Fill(id), f.layer, b, covers(&f.kind));
            }
        }
        FillRef::Copy(copy, index) => {
            let at = copies.binary_search_by_key(&(copy, index), |c| (c.instance, c.index));
            if let Some(c) = at.ok().and_then(|at| copies.get(at)) {
                let b = c.region.bounds;
                add(Thing::Copy(copy), c.fill.layer, b, covers(&c.fill.kind));
            }
        }
    };
    let curve = |id: EntityId, add: &mut dyn FnMut(Thing, LayerId, Bounds, bool)| {
        if let (Some(e), Some(shape)) = (doc.get(id), doc.shape(id))
            && !e.kind.is_point()
        {
            add(Thing::Curve(id), e.layer, shape.bounds(), false);
        }
    };
    let copy = |id: InstanceId, add: &mut dyn FnMut(Thing, LayerId, Bounds, bool)| {
        if let Some(c) = doc.instance(id) {
            add(Thing::Copy(id), c.layer, ed.instance_bounds(id), false);
        }
    };
    // (Copies in a category slot go at their slot's top: `slot` is which copies these are.)
    let slot_of = |id: InstanceId| stack.as_ref().and_then(|s| s.copy_slot.get(&id).copied());
    let slot_top = |on: LayerId, slot: i32, add: &mut dyn FnMut(Thing, LayerId, Bounds, bool)| {
        let own = doc.instances();
        for (id, _) in own.filter(|(id, c)| c.layer == on && slot_of(*id) == Some(slot)) {
            copy(id, add);
        }
    };
    let top = |on: Option<LayerId>, add: &mut dyn FnMut(Thing, LayerId, Bounds, bool)| {
        for (id, t) in doc.texts().filter(|(_, t)| on.is_none_or(|l| t.layer == l)) {
            ed.ensure_text_font(&t.font, t.bold);
            let b = ed.text_outline(id).map_or(Bounds::EMPTY, |o| o.bounds);
            add(Thing::Text(id), t.layer, b, false);
        }
        let own = doc.instances();
        for (id, _) in
            own.filter(|(id, c)| on.is_none_or(|l| c.layer == l && slot_of(*id).is_none()))
        {
            copy(id, add);
        }
    };
    let Some(stack) = stack.as_ref() else {
        for id in ed.fills_in_order() {
            fill(FillRef::Fill(id), &mut add);
        }
        for c in copies.iter() {
            fill(FillRef::Copy(c.instance, c.index), &mut add);
        }
        let ranks = doc.layer_ranks();
        let mut curves: Vec<_> = doc
            .iter()
            .map(|(id, e)| (ranks.get(&e.layer), id))
            .collect();
        curves.sort();
        for (_, id) in curves {
            curve(id, &mut add);
        }
        top(None, &mut add);
        return all;
    };
    for (k, g) in stack.groups.iter().enumerate() {
        if let Some(r) = g.fill {
            fill(r, &mut add);
        }
        for id in &g.under {
            copy(*id, &mut add);
        }
        for id in &g.curves {
            curve(*id, &mut add);
        }
        if let Some(layer) = g.layer
            && stack.tops.get(&layer) == Some(&k)
        {
            top(Some(layer), &mut add);
        }
        if let (Some(layer), Some(slot)) = (g.layer, g.slot)
            && stack.is_slot_top(k, layer, slot)
        {
            slot_top(layer, slot, &mut add);
        }
    }
    all
}

/// Copies that hide, in the file, what prints over them: a copy is one thing there, drawn at the
/// top of its layer, fills and all.
fn buries(order: &[Drawn]) -> BTreeSet<InstanceId> {
    let mut last = BTreeMap::new();
    for (k, d) in order.iter().enumerate() {
        if let Thing::Copy(id) = d.thing {
            last.insert(id, k);
        }
    }
    let over = |(k, d): (usize, &Drawn)| {
        let Thing::Copy(id) = d.thing else {
            return None;
        };
        let to = *last.get(&id).filter(|_| d.covers)?;
        let mut between = order.get(k + 1..to)?.iter();
        let hides = |o: &Drawn| o.thing != d.thing && o.bounds.intersects(&d.bounds);
        between.any(hides).then_some(id)
    };
    order.iter().enumerate().filter_map(over).collect()
}

/// Add to `apart` what must go with it onto the paper, which is all over the viewport: what is
/// drawn over any of it, and hides it or would be hidden.
fn close(order: &[Drawn], apart: &mut BTreeSet<Thing>) {
    loop {
        let before = apart.len();
        // What of it is drawn so far: all, and that which covers.
        let (mut all, mut over) = (Vec::<Bounds>::new(), Vec::<Bounds>::new());
        for d in order {
            let under = if d.covers { &all } else { &over };
            if apart.contains(&d.thing) || under.iter().any(|b| b.intersects(&d.bounds)) {
                apart.insert(d.thing);
                all.push(d.bounds);
                if d.covers {
                    over.push(d.bounds);
                }
            }
        }
        // (A copy is drawn in two places, so again until it is all.)
        if apart.len() == before {
            return;
        }
    }
}

/// How a view prints what is by layer, and what isn't.
struct Prints<'a> {
    ed: &'a Editor,
    looks: Option<Looks>,
    colours: SheetColours,
    halftone: bool,
}

impl<'a> Prints<'a> {
    fn of(ed: &'a Editor, v: &PlacedView, sheet: SheetColours) -> Self {
        Self {
            ed,
            looks: Looks::of(&ed.doc, v),
            colours: v.colours.unwrap_or(sheet),
            halftone: v.halftone,
        }
    }

    /// Everything as it is in the model.
    fn plain(&self) -> bool {
        self.looks.is_none() && self.colours == SheetColours::Colour && !self.halftone
    }

    fn look<'b>(&'b self, id: LayerId, layer: &'b Layer) -> &'b Layer {
        let looks = self.looks.as_ref();
        looks.and_then(|l| l.layers.get(&id)).unwrap_or(layer)
    }

    /// Colour `c` of something on layer `id`, as it prints.
    fn color(&self, id: LayerId, c: Rgb, fill: bool) -> Rgb {
        let c = self.colours.map(c, fill);
        let half = self
            .looks
            .as_ref()
            .is_some_and(|l| l.halftone.contains(&id));
        if half || self.halftone {
            on_paper(c, HALFTONE)
        } else {
            c
        }
    }

    /// Layer `id` as it looks in the viewport.
    fn layer(&self, id: LayerId, layer: &Layer) -> LayerInfo {
        let look = info(self.look(id, layer));
        LayerInfo {
            name: layer.name.clone(),
            color: self.color(id, look.color, false),
            ..look
        }
    }

    /// Whether the viewport shows what the file has in `file` as it prints, in `want`. What the
    /// file says is as its layer is follows that.
    fn shows(&self, (id, layer): (LayerId, &Layer), file: Pen, want: Pen, of: Of) -> bool {
        let (own, there) = (info(layer), self.layer(id, layer));
        let color = if file.color == own.color {
            there.color
        } else {
            file.color
        };
        if color != self.color(id, want.color, of == Of::Area) {
            return false;
        }
        if of != Of::Line {
            return true;
        }
        let width = if (file.width - own.width).abs() < 1e-9 {
            there.width
        } else {
            file.width
        };
        let line_type = if file.line_type == own.line_type {
            there.line_type
        } else {
            file.line_type
        };
        (width - want.width).abs() < 1e-9 && line_type == want.line_type
    }

    /// The same of a fill.
    fn shows_fill(&self, f: &drift_core::Fill) -> bool {
        let Some(layer) = self.ed.doc.layer(f.layer) else {
            return true;
        };
        let look = self.look(f.layer, layer);
        let (file, want) = (
            f.color.or(layer.fill_colour()),
            f.color.or(look.fill_colour()),
        );
        let on = (f.layer, layer);
        match &f.kind {
            FillKind::Paper => true,
            FillKind::Solid => {
                // (The tint it prints, as it is written.)
                let tint = |c| {
                    if f.opacity < 1.0 {
                        on_paper(c, f.opacity)
                    } else {
                        c
                    }
                };
                let pen =
                    |c: Option<Rgb>| Pen::new(0.0).with_color(tint(c.unwrap_or(DEFAULT_FILL)));
                self.shows(on, pen(file), pen(want), Of::Area)
            }
            FillKind::Hatch(h) => {
                let width = f.weight.map_or(HAIRLINE, |w| w.mm().max(HAIRLINE));
                let pen = |c: Option<Rgb>| Pen::new(width).with_color(c.unwrap_or(Pen::BLACK));
                let back = h.background.is_none_or(|c| {
                    let pen = Pen::new(0.0).with_color(c);
                    self.shows(on, pen, pen, Of::Area)
                });
                back && self.shows(on, pen(file), pen(want), Of::Line)
            }
        }
    }

    /// The same of a copy of a block: what isn't as the copy's layer is, is its own.
    fn shows_copy(&self, copy: &drift_core::Instance) -> bool {
        let doc = &self.ed.doc;
        let (Some(layer), Some((items, fills))) = (doc.layer(copy.layer), doc.drawn_block(copy))
        else {
            return true;
        };
        let id = copy.layer;
        let there = self.layer(id, layer).color;
        let look = self.look(id, layer);
        let own = |c: Rgb, fill: bool| self.color(id, c, fill) == c;
        let lines = items.iter().filter(|i| !i.hidden).all(|i| {
            let as_layer = by_block(i.style, i.appearance).color;
            i.style == LineKind::Construction
                || as_layer
                || own(pen_for(i.style, i.appearance, layer).color, false)
        });
        // (A copy on a hairline layer has a weight of its own in the file.)
        let pen = |l: &Layer| pen_for(LineKind::Solid, drift_core::Appearance::default(), l);
        let lines = lines && self.shows((id, layer), pen(layer), pen(look), Of::Line);
        let mut fills = fills.iter().filter(|f| !f.hidden);
        lines
            && fills.all(|f| {
                let solid = match &f.kind {
                    FillKind::Paper => return true,
                    FillKind::Solid => true,
                    FillKind::Hatch(h) => {
                        if h.background.is_some_and(|c| !own(c, true)) {
                            return false;
                        }
                        false
                    }
                };
                match f.color {
                    Some(c) => own(if solid { on_paper(c, f.opacity) } else { c }, solid),
                    // (By block it is as strong as its lines are.)
                    None if solid && f.opacity < 1.0 => false,
                    // By block, where the layer's fills are as its lines; else as they are.
                    None if layer.fill_color.is_none() => {
                        let c = look.fill_colour();
                        let none = if solid { DEFAULT_FILL } else { Pen::BLACK };
                        c.is_none() && !solid || self.color(id, c.unwrap_or(none), solid) == there
                    }
                    None => {
                        let (was, is) = (layer.fill_color, look.fill_colour());
                        was == is.map(|c| self.color(id, c, solid))
                    }
                }
            })
    }
}

/// What a pen is of: a line has a width and a type besides its colour; a fill's colour prints
/// otherwise than a line's.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Line,
    Text,
    Area,
}

/// What of the model a viewport can't show as `v` prints it.
fn differs(
    ed: &Editor,
    (order, buries): (&[Drawn], &BTreeSet<InstanceId>),
    v: &PlacedView,
    sheet: SheetColours,
    n: f64,
) -> BTreeSet<Thing> {
    let doc = &ed.doc;
    let out = ed.left_out(&BTreeSet::new(), &v.hidden_things);
    let looks = doc.thing_looks_of(&v.thing_looks, &out);
    let prints = Prints::of(ed, v, sheet);
    let plain = prints.plain();
    let crop = Bounds::from_center_half_size(v.center, v.turn.sides(v.frame.size) * v.scale * 0.5);
    let rescaled = !drift_core::sheets::same_scale(v.scale, n);
    // A hatch sized on paper is as big there at every scale; the model's is for the one.
    let on_paper =
        |f: &drift_core::Fill| rescaled && matches!(&f.kind, FillKind::Hatch(h) if !h.model);
    let edges = if v.construction {
        ed.fill_edges()
    } else {
        BTreeSet::default()
    };
    let is = |d: &&Drawn| {
        let seen = d.bounds.intersects(&crop);
        match d.thing {
            Thing::Curve(id) => {
                let Some(e) = doc.get(id) else { return false };
                if e.style == LineKind::Construction {
                    // (The file has none.)
                    return v.construction && seen && !edges.contains(&id);
                }
                let layer = doc.layer_of(id);
                let pen = |l: &Layer| pen_for(e.style, e.appearance, l);
                out.hides(id)
                    || looks.entities.contains_key(&id)
                    || !plain
                        && !prints.shows(
                            (e.layer, layer),
                            pen(layer),
                            pen(prints.look(e.layer, layer)),
                            Of::Line,
                        )
            }
            Thing::Text(id) => {
                let Some((t, layer)) = doc.text(id).and_then(|t| Some((t, doc.layer(t.layer)?)))
                else {
                    return false;
                };
                let pen = |l: &Layer| pen_for(LineKind::Solid, t.appearance, l);
                out.text(id)
                    || looks.texts.contains_key(&id)
                    || !v.texts && seen
                    || !plain
                        && !prints.shows(
                            (t.layer, layer),
                            pen(layer),
                            pen(prints.look(t.layer, layer)),
                            Of::Text,
                        )
            }
            Thing::Fill(id) => {
                let Some(f) = doc.fill(id) else { return false };
                out.fill(id)
                    || out.cuts(id)
                    || looks.fills.contains_key(&id)
                    || seen && (!v.fills || on_paper(f))
                    || !plain && !prints.shows_fill(f)
            }
            Thing::Copy(id) => {
                let Some(c) = doc.instance(id) else {
                    return false;
                };
                let Some((items, fills)) = doc.drawn_block(c) else {
                    return false;
                };
                let mut fills = fills.iter().filter(|f| !f.hidden);
                let built = |i: &drift_core::BlockItem| i.style == LineKind::Construction;
                out.copy(id)
                    || looks.copies.contains_key(&id)
                    || seen && v.construction && items.iter().any(built)
                    || seen && fills.any(|f| !v.fills || on_paper(f))
                    || seen && buries.contains(&id)
                    || !prints.shows_copy(c)
            }
        }
    };
    order.iter().filter(is).map(|d| d.thing).collect()
}

/// Text's paper-coloured background isn't written, as in the model; every other patch of paper is.
/// (A mark's, inside its ring, comes just before the ring, round the same hole.)
fn less_text_backgrounds(items: &mut Vec<Item>, from: usize) {
    let mut keep: Vec<bool> = Vec::new();
    for (i, item) in items.iter().enumerate().skip(from) {
        keep.push(match &item.prim {
            Prim::Fill {
                rings,
                triangles,
                mask: true,
            } if triangles.is_empty() && item.layer == ANNOTATION_LAYER => {
                matches!(items.get(i + 1).map(|n| &n.prim), Some(Prim::Fill { rings: band, mask: false, .. })
                    if band.len() == 2 && band.get(1) == rings.first())
            }
            _ => true,
        });
    }
    let mut keep = std::iter::repeat_n(true, from.min(items.len())).chain(keep);
    items.retain(|_| keep.next().unwrap_or(true));
}

/// Paper over what of a grid line is past the bubble it ends at in the view, which comes in to its
/// crop: the viewport shows the whole line (but for one it doesn't show, or that is `apart`).
fn grid_ends(ed: &Editor, s: &Space, apart: Option<&Scope>, d: &mut Drawing) {
    let shown = |id: &EntityId| {
        let Some(e) = ed.doc.get(*id) else {
            return false;
        };
        let layer = ed.doc.layer_of(*id);
        s.draws(e.layer, layer)
            && !s.out.hides(*id)
            && e.style != LineKind::Construction
            && super::stroked(e.appearance, layer)
            && apart.is_none_or(|a| !a.entities.contains(id))
    };
    for (id, cut) in s.grids.into_iter().flatten().filter(|(id, _)| shown(id)) {
        let (Some(drift_core::Shape::Line { a, b }), drift_core::Shape::Line { a: c, b: e }) =
            (ed.doc.shape(*id), *cut)
        else {
            continue;
        };
        for (from, to) in [(c, a), (e, b)].map(|(p, q)| (s.at(p), s.at(q))) {
            let along = (to - from).normalize_or_zero();
            if from.distance(to) < 1e-6 || along == DVec2::ZERO {
                continue;
            }
            let side = along.perp() * 0.5;
            let c = [from - side, to - side, to + side, from + side];
            let patch = Prim::Fill {
                rings: vec![c.to_vec()],
                triangles: vec![[c[0], c[1], c[2]], [c[0], c[2], c[3]]],
                mask: true,
            };
            let pen = Pen::new(0.0).with_color(PAPER);
            d.items
                .push(super::item(ANNOTATION_LAYER, pen, patch, s.clip));
        }
    }
}

/// The model and `sheets` as layouts (in their order in the set, whatever order they are given
/// in), and what to say of what didn't go in as it is in the drawing.
pub(super) fn write(
    ed: &mut Editor,
    patterns: &PatternLibrary,
    painter: &egui::Painter,
    format: CadFormat,
    sheets: &[SheetId],
) -> Result<(Vec<u8>, Option<String>), String> {
    let count = ed.doc.sheets().count();
    let chosen: Vec<_> = (ed.doc.sheets().enumerate())
        .filter(|(_, (id, _))| sheets.contains(id))
        .map(|(k, (_, s))| (k + 1, s.clone(), ed.doc.placed_views(s)))
        .collect();
    let n = ed.doc.draft_style().scale;
    let order = drawing_order(ed);
    let buries = buries(&order);

    // What each view shows its own way; and all of it, which every such view draws itself.
    let mut things = BTreeSet::new();
    let own: Vec<Vec<bool>> = chosen
        .iter()
        .map(|(_, sheet, views)| {
            let of = |v: &PlacedView| {
                let its = differs(ed, (&order, &buries), v, sheet.colours, n);
                let any = !its.is_empty();
                things.extend(its);
                any
            };
            views.iter().map(of).collect()
        })
        .collect();
    close(&order, &mut things);
    let apart = apart(ed, &order, &things);

    let model = full_size(ed, patterns, painter, true, Some(&apart));
    let mut pages = Vec::new();
    for ((k, sheet, views), own) in chosen.iter().zip(&own) {
        let mut under = Vec::new();
        let mut done = 0;
        let font = ed.drawing_font();
        let mut page = sheet_with(
            ed,
            (patterns, painter),
            sheet,
            views,
            (*k, count),
            &mut |ed, s, (i, papered), d| {
                // (The paper under it is nothing to see, but over a view before it.)
                let frame = views[i].frame.bounds();
                let over = views[..i]
                    .iter()
                    .any(|v| v.frame.bounds().intersects(&frame));
                if papered && !over {
                    d.items.pop();
                }
                under.push(d.items.len());
                let mut paper = Drawing::new(d.size);
                paper.font.clone_from(&font);
                if own[i] {
                    let s = Space {
                        only: Some(&apart.scope),
                        ..*s
                    };
                    linework(ed, patterns, &s, &mut paper);
                }
                grid_ends(ed, s, own[i].then_some(&apart.scope), &mut paper);
                centre_lines(ed, s, &mut paper);
                annotations(ed, painter, s, &mut paper);
                less_text_backgrounds(&mut paper.items, 0);
                paper.crop_to_windows();
                paper.layers.into_iter().for_each(|l| d.layer(l));
                d.items.extend(paper.items);
                done = d.items.len();
            },
        );
        less_text_backgrounds(&mut page.items, done);
        let ports = views.iter().zip(own).zip(under);
        let ports =
            ports.map(|((v, own), after)| port(ed, v, sheet.colours, (*own, after), &apart));
        let ports: Vec<LayoutView> = ports.collect();
        pages.push((crate::app::sheet_editor::sheet_label(sheet), page, ports));
    }
    let layouts: Vec<Layout> = (pages.iter())
        .map(|(name, page, views)| Layout {
            name,
            page,
            views: views.clone(),
        })
        .collect();
    let units = drift_io::dxf::DxfUnits::of(&ed.doc.units());
    let bytes = write_layouts(&model, &layouts, units, format == CadFormat::Dwg)?;
    Ok((bytes, drawn_note(model.dims.drawn)))
}

/// `things` as what is on layers of their own, and the names of those.
fn apart(ed: &Editor, order: &[Drawn], things: &BTreeSet<Thing>) -> Apart {
    let doc = &ed.doc;
    let mut taken: BTreeSet<String> = (doc.layers())
        .map(|(_, l)| cad_name(&l.name).to_lowercase())
        .collect();
    let mut to = Apart {
        annotations: free_name(ANNOTATION_LAYER, &mut taken),
        ..Default::default()
    };
    for d in order.iter().filter(|d| things.contains(&d.thing)) {
        match d.thing {
            Thing::Curve(id) => {
                to.scope.entities.insert(id);
                // (The file has no construction lines to be on it.)
                if doc
                    .get(id)
                    .is_some_and(|e| e.style == LineKind::Construction)
                {
                    continue;
                }
            }
            Thing::Text(id) => _ = to.scope.texts.insert(id),
            Thing::Copy(id) => _ = to.scope.instances.insert(id),
            Thing::Fill(id) => _ = to.scope.fills.insert(id),
        }
        if !to.names.contains_key(&d.layer)
            && let Some(layer) = doc.layer(d.layer)
        {
            let name = free_name(&format!("{} (by view)", layer.name), &mut taken);
            to.names.insert(d.layer, name);
        }
    }
    to
}

/// `v` as a viewport over `after` of the page's items, `own` if it draws what is `apart` itself.
fn port(
    ed: &Editor,
    v: &PlacedView,
    sheet: SheetColours,
    (own, after): (bool, usize),
    apart: &Apart,
) -> LayoutView {
    let prints = Prints::of(ed, v, sheet);
    let mut frozen = vec![apart.annotations.clone()];
    let mut looks = Vec::new();
    for (id, layer) in ed.doc.layers() {
        let twin = apart.names.get(&id);
        let hidden = v.hidden_layers.contains(&id);
        if hidden {
            frozen.push(layer.name.clone());
        }
        if let Some(twin) = twin.filter(|_| hidden || own) {
            frozen.push(twin.clone());
        }
        let look = prints.layer(id, layer);
        if !hidden && look != info(layer) {
            looks.extend(twin.filter(|_| !own).map(|name| LayerInfo {
                name: name.clone(),
                ..look.clone()
            }));
            looks.push(look);
        }
    }
    LayoutView {
        after,
        frame: v.frame.bounds(),
        round: v.is_round(),
        center: v.center,
        scale: v.scale,
        turn: v.turn,
        frozen,
        looks,
    }
}

#[cfg(test)]
#[path = "cad_sheets_tests.rs"]
mod tests;
