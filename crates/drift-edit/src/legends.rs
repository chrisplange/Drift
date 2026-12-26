//! The rows of a sheet's legends ([`drift_core::legends`]): what its views draw, found as they
//! draw it (their layers, what they hide and have look their own way, their crops).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use drift_core::blocks::AS_DRAWN;
use drift_core::tables::number_order;
use drift_core::{
    BlockId, BlockItem, Bounds, DVec2, Document, Fill, FillKind, FillStyle, Layer, LayerId,
    LayerLook, LeftOut, LegendInk, LegendKey, LegendRow, LineKind, LineType, LineWeight,
    PlacedView, Printed, Rgb, Shape, Sheet, SheetAnnotation, SheetId, Shows, Swatch, TableSource,
    ThingLooks,
};
use drift_geom::regions::Region;

use crate::editor::Editor;
use crate::fills::{CopyFill, FillShape, PatternLibrary};
use crate::tags::TagAreas;

/// What a sheet's tables and tags read that takes the drawing's areas to find.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetFacts {
    pub areas: Rc<TagAreas>,
    /// The rows of its legends, in their usual order, by what each lists and whose.
    legends: Vec<(Listed, Rc<Vec<LegendRow>>)>,
}

/// What a legend lists, and whose.
type Listed = (TableSource, Shows);

impl SheetFacts {
    pub fn of_areas(areas: Rc<TagAreas>) -> Self {
        Self {
            areas,
            legends: Vec::new(),
        }
    }

    /// Every row a legend of `source` can have here: none for one that wasn't looked for.
    pub fn legend(&self, source: TableSource, shows: Shows) -> &[LegendRow] {
        let mut all = self.legends.iter();
        all.find(|(of, _)| *of == (source, shows))
            .map_or(&[], |(_, rows)| rows)
    }
}

/// What a view's placement is, as far as a legend goes: not where it is on the paper.
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    view: drift_core::ViewId,
    crop: Bounds,
    scale: f64,
    printed: Printed,
}

impl Placed {
    fn of(v: &PlacedView) -> Self {
        Self {
            view: v.id,
            crop: v.crop(),
            scale: v.scale,
            printed: Printed {
                colours: v.colours,
                halftone: v.halftone,
                turn: v.turn,
            },
        }
    }
}

/// The rows found last for a sheet's legend.
pub(crate) struct Kept {
    of: (SheetId, TableSource, Shows),
    revision: u64,
    shapes: Rc<BTreeMap<drift_core::FillId, FillShape>>,
    views: Vec<Placed>,
    rows: Rc<Vec<LegendRow>>,
}

/// As many as are kept.
const MOST_KEPT: usize = 16;

/// What a pass over a view's things needs to know of it.
struct Seen<'a> {
    crop: Bounds,
    round: bool,
    /// Curves as chords within this of them (model mm).
    tolerance: f64,
    out: &'a LeftOut,
    looks: ThingLooks,
    /// The layers it draws, as they look in it, and whether in halftone.
    layers: BTreeMap<LayerId, (Layer, bool)>,
    place: Placed,
}

impl<'a> Seen<'a> {
    fn new(doc: &'a Document, v: &PlacedView, out: &'a LeftOut) -> Self {
        let layers = doc.layers().filter(|(id, l)| {
            let shown = l.visible && l.printable;
            shown && !out.layer(*id)
        });
        let layers = layers.map(|(id, l)| match v.layer_looks.get(&id) {
            Some(look) => (id, (look.on(l), look.halftone)),
            None => (id, (l.clone(), false)),
        });
        Self {
            crop: v.crop(),
            round: v.is_round(),
            tolerance: drift_core::tolerance::FLATTEN_MM * v.scale,
            out,
            looks: if v.thing_looks.is_empty() {
                ThingLooks::default()
            } else {
                doc.thing_looks_of(&v.thing_looks, out)
            },
            layers: layers.collect(),
            place: Placed::of(v),
        }
    }

    /// Whether any of the way through `points` is in what it shows, or `inside` its edge.
    fn crosses(&self, points: &[DVec2], inside: f64) -> bool {
        if let [p] = points {
            return self.has(*p, inside);
        }
        let crop = Bounds {
            min: self.crop.min + inside,
            max: self.crop.max - inside,
        };
        points.windows(2).any(|w| {
            let [a, b] = [w[0], w[1]];
            if self.round {
                let c = self.crop.center();
                let along = b - a;
                let t = (c - a).dot(along) / along.length_squared().max(f64::MIN_POSITIVE);
                self.has(a + along * t.clamp(0.0, 1.0), inside)
            } else {
                crop.clip_segment(a, b).is_some()
            }
        })
    }

    fn has(&self, p: DVec2, inside: f64) -> bool {
        if self.round {
            p.distance(self.crop.center()) <= self.crop.size().x * 0.5 - inside
        } else {
            p.cmpge(self.crop.min + inside).all() && p.cmple(self.crop.max - inside).all()
        }
    }

    fn shape(&self, shape: &Shape) -> bool {
        self.crop.intersects(&shape.bounds()) && self.crosses(&shape.flatten(self.tolerance), 0.0)
    }

    /// Whether any of a filled area shows. (All of a joined wall's, though part of it is hidden.)
    fn region(&self, r: &Region) -> bool {
        if !self.crop.intersects(&r.bounds) {
            return false;
        }
        let edge = std::iter::once(&r.outer).chain(&r.holes).any(|l| {
            let mut ring = l.polygon(self.tolerance);
            ring.extend(ring.first().copied());
            // (One that only comes up to the crop's edge isn't seen.)
            self.crosses(&ring, self.tolerance)
        });
        edge || r.contains(self.crop.center())
    }

    fn printed(&self, on: LayerId, look: Option<&LayerLook>) -> Printed {
        let layer = self.layers.get(&on).is_some_and(|(_, half)| *half);
        Printed {
            halftone: self.place.printed.halftone || layer || look.is_some_and(|l| l.halftone),
            ..self.place.printed
        }
    }
}

/// The line type a curve prints in: none for one that doesn't print, or is only construction.
fn line_type(
    style: LineKind,
    own: Option<LineType>,
    layer: &Layer,
    look: Option<&LayerLook>,
) -> Option<LineType> {
    let type_ = own.unwrap_or(layer.line_type);
    if style == LineKind::Construction || !type_.is_stroked() {
        return None;
    }
    let type_ = if style == LineKind::Center {
        LineType::Center
    } else {
        type_
    };
    Some(look.and_then(|l| l.line_type).unwrap_or(type_))
}

fn item_type(it: &BlockItem, layer: &Layer, look: Option<&LayerLook>) -> Option<LineType> {
    let own = it.appearance.line_type;
    line_type(it.style, own, layer, look).filter(|_| !it.hidden)
}

/// A row as it is found: what it looks like is what others are joined to it by.
type Look = (Option<String>, Option<Rgb>, Option<Rgb>, u8);

#[derive(Default)]
struct Rows {
    met: HashSet<LegendKey>,
    rows: Vec<LegendRow>,
    looks: HashMap<Look, usize>,
}

impl Rows {
    fn push(&mut self, key: LegendKey, swatch: Swatch, printed: Printed) {
        self.met.insert(key.clone());
        self.rows.push(LegendRow {
            keys: vec![key],
            swatch,
            printed,
            name: String::new(),
            type_name: String::new(),
            says: String::new(),
        });
    }

    /// A fill of the drawing or of a copy that `v` draws, unless one like it was met.
    fn fill(&mut self, v: &Seen, f: &Fill, look: Option<&LayerLook>, region: &Region) {
        let Some((layer, _)) = v.layers.get(&f.layer) else {
            return;
        };
        let own = look.and_then(|l| l.color).or(f.color);
        let ink = own.map_or(LegendInk::Layer(f.layer), LegendInk::Own);
        let (key, pattern, background, opacity) = match &f.kind {
            FillKind::Paper => return,
            FillKind::Solid => {
                let opacity = (f.opacity.clamp(0.0, 1.0) * 100.0).round() as u8;
                (LegendKey::Solid { opacity, ink }, None, None, opacity)
            }
            FillKind::Hatch(h) => {
                let pattern = h.pattern.to_lowercase();
                let background = h.background;
                let key = LegendKey::Hatch {
                    pattern: pattern.clone(),
                    background,
                    ink,
                };
                (key, Some(pattern), background, 100)
            }
        };
        if self.met.contains(&key) || !v.region(region) {
            return;
        }
        let color = own.or(layer.fill_colour());
        // (A hatch with no colour is in ink.)
        let shown = color.or(pattern.is_some().then_some(Rgb([0; 3])));
        match self
            .looks
            .get(&(pattern.clone(), background, shown, opacity))
        {
            Some(row) => {
                self.met.insert(key.clone());
                self.rows[*row].keys.push(key);
            }
            None => {
                let at = self.rows.len();
                self.looks.insert((pattern, background, shown, opacity), at);
                let style = FillStyle {
                    color,
                    ..FillStyle::of(f)
                };
                let scale = v.place.scale;
                self.push(key, Swatch::Fill { style, scale }, v.printed(f.layer, look));
            }
        }
    }

    fn line_type(&mut self, v: &Seen, of: Option<LineType>, shows: impl FnOnce() -> bool) {
        let Some(line_type) = of else { return };
        let key = LegendKey::LineType(line_type);
        if self.met.contains(&key) || !shows() {
            return;
        }
        let swatch = Swatch::Line {
            color: None,
            weight: LineWeight(25),
            line_type,
        };
        // (In ink, whatever draws it: none of a view's halftone.)
        let printed = Printed {
            halftone: false,
            ..v.place.printed
        };
        self.push(key, swatch, printed);
    }

    /// Something drawn on layer `on`: a line or a text, or else a fill.
    fn layer(&mut self, v: &Seen, on: LayerId, line: bool, shows: impl FnOnce() -> bool) {
        let Some((layer, _)) = v.layers.get(&on) else {
            return;
        };
        let key = LegendKey::Layer(on);
        let met = self.met.contains(&key);
        let at = || self.rows.iter().position(|r| r.keys.contains(&key));
        // (One met by a fill alone has a line from the first that is drawn.)
        let filled = |k: &usize| line && matches!(self.rows[*k].swatch, Swatch::Fill { .. });
        let had = met.then(at).flatten().filter(filled);
        if met && had.is_none() || !shows() {
            return;
        }
        let swatch = if line {
            Swatch::Line {
                color: layer.color,
                weight: layer.weight,
                line_type: layer.line_type,
            }
        } else {
            let style = FillStyle {
                kind: FillKind::Solid,
                color: layer.fill_colour(),
                ..FillStyle::default()
            };
            let scale = v.place.scale;
            Swatch::Fill { style, scale }
        };
        match had {
            Some(k) => {
                self.rows[k].printed = v.printed(on, None);
                self.rows[k].swatch = swatch;
            }
            None => self.push(key, swatch, v.printed(on, None)),
        }
    }
}

impl Editor {
    /// What `sheet`'s tables and tags read ([`SheetFacts`]), and the legends of `also` were they
    /// put there. Nothing is looked for unless something on it reads it.
    pub fn sheet_facts(
        &mut self,
        id: SheetId,
        sheet: &Sheet,
        also: &[(TableSource, Shows)],
    ) -> Rc<SheetFacts> {
        let mut wanted: BTreeSet<(usize, usize)> = BTreeSet::new();
        let place = |source: TableSource, shows: Shows| {
            let source = TableSource::ALL.iter().position(|s| *s == source);
            let shows = Shows::ALL.iter().position(|s| *s == shows);
            source.zip(shows)
        };
        for a in sheet.annotations.values() {
            if let SheetAnnotation::Table(t) = a
                && t.source.is_legend()
            {
                wanted.extend(place(t.source, t.shows));
            }
        }
        for (source, shows) in also.iter().filter(|(s, _)| s.is_legend()) {
            wanted.extend(place(*source, *shows));
        }
        let legends = wanted.into_iter().map(|(source, shows)| {
            let of = (TableSource::ALL[source], Shows::ALL[shows]);
            (of, self.legend_rows(id, sheet, of.0, of.1))
        });
        let legends = legends.collect();
        Rc::new(SheetFacts {
            areas: self.tag_areas(sheet),
            legends,
        })
    }

    /// Every row a legend of `source` on `sheet` (sheet `id`, as it is here) can have, in the usual
    /// order: what its views draw, or with [`Shows::Sheets`] those of every sheet in the index
    /// too. While something is being changed, the rows as they were.
    pub fn legend_rows(
        &mut self,
        id: SheetId,
        sheet: &Sheet,
        source: TableSource,
        shows: Shows,
    ) -> Rc<Vec<LegendRow>> {
        let of = (id, source, shows);
        let kept = self.legends_kept.iter().position(|k| k.of == of);
        if let Some(k) = kept
            && self.doc.in_transaction()
        {
            return self.legends_kept[k].rows.clone();
        }
        let views = self.legend_views(id, sheet, shows);
        let places: Vec<Placed> = views.iter().map(Placed::of).collect();
        // (Line types come of no fill.)
        let shapes = if source == TableSource::LineTypes {
            Rc::default()
        } else {
            self.fill_shapes()
        };
        let revision = self.doc.revision();
        if let Some(k) = kept.map(|k| &self.legends_kept[k])
            && k.revision == revision
            && k.views == places
            && (source == TableSource::LineTypes || Rc::ptr_eq(&k.shapes, &shapes))
        {
            return k.rows.clone();
        }
        let copies = if source == TableSource::LineTypes {
            Rc::default()
        } else {
            self.copy_fills()
        };
        self.legend_walks += 1;
        let rows = Rc::new(self.found(source, &views, &shapes, &copies));
        self.legends_kept.retain(|k| k.of != of);
        self.legends_kept.truncate(MOST_KEPT - 1);
        self.legends_kept.insert(
            0,
            Kept {
                of,
                revision,
                shapes,
                views: places,
                rows: rows.clone(),
            },
        );
        rows
    }

    /// The views a legend on `sheet` is of, each once, by sheet and then by number.
    fn legend_views(&self, id: SheetId, sheet: &Sheet, shows: Shows) -> Vec<PlacedView> {
        let on = |s: &Sheet| {
            let mut views = self.doc.placed_views(s);
            views.sort_by_cached_key(|v| number_order(&v.number));
            views
        };
        if shows == Shows::Sheet {
            return on(sheet);
        }
        let mut met: Vec<Placed> = Vec::new();
        let sheets = self.doc.sheets().filter(|(i, s)| *i == id || s.listed);
        let mut all: Vec<PlacedView> = sheets
            .flat_map(|(i, s)| on(if i == id { sheet } else { s }))
            .collect();
        all.retain(|v| {
            let new = !met.contains(&Placed::of(v));
            if new {
                met.push(Placed::of(v));
            }
            new
        });
        all
    }

    fn found(
        &self,
        source: TableSource,
        views: &[PlacedView],
        shapes: &BTreeMap<drift_core::FillId, FillShape>,
        copies: &[CopyFill],
    ) -> Vec<LegendRow> {
        let doc = &self.doc;
        let mut rows = Rows::default();
        for v in views {
            let out = self.left_out(&v.hidden_layers, &v.hidden_things);
            let seen = Seen::new(doc, v, &out);
            match source {
                TableSource::Patterns if v.fills => {
                    for (id, f) in doc.fills().filter(|(id, _)| !out.fill(*id)) {
                        if let Some(shape) = shapes.get(&id) {
                            rows.fill(&seen, f, seen.looks.fills.get(&id), &shape.region);
                        }
                    }
                    for c in copies.iter().filter(|c| !out.copy(c.instance)) {
                        let look = seen.looks.copies.get(&c.instance);
                        rows.fill(&seen, &c.fill, look, &c.region);
                    }
                }
                TableSource::LineTypes => self.line_types_in(&seen, &mut rows),
                TableSource::Layers => self.layers_in(&seen, v, shapes, copies, &mut rows),
                TableSource::BlockTypes => self.blocks_in(&seen, v, copies, &mut rows),
                _ => {}
            }
        }
        self.named(source, rows.rows)
    }

    /// Each copy of a block that `v` could draw, with its layer there and how it looks.
    fn copies_in<'a>(
        &'a self,
        v: &'a Seen,
    ) -> impl Iterator<
        Item = (
            drift_core::InstanceId,
            &'a drift_core::Instance,
            &'a Layer,
            Option<&'a LayerLook>,
        ),
    > {
        self.doc
            .instances()
            .filter(|(id, _)| !v.out.copy(*id))
            .filter_map(|(id, c)| {
                let (layer, _) = v.layers.get(&c.layer)?;
                Some((id, c, layer, v.looks.copies.get(&id)))
            })
    }

    fn line_types_in(&self, v: &Seen, rows: &mut Rows) {
        for (id, e) in self.doc.iter().filter(|(_, e)| !e.kind.is_point()) {
            let Some((layer, _)) = v.layers.get(&e.layer) else {
                continue;
            };
            let look = v.looks.entities.get(&id);
            let of = line_type(e.style, e.appearance.line_type, layer, look);
            rows.line_type(v, of.filter(|_| !v.out.hides(id)), || {
                self.doc.shape(id).is_some_and(|s| v.shape(&s))
            });
        }
        for (id, copy, layer, look) in self.copies_in(v) {
            if !v.crop.intersects(&self.instance_bounds(id)) {
                continue;
            }
            let items = self.doc.drawn_block(copy).map_or(&[][..], |(i, _)| i);
            for it in items {
                rows.line_type(v, item_type(it, layer, look), || {
                    v.shape(&copy.apply_shape(&it.shape))
                });
            }
        }
    }

    fn layers_in(
        &self,
        v: &Seen,
        view: &PlacedView,
        shapes: &BTreeMap<drift_core::FillId, FillShape>,
        copies: &[CopyFill],
        rows: &mut Rows,
    ) {
        for (id, e) in self.doc.iter().filter(|(_, e)| !e.kind.is_point()) {
            let own = e.appearance.line_type;
            rows.layer(v, e.layer, true, || {
                let (layer, _) = &v.layers[&e.layer];
                line_type(e.style, own, layer, None).is_some()
                    && !v.out.hides(id)
                    && self.doc.shape(id).is_some_and(|s| v.shape(&s))
            });
        }
        for (id, t) in self.doc.texts().filter(|_| view.texts) {
            rows.layer(v, t.layer, true, || {
                let near = |b: Bounds| v.crop.center().clamp(b.min, b.max);
                let outline = self.text_outline(id).filter(|_| !v.out.text(id));
                outline.is_some_and(|o| v.crop.intersects(&o.bounds) && v.has(near(o.bounds), 0.0))
            });
        }
        for (id, c, layer, _) in self.copies_in(v) {
            rows.layer(v, c.layer, true, || self.copy_shows(v, id, layer));
        }
        for (id, f) in self.doc.fills().filter(|_| view.fills) {
            rows.layer(v, f.layer, false, || {
                f.kind != FillKind::Paper
                    && !v.out.fill(id)
                    && shapes.get(&id).is_some_and(|s| v.region(&s.region))
            });
        }
        for c in copies.iter().filter(|_| view.fills) {
            rows.layer(v, c.fill.layer, false, || {
                c.fill.kind != FillKind::Paper && !v.out.copy(c.instance) && v.region(&c.region)
            });
        }
    }

    /// Whether any curve of copy `id` shows in `v`.
    fn copy_shows(&self, v: &Seen, id: drift_core::InstanceId, layer: &Layer) -> bool {
        v.crop.intersects(&self.instance_bounds(id))
            && (self.doc.instance_shown(id).iter())
                .any(|it| item_type(it, layer, None).is_some() && v.shape(&it.shape))
    }

    fn blocks_in(&self, v: &Seen, view: &PlacedView, copies: &[CopyFill], rows: &mut Rows) {
        for (id, copy, layer, look) in self.copies_in(v) {
            let Some(b) = self.doc.block(copy.block) else {
                continue;
            };
            let of = b.type_of(copy.set);
            let key = LegendKey::Block {
                block: copy.block,
                of,
            };
            if rows.met.contains(&key) {
                continue;
            }
            // (They are in order of copy.)
            let from = copies.partition_point(|c| c.instance < id);
            let mut its = copies[from..].iter().take_while(|c| c.instance == id);
            let shows = self.copy_shows(v, id, layer)
                || view.fills && its.any(|c| c.fill.kind != FillKind::Paper && v.region(&c.region));
            if !shows {
                continue;
            }
            let swatch = Swatch::Block {
                block: copy.block,
                set: of.unwrap_or(AS_DRAWN),
                scale: copy.scale / v.place.scale,
                on: Box::new(layer.clone()),
            };
            rows.push(key, swatch, v.printed(copy.layer, look));
        }
    }

    /// `rows` in the usual order, with what each is called.
    fn named(&self, source: TableSource, mut rows: Vec<LegendRow>) -> Vec<LegendRow> {
        let doc = &self.doc;
        let mut patterns = PatternLibrary::default();
        if source == TableSource::Patterns {
            patterns.update(doc.custom_patterns());
        }
        for r in &mut rows {
            let Some(key) = r.keys.first() else { continue };
            (r.name, r.type_name) = match key {
                LegendKey::Hatch { .. } => match &r.swatch {
                    Swatch::Fill {
                        style:
                            FillStyle {
                                kind: FillKind::Hatch(h),
                                ..
                            },
                        ..
                    } => {
                        let p = patterns.get(&h.pattern);
                        let name = p.map_or(&h.pattern, |p| &p.name);
                        let says = p.map_or("", |p| p.description.trim());
                        r.says = if says.is_empty() { name } else { says }.to_owned();
                        (name.clone(), String::new())
                    }
                    _ => Default::default(),
                },
                LegendKey::Solid { .. } => ("Solid".into(), String::new()),
                LegendKey::LineType(LineType::Center) => ("Center".into(), String::new()),
                LegendKey::LineType(t) => (t.label().to_owned(), String::new()),
                LegendKey::Layer(l) => {
                    let layer = doc.layer(*l);
                    (
                        layer.map(|l| l.name.clone()).unwrap_or_default(),
                        String::new(),
                    )
                }
                LegendKey::Block { block, of } => {
                    let b = doc.block(*block);
                    let set = of.and_then(|t| b?.sets.get(&t));
                    (
                        b.map(|b| b.name.clone()).unwrap_or_default(),
                        set.map(|s| s.name.clone()).unwrap_or_default(),
                    )
                }
            };
            if r.says.is_empty() {
                r.says = match r.type_name.as_str() {
                    "" => r.name.clone(),
                    t => format!("{} \u{b7} {t}", r.name),
                };
            }
        }
        let ranks = doc.layer_ranks();
        // (The top one first, as the Layers panel has them.)
        let layer = |l: &LayerId| usize::MAX - 1 - ranks.get(l).copied().unwrap_or(0);
        let ink = |i: &LegendInk| match i {
            LegendInk::Layer(l) => (layer(l), [0; 3]),
            LegendInk::Own(c) => (usize::MAX, c.0),
        };
        let type_order = |b: &BlockId, of: &Option<u32>| {
            let set = of.and_then(|t| doc.block(*b)?.sets.get(&t));
            set.map_or(u32::MAX, |s| s.order)
        };
        rows.sort_by_cached_key(|r| match r.keys.first() {
            Some(LegendKey::Hatch {
                pattern,
                background,
                ink: i,
            }) => (0, pattern.clone(), ink(i), background.map(|c| c.0), 0),
            Some(LegendKey::Solid { opacity, ink: i }) => (
                1,
                String::new(),
                ink(i),
                None,
                100 - u32::from(*opacity).min(100),
            ),
            Some(LegendKey::LineType(t)) => {
                let at = LineType::ALL.iter().position(|a| a == t);
                (0, String::new(), (at.unwrap_or(0), [0; 3]), None, 0)
            }
            Some(LegendKey::Layer(l)) => (0, String::new(), (layer(l), [0; 3]), None, 0),
            Some(LegendKey::Block { block, of }) => {
                let place = (block.0 as usize, [0; 3]);
                let name = r.name.to_lowercase();
                (0, name, place, None, type_order(block, of))
            }
            None => (2, String::new(), (0, [0; 3]), None, 0),
        });
        rows
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{
        Block, DetailShape, EntityId, Hatch, Instance, PaperTable, Sheet, View, ViewId, ViewThing,
        Viewport,
    };

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;
    const T: fn(LayerId) -> LegendInk = LegendInk::Layer;

    fn hatch(name: &str) -> FillKind {
        FillKind::Hatch(Hatch::new(name))
    }

    /// The four sides of a square of `size` from `at`, on `layer`.
    fn square(doc: &mut Document, at: DVec2, size: f64, layer: LayerId) -> Vec<EntityId> {
        let c = [V(0.0, 0.0), V(1.0, 0.0), V(1.0, 1.0), V(0.0, 1.0)];
        let c = c.map(|p| doc.add_point(at + p * size));
        let sides: Vec<_> = (0..4)
            .map(|k| doc.add_line(c[k], c[(k + 1) % 4]).unwrap())
            .collect();
        for s in &sides {
            doc.set_entity_layer(*s, layer).unwrap();
        }
        sides
    }

    /// Add `f`, on its own layer.
    fn put(doc: &mut Document, f: Fill) -> drift_core::FillId {
        let id = doc.add_fill(f.clone());
        let order = doc.fill(id).unwrap().order;
        doc.set_fill(id, Fill { order, ..f });
        id
    }

    /// A square filled with `kind`.
    fn filled(
        doc: &mut Document,
        at: DVec2,
        size: f64,
        kind: FillKind,
        layer: LayerId,
    ) -> drift_core::FillId {
        let sides = square(doc, at, size, layer);
        let mut f = Fill::new(sides, at + size * 0.1, kind);
        f.layer = layer;
        put(doc, f)
    }

    /// A view of what is from `min` to `max`, at 1:10.
    fn view(doc: &mut Document, min: DVec2, max: DVec2) -> ViewId {
        doc.add_view(View::new("Plan", Bounds { min, max }, 10.0))
    }

    fn sheet(doc: &mut Document, number: &str, views: &[ViewId]) -> SheetId {
        let mut s = Sheet::new(number);
        for (k, v) in views.iter().enumerate() {
            let at = V(100.0 + 120.0 * k as f64, 150.0);
            s.viewports.push(Viewport::new(*v, at));
        }
        doc.add_sheet(s)
    }

    fn rows(ed: &mut Editor, on: SheetId, source: TableSource, shows: Shows) -> Vec<LegendRow> {
        let s = ed.doc.sheet(on).unwrap().clone();
        ed.legend_rows(on, &s, source, shows).to_vec()
    }

    fn says(rows: &[LegendRow]) -> Vec<&str> {
        rows.iter().map(|r| r.says.as_str()).collect()
    }

    fn names(ed: &mut Editor, on: SheetId, source: TableSource) -> Vec<String> {
        let rows = rows(ed, on, source, Shows::Sheet);
        rows.into_iter().map(|r| r.name).collect()
    }

    fn layer(doc: &mut Document, name: &str) -> LayerId {
        doc.add_layer(Layer::new(name))
    }

    #[test]
    fn a_pattern_legend_lists_the_hatches_its_sheets_views_draw() {
        let mut doc = Document::new();
        let walls = layer(&mut doc, "Walls");
        let off = layer(&mut doc, "Off");
        let on = LayerId::DEFAULT;
        filled(&mut doc, V(0.0, 0.0), 100.0, hatch("ANSI31"), on);
        filled(&mut doc, V(200.0, 0.0), 100.0, FillKind::Solid, walls);
        filled(&mut doc, V(400.0, 0.0), 100.0, hatch("EARTH"), off);
        filled(&mut doc, V(600.0, 0.0), 100.0, FillKind::Paper, on);
        let hidden = filled(&mut doc, V(800.0, 0.0), 100.0, hatch("ANSI32"), on);
        filled(&mut doc, V(5000.0, 0.0), 100.0, hatch("ANSI37"), on);
        filled(&mut doc, V(9000.0, 0.0), 100.0, hatch("ANSI33"), on);
        let a = view(&mut doc, V(-50.0, -50.0), V(1000.0, 150.0));
        let b = view(&mut doc, V(4950.0, -50.0), V(5150.0, 150.0));
        let mut v = doc.view(a).unwrap().clone();
        v.hidden_layers.insert(off);
        v.hidden_things.insert(ViewThing::Fill(hidden));
        doc.set_view(a, v);
        let on = sheet(&mut doc, "A-101", &[a, b]);
        let mut ed = Editor::new(doc);
        assert_eq!(
            names(&mut ed, on, TableSource::Patterns),
            ["ANSI31", "ANSI37", "Solid"]
        );
        let all = rows(&mut ed, on, TableSource::Patterns, Shows::Sheet);
        assert_ne!(all[0].says, "ANSI31", "what the pattern is");
        // Its layer hidden in the view: the solid's row goes, and is back with Undo.
        let mut v = ed.doc.view(a).unwrap().clone();
        v.hidden_layers.insert(walls);
        ed.doc.begin();
        ed.doc.set_view(a, v);
        ed.commit("Hide layer");
        assert_eq!(
            names(&mut ed, on, TableSource::Patterns),
            ["ANSI31", "ANSI37"]
        );
        ed.undo();
        assert_eq!(names(&mut ed, on, TableSource::Patterns).len(), 3);
    }

    #[test]
    fn a_hatch_is_listed_where_it_shows_and_not_round_the_crop_or_in_its_hole() {
        // An L: its box covers all, its area doesn't.
        let mut doc = Document::new();
        let corners = [
            V(0.0, 0.0),
            V(1000.0, 0.0),
            V(1000.0, 100.0),
            V(100.0, 100.0),
            V(100.0, 1000.0),
            V(0.0, 1000.0),
        ];
        let c = corners.map(|p| doc.add_point(p));
        let sides = (0..6).map(|k| doc.add_line(c[k], c[(k + 1) % 6]).unwrap());
        let sides: Vec<_> = sides.collect();
        doc.add_fill(Fill::new(sides, V(50.0, 50.0), hatch("ANSI31")));
        // And a square with a square hole.
        square(&mut doc, V(2300.0, 300.0), 400.0, LayerId::DEFAULT);
        filled(
            &mut doc,
            V(2000.0, 0.0),
            1000.0,
            hatch("ANSI32"),
            LayerId::DEFAULT,
        );
        let views = [
            (V(400.0, 400.0), V(600.0, 600.0)),
            (V(20.0, 20.0), V(60.0, 60.0)),
            (V(2400.0, 400.0), V(2600.0, 600.0)),
            (V(2020.0, 20.0), V(2060.0, 60.0)),
        ];
        let views = views.map(|(a, b)| view(&mut doc, a, b));
        let on = views.map(|v| sheet(&mut doc, "A", &[v]));
        let mut ed = Editor::new(doc);
        let listed = on.map(|s| names(&mut ed, s, TableSource::Patterns).join(" "));
        assert_eq!(listed, ["", "ANSI31", "", "ANSI32"]);
    }

    #[test]
    fn a_hatch_up_to_the_crops_edge_is_not_listed() {
        let mut doc = Document::new();
        filled(
            &mut doc,
            V(0.0, 0.0),
            100.0,
            hatch("ANSI31"),
            LayerId::DEFAULT,
        );
        filled(
            &mut doc,
            V(200.0, 0.0),
            100.0,
            hatch("ANSI32"),
            LayerId::DEFAULT,
        );
        let v = view(&mut doc, V(100.0, 0.0), V(400.0, 100.0));
        let on = sheet(&mut doc, "A", &[v]);
        let mut ed = Editor::new(doc);
        assert_eq!(names(&mut ed, on, TableSource::Patterns), ["ANSI32"]);
        // (Its outline is drawn there.)
        assert_eq!(names(&mut ed, on, TableSource::Layers).len(), 1);
    }

    /// A layer met by its fill in one view and by its lines in the next is as the next prints it.
    #[test]
    fn a_layers_line_prints_as_the_view_it_is_met_in() {
        let mut doc = Document::new();
        filled(
            &mut doc,
            V(0.0, 0.0),
            1000.0,
            hatch("ANSI31"),
            LayerId::DEFAULT,
        );
        let inside = view(&mut doc, V(400.0, 400.0), V(600.0, 600.0));
        let all = view(&mut doc, V(-50.0, -50.0), V(1050.0, 1050.0));
        let on = sheet(&mut doc, "A", &[inside, all]);
        let mut s = doc.sheet(on).unwrap().clone();
        s.viewports[0].halftone = true;
        doc.set_sheet(on, s);
        let mut ed = Editor::new(doc);
        let found = rows(&mut ed, on, TableSource::Layers, Shows::Sheet);
        assert!(matches!(found[0].swatch, Swatch::Line { .. }) && !found[0].printed.halftone);
    }

    #[test]
    fn a_round_view_lists_only_what_is_in_its_circle() {
        let mut doc = Document::new();
        filled(
            &mut doc,
            V(0.0, 0.0),
            10.0,
            hatch("ANSI31"),
            LayerId::DEFAULT,
        );
        let v = view(&mut doc, V(0.0, 0.0), V(100.0, 100.0));
        let on = sheet(&mut doc, "A", &[v]);
        let mut ed = Editor::new(doc);
        assert_eq!(names(&mut ed, on, TableSource::Patterns).len(), 1);
        let mut now = ed.doc.view(v).unwrap().clone();
        now.detail = Some(drift_core::Detail {
            shape: DetailShape::Circle,
            parent: None,
            ..drift_core::Detail::new(v, "A")
        });
        ed.doc.set_view(v, now);
        assert!(
            names(&mut ed, on, TableSource::Patterns).is_empty(),
            "in its corner"
        );
        assert!(names(&mut ed, on, TableSource::Layers).is_empty());
    }

    #[test]
    fn a_hatch_in_a_legend_leans_as_its_view_has_it() {
        let mut doc = Document::new();
        filled(
            &mut doc,
            V(0.0, 0.0),
            100.0,
            hatch("ANSI31"),
            LayerId::DEFAULT,
        );
        let v = view(&mut doc, V(-50.0, -50.0), V(150.0, 150.0));
        let on = sheet(&mut doc, "A", &[v]);
        let mut s = doc.sheet(on).unwrap().clone();
        s.viewports[0].turn = drift_core::QuarterTurn::Left;
        doc.set_sheet(on, s);
        let mut ed = Editor::new(doc);
        let rows = rows(&mut ed, on, TableSource::Patterns, Shows::Sheet);
        assert_eq!(rows[0].printed.turn, drift_core::QuarterTurn::Left);
    }

    #[test]
    fn layers_that_look_alike_share_a_row_and_keep_their_words_when_one_is_recoloured() {
        let mut doc = Document::new();
        let [a, b] = ["A", "B"].map(|n| layer(&mut doc, n));
        filled(&mut doc, V(0.0, 0.0), 100.0, hatch("ANSI31"), a);
        let turned = filled(&mut doc, V(200.0, 0.0), 100.0, hatch("ANSI31"), b);
        let mut f = doc.fill(turned).unwrap().clone();
        if let FillKind::Hatch(h) = &mut f.kind {
            (h.angle, h.scale) = (90.0, 2.0);
        }
        doc.set_fill(turned, f);
        let v = view(&mut doc, V(-50.0, -50.0), V(1000.0, 150.0));
        let mut s = Sheet::new("A-101");
        // (On a black and white sheet too, two colours are two rows.)
        s.colours = drift_core::SheetColours::BlackWhite;
        s.viewports.push(Viewport::new(v, V(100.0, 150.0)));
        let on = doc.add_sheet(s);
        let mut ed = Editor::new(doc);
        let one = rows(&mut ed, on, TableSource::Patterns, Shows::Sheet);
        assert_eq!(one.len(), 1, "one hatch, turned or not");
        let key = |l| LegendKey::Hatch {
            pattern: "ansi31".into(),
            background: None,
            ink: T(l),
        };
        assert_eq!(one[0].keys, [key(a), key(b)]);
        ed.doc.set_legend_words(&one[0].keys, "Brick");
        let mut l = ed.doc.layer(b).unwrap().clone();
        l.color = Some(Rgb([200, 0, 0]));
        ed.doc.set_layer(b, l);
        let two = rows(&mut ed, on, TableSource::Patterns, Shows::Sheet);
        assert_eq!(two.len(), 2);
        assert!(two.iter().all(|r| ed.doc.legend_words(r) == Some("Brick")));
    }

    /// A block of a circle, drawn with a dashed one as type 7, and a copy of each kind.
    fn chairs(doc: &mut Document) -> [drift_core::InstanceId; 3] {
        let circle = |r: f64, t| BlockItem {
            shape: Shape::Circle {
                center: V(0.0, 0.0),
                radius: r,
            },
            style: LineKind::Solid,
            appearance: drift_core::Appearance {
                line_type: t,
                ..Default::default()
            },
            under: false,
            hidden: false,
        };
        let set = |name: &str, base, r, t| drift_core::ValueSet {
            name: name.into(),
            base,
            items: vec![circle(r, t)],
            ..Default::default()
        };
        let sets = [
            (7, set("Queen", None, 40.0, Some(LineType::Dashed))),
            (8, set("", Some(7), 45.0, None)),
        ];
        let block = doc.add_block(Block {
            name: "Chair".into(),
            items: vec![circle(50.0, None)],
            sets: sets.into_iter().collect(),
            ..Block::default()
        });
        [0, 7, 8].map(|set| {
            let at = V(100.0 + 200.0 * f64::from(set), 0.0);
            let copy = Instance {
                set,
                scale: 2.0,
                ..Instance::new(block, at)
            };
            doc.add_instance(copy).unwrap()
        })
    }

    #[test]
    fn a_changed_copy_is_listed_under_its_type() {
        let mut doc = Document::new();
        let copies = chairs(&mut doc);
        let v = view(&mut doc, V(-50.0, -200.0), V(3000.0, 200.0));
        let on = sheet(&mut doc, "A-101", &[v]);
        let mut ed = Editor::new(doc);
        let all = rows(&mut ed, on, TableSource::BlockTypes, Shows::Sheet);
        assert_eq!(says(&all), ["Chair \u{b7} Queen", "Chair"]);
        assert!(
            matches!(all[0].swatch, Swatch::Block { set: 7, scale, .. } if (scale - 0.2).abs() < 1e-9)
        );
        // Its type's copies hidden: the changed one still has it listed, drawn as the type.
        let mut now = ed.doc.view(v).unwrap().clone();
        now.hidden_things.insert(ViewThing::Copy(copies[1]));
        ed.doc.set_view(v, now);
        let all = rows(&mut ed, on, TableSource::BlockTypes, Shows::Sheet);
        assert!(matches!(all[0].swatch, Swatch::Block { set: 7, .. }) && all.len() == 2);
    }

    #[test]
    fn a_line_type_legend_leaves_out_construction_and_lines_without_a_stroke() {
        let mut doc = Document::new();
        let mut y = 0.0;
        let mut line = |doc: &mut Document, style, line_type| {
            y += 10.0;
            let ends = [V(0.0, y), V(100.0, y)].map(|p| doc.add_point(p));
            let id = doc.add_line(ends[0], ends[1]).unwrap();
            doc.set_style(id, style);
            let look = drift_core::Appearance {
                line_type,
                ..Default::default()
            };
            doc.set_appearance(id, look).unwrap();
            id
        };
        line(&mut doc, LineKind::Solid, None);
        line(&mut doc, LineKind::Solid, Some(LineType::None));
        line(&mut doc, LineKind::Construction, Some(LineType::Phantom));
        line(&mut doc, LineKind::Center, None);
        let looks = line(&mut doc, LineKind::Solid, None);
        chairs(&mut doc);
        let v = view(&mut doc, V(-50.0, -200.0), V(3000.0, 200.0));
        let mut now = doc.view(v).unwrap().clone();
        now.construction = true;
        let look = LayerLook {
            line_type: Some(LineType::Hidden),
            ..LayerLook::default()
        };
        now.thing_looks.insert(ViewThing::Curve(looks), look);
        doc.set_view(v, now);
        let on = sheet(&mut doc, "A-101", &[v]);
        let mut ed = Editor::new(doc);
        assert_eq!(
            names(&mut ed, on, TableSource::LineTypes),
            ["Continuous", "Dashed", "Hidden", "Center"]
        );
    }

    #[test]
    fn a_layer_looks_as_it_does_in_the_lowest_numbered_view() {
        let mut doc = Document::new();
        let [lines, tints, none] = ["Lines", "Tints", "None"].map(|n| layer(&mut doc, n));
        let _ = none;
        let red = Rgb([200, 0, 0]);
        filled(&mut doc, V(0.0, 0.0), 100.0, FillKind::Solid, lines);
        // (Its outline is on another layer.)
        let sides = square(&mut doc, V(200.0, 0.0), 100.0, lines);
        let mut f = Fill::new(sides, V(210.0, 10.0), FillKind::Solid);
        f.layer = tints;
        put(&mut doc, f);
        let [a, b] = [(); 2].map(|()| view(&mut doc, V(-50.0, -50.0), V(1000.0, 150.0)));
        let mut v = doc.view(b).unwrap().clone();
        let look = LayerLook {
            color: Some(red),
            halftone: true,
            ..LayerLook::default()
        };
        v.layer_looks.insert(lines, look);
        doc.set_view(b, v);
        // The second view placed is number 1.
        let on = sheet(&mut doc, "A-101", &[a, b]);
        let mut s = doc.sheet(on).unwrap().clone();
        (s.viewports[0].number, s.viewports[1].number) = (Some("2".into()), Some("1".into()));
        doc.set_sheet(on, s);
        let mut ed = Editor::new(doc);
        let all = rows(&mut ed, on, TableSource::Layers, Shows::Sheet);
        assert_eq!(says(&all), ["Tints", "Lines"], "the top one first");
        assert!(matches!(all[1].swatch, Swatch::Line { color, .. } if color == Some(red)));
        assert!(all[1].printed.halftone);
        assert!(
            matches!(all[0].swatch, Swatch::Fill { .. }),
            "it draws no line"
        );
    }

    #[test]
    fn a_legend_of_all_sheets_lists_what_a_sheet_out_of_the_index_does_not_add() {
        let mut doc = Document::new();
        for (k, name) in ["ANSI31", "ANSI32", "ANSI33"].into_iter().enumerate() {
            let at = V(1000.0 * k as f64, 0.0);
            filled(&mut doc, at, 100.0, hatch(name), LayerId::DEFAULT);
        }
        let on = [0.0, 1000.0, 2000.0].map(|x| {
            let v = view(&mut doc, V(x - 50.0, -50.0), V(x + 150.0, 150.0));
            sheet(&mut doc, "A", &[v])
        });
        for id in [on[0], on[2]] {
            let mut s = doc.sheet(id).unwrap().clone();
            s.listed = false;
            doc.set_sheet(id, s);
        }
        let mut ed = Editor::new(doc);
        let all = rows(&mut ed, on[0], TableSource::Patterns, Shows::Sheets);
        let all: Vec<_> = all.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(all, ["ANSI31", "ANSI32"], "its own, though it isn't listed");
    }

    #[test]
    fn rows_are_looked_for_again_only_when_what_they_come_of_changes() {
        let mut doc = Document::new();
        let a = filled(
            &mut doc,
            V(0.0, 0.0),
            100.0,
            hatch("ANSI31"),
            LayerId::DEFAULT,
        );
        let v = view(&mut doc, V(-50.0, -50.0), V(1000.0, 150.0));
        let on = sheet(&mut doc, "A", &[v]);
        let mut ed = Editor::new(doc);
        let table = PaperTable::new(TableSource::Patterns, V(20.0, 280.0));
        let mut s = ed.doc.sheet(on).unwrap().clone();
        assert_eq!(
            ed.sheet_facts(on, &s, &[])
                .legend(TableSource::Patterns, Shows::Sheet),
            []
        );
        assert_eq!(ed.legend_walks, 0, "nothing on it reads them");
        let id = drift_core::SheetAnnotationId(900);
        s.annotations.insert(id, SheetAnnotation::Table(table));
        for _ in 0..5 {
            let facts = ed.sheet_facts(on, &s, &[]);
            assert_eq!(facts.legend(TableSource::Patterns, Shows::Sheet).len(), 1);
        }
        assert_eq!(ed.legend_walks, 1);
        // Moved on the paper: the same rows. Cropped off the hatch: none.
        s.viewports[0].at.x += 10.0;
        ed.sheet_facts(on, &s, &[]);
        assert_eq!(ed.legend_walks, 1);
        // While an edit is under way the rows stay.
        ed.doc.begin();
        ed.doc.remove_fill(a);
        assert_eq!(
            rows(&mut ed, on, TableSource::Patterns, Shows::Sheet).len(),
            1
        );
        ed.commit("Delete");
        assert!(rows(&mut ed, on, TableSource::Patterns, Shows::Sheet).is_empty());
    }
}
