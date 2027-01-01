//! Copy, cut and paste. The selection is copied as a small Drift document (text, so it
//! travels on the system clipboard between windows and sessions): the curves with their
//! points, the relations and dimensions among them, fills of copied areas, block copies
//! (with their blocks), sketch text, and groups copied whole (as new groups). Layers and
//! blocks are matched by name where the copy lands, and made there if missing.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::ViewThing;
use drift_core::{
    Annotation, AnnotationId, AnnotationRef, BlockId, Bounds, Constraint, ConstraintId, DVec2,
    Document, EntityId, EntityKind, FillId, Group, GroupId, InstanceId, LayerId, OffsetId,
    OpeningId, TextId, WallId,
};

use crate::editor::Editor;

/// What to copy out of a document.
#[derive(Clone, Debug, Default)]
pub struct Picked {
    pub curves: Vec<EntityId>,
    pub instances: Vec<InstanceId>,
    pub texts: Vec<TextId>,
    /// Fills to copy even if their boundary isn't (they still need it copied to follow).
    pub fills: BTreeSet<FillId>,
    /// Notes, marks and callouts (a callout only with its geometry; a note's leader to
    /// geometry left behind keeps its tip where it is).
    pub annotations: Vec<AnnotationId>,
}

/// What a copy made.
#[derive(Default)]
pub struct Copied {
    /// Source entity → its copy.
    pub entities: BTreeMap<EntityId, EntityId>,
    pub instances: Vec<InstanceId>,
    /// Source block copy → its copy.
    pub copies: BTreeMap<InstanceId, InstanceId>,
    pub texts: Vec<TextId>,
    /// Copies of the fills named in [`Picked::fills`].
    pub fills: BTreeSet<FillId>,
    /// Source fill → its copy, for every one copied.
    pub fills_of: BTreeMap<FillId, FillId>,
    /// Source → copy of the rest a view can hide by itself: walls, openings, offsets, sweeps,
    /// texts, dimensions and annotations. (A wall copied in part is left out.)
    pub things: BTreeMap<ViewThing, ViewThing>,
    pub annotations: Vec<AnnotationId>,
}

impl Copied {
    /// The copy of `t`, if all of it was copied.
    pub fn thing(&self, t: ViewThing) -> Option<ViewThing> {
        match t {
            ViewThing::Curve(e) => self.entities.get(&e).map(|e| ViewThing::Curve(*e)),
            ViewThing::Copy(i) => self.copies.get(&i).map(|i| ViewThing::Copy(*i)),
            ViewThing::Fill(f) => self.fills_of.get(&f).map(|f| ViewThing::Fill(*f)),
            t => self.things.get(&t).copied(),
        }
    }

    /// What `t` of `src` is among the copies: its [copy](Self::thing), else, of an offset or a
    /// sweep copied as plain curves, those.
    pub fn things_of(&self, src: &Document, t: ViewThing) -> Vec<ViewThing> {
        if let Some(copy) = self.thing(t) {
            return vec![copy];
        }
        let curves: Vec<EntityId> = match t {
            ViewThing::Offset(x) => (src.offset(x).into_iter())
                .flat_map(|o| o.made.curves.values().copied())
                .collect(),
            ViewThing::Sweep(s) => (src.sweep(s).into_iter())
                .flat_map(|s| s.made.curves.values().copied())
                .collect(),
            _ => Vec::new(),
        };
        let copies = curves.iter().filter_map(|c| self.entities.get(c));
        copies.map(|c| ViewThing::Curve(*c)).collect()
    }

    /// Whether the copy made nothing.
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
            && self.instances.is_empty()
            && self.texts.is_empty()
            && self.fills.is_empty()
            && self.annotations.is_empty()
    }
}

/// The layer in `dst` named like `layer` of `src` (made, with the same look, if missing).
fn layer_in(
    src: &Document,
    dst: &mut Document,
    layer: LayerId,
    map: &mut BTreeMap<LayerId, LayerId>,
) -> LayerId {
    if let Some(l) = map.get(&layer) {
        return *l;
    }
    let found = src.layer(layer).map(|source| {
        let existing = dst
            .layers()
            .find(|(_, l)| l.name == source.name)
            .map(|(id, _)| id);
        existing.unwrap_or_else(|| dst.add_layer(source.clone()))
    });
    let to = found.unwrap_or(LayerId::DEFAULT);
    map.insert(layer, to);
    to
}

/// `name`, or `name 2`, `name 3`… (counting on from a number it ends with) if one of `taken`
/// has it.
fn numbered_name<'a>(name: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: BTreeSet<&str> = taken.collect();
    let name = name.trim();
    if !taken.contains(name) {
        return name.to_owned();
    }
    let (stem, from) = match name.rsplit_once(' ') {
        Some((stem, n)) if !stem.is_empty() => match n.parse::<u32>() {
            Ok(n) => (stem, n + 1),
            Err(_) => (name, 2),
        },
        _ => (name, 2),
    };
    // `taken` is finite, so one of the numbers is free and the loop ends.
    let mut n = from;
    loop {
        let candidate = format!("{stem} {n}");
        if !taken.contains(candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

/// New groups in `dst` for those of `groups` whose members were all copied (`copy` gives
/// each one's copy), named like the original with the next free number ("Panel" → "Panel 2").
/// With `same` (copies in the same document), a member that is its own copy, such as a line
/// on a mirror's axis, stays only in the original's group. Returns the new groups.
pub fn copy_groups(
    groups: impl IntoIterator<Item = Group>,
    dst: &mut Document,
    copy: impl Fn(EntityId) -> Option<EntityId>,
    same: bool,
) -> Vec<GroupId> {
    let mut made = Vec::new();
    for g in groups {
        let Some(copies) = g
            .members
            .iter()
            .map(|&e| copy(e).map(|c| (e, c)))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let members: BTreeSet<EntityId> = copies
            .into_iter()
            .filter(|(e, c)| !same || e != c)
            .map(|(_, c)| c)
            .collect();
        if members.is_empty() {
            continue;
        }
        let name = numbered_name(&g.name, dst.groups().map(|(_, g)| g.name.as_str()));
        if let Ok(id) = dst.add_group(Group { name, members }) {
            made.push(id);
        }
    }
    made
}

/// Copy `picked` from `src` into `dst`, moved by `offset`. Call inside a transaction on
/// `dst`. `same` says the two are the same document (layers and blocks keep their ids).
pub fn copy_into(
    src: &Document,
    dst: &mut Document,
    picked: &Picked,
    offset: DVec2,
    same: bool,
) -> Copied {
    let mut out = Copied::default();
    let mut layers: BTreeMap<LayerId, LayerId> = BTreeMap::new();
    let mut layer = |dst: &mut Document, l: LayerId| {
        if same {
            l
        } else {
            layer_in(src, dst, l, &mut layers)
        }
    };
    // Everything copied: the picked entities and the points they're defined by.
    let mut sources: BTreeSet<EntityId> = BTreeSet::new();
    // (Walls' faces aren't copied: the walls are, and make them again. An offset whose
    // source is all copied is copied as an offset; otherwise its pieces are plain copies.)
    let picked_curves: BTreeSet<EntityId> = picked.curves.iter().copied().collect();
    let (offsets, generated) = crate::offsets::copied_as_records(src, &picked_curves);
    let wall_owners = src.wall_owners();
    for &id in picked.curves.iter().filter(|id| !generated.contains(id)) {
        if let Some(e) = src.get(id) {
            sources.insert(id);
            sources.extend(e.kind.points());
        }
    }
    // Each figure copied is a figure of its own among the copies (#439): shapes drawn
    // separately stay separate where they share corners.
    let mut figures: BTreeMap<drift_core::FigureId, drift_core::FigureId> = BTreeMap::new();
    let mut fresh = dst.fresh_figure();
    // Points first, then the curves that use them.
    let (points, others): (Vec<EntityId>, Vec<EntityId>) = sources
        .iter()
        .partition(|id| src.get(**id).is_some_and(|e| e.kind.is_point()));
    for id in points.into_iter().chain(others) {
        let Some(e) = src.get(id).cloned() else {
            continue;
        };
        let map = &out.entities;
        let at = |id: &EntityId| map.get(id).copied();
        let made = (|| match e.kind {
            EntityKind::Point(p) => Some(Ok(dst.add_point(p + offset))),
            EntityKind::Line { a, b } => Some(dst.add_line(at(&a)?, at(&b)?)),
            EntityKind::Circle { center, radius } => Some(dst.add_circle(at(&center)?, radius)),
            EntityKind::Arc { center, start, end } => {
                Some(dst.add_arc(at(&center)?, at(&start)?, at(&end)?))
            }
            EntityKind::Ellipse {
                center,
                major,
                minor,
            } => Some(dst.add_ellipse(at(&center)?, at(&major)?, at(&minor)?)),
            EntityKind::EllipseArc {
                center,
                major,
                minor,
                start,
                end,
            } => Some(dst.add_ellipse_arc(
                at(&center)?,
                at(&major)?,
                at(&minor)?,
                at(&start)?,
                at(&end)?,
            )),
            EntityKind::Bezier { a, c1, c2, b } => {
                Some(dst.add_bezier(at(&a)?, at(&c1)?, at(&c2)?, at(&b)?))
            }
        })();
        if let Some(Ok(copy)) = made {
            let to = layer(dst, e.layer);
            let _ = dst.set_entity_layer(copy, to);
            // (What a block shows it by, #820, names a variable of this drawing: a copy
            // in another drawing is always shown.)
            if same {
                dst.set_shown_when(copy, src.shown_when(id));
            }
            dst.set_style(copy, e.style);
            let _ = dst.set_appearance(copy, e.appearance);
            if let Some(f) = e.figure {
                let to = *figures.entry(f).or_insert_with(|| {
                    let new = fresh;
                    fresh.0 = fresh.0.saturating_add(1);
                    new
                });
                dst.set_figure(copy, Some(to));
            }
            out.entities.insert(id, copy);
        }
    }
    // Groups copied whole are groups of the copies.
    copy_groups(
        src.groups().map(|(_, g)| g.clone()),
        dst,
        |e| out.entities.get(&e).copied(),
        same,
    );
    // Relations and dimensions entirely within the copied geometry come along, except
    // fixed positions (the copy would be pinned where the original is).
    let map = &out.entities;
    let constraints: Vec<(ConstraintId, Constraint)> = src
        .constraints()
        .filter(|(_, c)| !c.is_point_fix())
        .filter(|(_, c)| c.entities().all(|e| map.contains_key(&e)))
        .map(|(id, c)| (id, *c))
        .collect();
    for (id, c) in constraints {
        let Ok(copy) = dst.add_constraint(c.map_entities(|e| map[&e])) else {
            continue;
        };
        let of = |c| ViewThing::Mark(AnnotationRef::Dimension(c));
        out.things.insert(of(id), of(copy));
        if let Some(offset) = src.placement(id) {
            let _ = dst.set_placement(copy, offset);
        }
        for (end, start) in src.extension_starts(id).into_iter().enumerate() {
            let _ = dst.set_extension_start(copy, end, start);
        }
        let _ = dst.set_label_spot(copy, src.label_spot(id));
        if let Some(note) = src.dim_note(id) {
            dst.set_dim_note(copy, Some(note.clone()));
        }
        dst.set_shown(
            drift_core::AnnotationRef::Dimension(copy),
            src.shown(drift_core::AnnotationRef::Dimension(id)),
        );
        let mut look = src.style_override(drift_core::AnnotationRef::Dimension(id));
        dst.bring_style(src, &mut look, None);
        dst.set_style_override(drift_core::AnnotationRef::Dimension(copy), look);
        if src.is_driven(id) {
            let _ = dst.set_driven(copy, true);
        }
    }
    // Fills and hatches whose whole boundary was copied follow onto the copy.
    let fills: Vec<(FillId, drift_core::Fill)> = src
        .fills()
        .filter(|(id, _)| !wall_owners.fills.contains_key(id))
        .filter(|(_, f)| !f.boundary.is_empty() && f.boundary.iter().all(|e| map.contains_key(e)))
        .map(|(id, f)| (id, f.clone()))
        .collect();
    // Shapes (paths) whose curves were all copied are shapes of the copies too, so their
    // fills stay theirs.
    let mut paths = BTreeMap::new();
    for (id, p) in src.paths() {
        if !wall_owners.paths.contains_key(&id) && p.curves.iter().all(|c| map.contains_key(c)) {
            let copy = drift_core::Path {
                curves: p.curves.iter().map(|c| map[c]).collect(),
                closed: p.closed,
            };
            if let Ok(new) = dst.add_path(copy) {
                paths.insert(id, new);
            }
        }
    }
    for (id, mut fill) in fills {
        fill.path = fill.path.and_then(|p| paths.get(&p).copied());
        fill.boundary = fill.boundary.iter().map(|e| map[e]).collect();
        fill.boundary.sort_unstable();
        fill.seed += offset;
        fill.layer = layer(dst, fill.layer);
        if !same {
            fill.shown = None;
        }
        // On the original's layer and in its place in the draw order.
        let copy = dst.add_fill(fill.clone());
        dst.set_fill(copy, fill);
        out.fills_of.insert(id, copy);
        if picked.fills.contains(&id) {
            out.fills.insert(copy);
        }
    }
    // Walls whose centrelines were copied: copies along the copies (they make their faces
    // when the copy is committed). Tees on walls copied too point at their copies.
    let mut walls: BTreeMap<drift_core::WallId, drift_core::WallId> = BTreeMap::new();
    for (id, w) in src.walls() {
        let Some(&centre) = paths.get(&w.centre) else {
            continue;
        };
        let mut copy = w.clone();
        copy.centre = centre;
        copy.made = Default::default();
        copy.layer = layer(dst, w.layer);
        if let Ok(new) = dst.add_wall(copy) {
            walls.insert(id, new);
            out.things.insert(ViewThing::Wall(id), ViewThing::Wall(new));
        }
    }
    for &new in walls.values() {
        if let Some(mut w) = dst.wall(new).cloned() {
            for e in &mut w.ends {
                e.tee = e.tee.and_then(|(h, s)| Some((*walls.get(&h)?, s)));
            }
            let _ = dst.set_wall(new, w);
        }
    }
    // Their openings: copies in the copies (they make their symbols when committed).
    let openings: Vec<(drift_core::OpeningId, drift_core::Opening)> = src
        .openings()
        .filter(|(_, o)| walls.contains_key(&o.wall))
        .map(|(id, o)| (id, o.clone()))
        .collect();
    let marks = dst.opening_marks();
    let mut added = Vec::new();
    for (id, mut o) in openings {
        o.wall = walls[&o.wall];
        o.made = Default::default();
        o.layer = o.layer.map(|l| layer(dst, l));
        let new = dst.add_opening_as_marked(o);
        if let Ok(n) = &new {
            out.things
                .insert(ViewThing::Opening(id), ViewThing::Opening(*n));
        }
        added.extend(new);
    }
    // Walls only some of whose segments were copied: walls of those.
    let mut parts = crate::walls::wall_parts(src, &|e| map.get(&e).copied());
    for part in &mut parts {
        part.wall.layer = layer(dst, part.wall.layer);
        for o in &mut part.openings {
            o.layer = o.layer.map(|l| layer(dst, l));
        }
    }
    added.extend(crate::walls::add_wall_parts(dst, parts));
    dst.settle_marks(&added, &marks);
    // Offsets whose source was copied: offsets of the copies (made when committed).
    let (of, records): (Vec<_>, Vec<drift_core::Offset>) = src
        .offsets()
        .filter(|(id, _)| offsets.contains(id))
        .map(|(id, o)| (id, o.clone()))
        .unzip();
    let copies = crate::offsets::copy_offsets(&records, dst, &|e| map.get(&e).copied(), false);
    for (id, copy) in of.into_iter().zip(copies) {
        let copy = copy.map(|c| (ViewThing::Offset(id), ViewThing::Offset(c)));
        out.things.extend(copy);
    }
    // Sweeps along a copied path: sweeps along the copies, made now, bringing their profiles.
    let mut blocks: BTreeMap<BlockId, BlockId> = BTreeMap::new();
    for (id, s) in crate::sweeps::along_copied(src, &picked_curves) {
        let profile = (s.profile, s.set);
        let profile = if same {
            Some(profile)
        } else {
            bring_block(src, dst, profile, &mut blocks)
        };
        let copy = profile.and_then(|profile| {
            let curves = |e: EntityId| map.get(&e).copied();
            crate::sweeps::copy_sweep(src, &s, dst, &curves, profile, false, &mut layer)
        });
        let copy = copy.map(|c| (ViewThing::Sweep(id), ViewThing::Sweep(c)));
        out.things.extend(copy);
    }
    // Fills bounded by their faces (a room's floor): onto the copies' faces, made now.
    let floors = crate::walls::face_fills(src, &walls, &|e| map.get(&e).copied(), &|p| p + offset);
    if !floors.is_empty() {
        drift_geom::walls::regenerate(dst);
        let mut placed = Vec::with_capacity(floors.len());
        for mut f in floors {
            f.fill.layer = layer(dst, f.fill.layer);
            placed.push(f);
        }
        for (from, copy) in crate::walls::add_face_fills(dst, placed) {
            out.fills_of.insert(from, copy);
            if picked.fills.contains(&from) {
                out.fills.insert(copy);
            }
        }
    }
    // Block copies, bringing their blocks along (matched by name) into another document.
    let mut dims = crate::block_dims::dimensions_on(src, &picked.instances);
    for d in &mut dims {
        dst.bring_style(src, &mut d.style, None);
    }
    for &id in &picked.instances {
        let Some(mut i) = src.instance(id).copied() else {
            continue;
        };
        if !same {
            let brought = bring_block(src, dst, (i.block, i.set), &mut blocks);
            let Some((block, set)) = brought else {
                continue;
            };
            i.set = set;
            i.block = block;
        }
        i.at += offset;
        i.layer = layer(dst, i.layer);
        if let Ok(copy) = dst.add_instance(i) {
            let _ = dst.set_instance(copy, i);
            out.instances.push(copy);
            out.copies.insert(id, copy);
        }
    }
    // Dimensions on their geometry, where all they are on was copied.
    let measured = crate::block_dims::add_dimensions(
        dst,
        &dims,
        &|e| map.get(&e).copied(),
        &|i| out.copies.get(&i).copied(),
        &Some,
        true,
    );
    for (id, copy) in measured {
        let of = |c| ViewThing::Mark(AnnotationRef::Dimension(c));
        out.things.insert(of(id), of(copy));
    }
    for &id in &picked.texts {
        let Some(mut t) = src.text(id).cloned() else {
            continue;
        };
        t.at += offset;
        t.layer = layer(dst, t.layer);
        let copy = dst.add_text(t.clone());
        dst.set_text(copy, t);
        out.things
            .insert(ViewThing::Text(id), ViewThing::Text(copy));
        out.texts.push(copy);
    }
    for &id in &picked.annotations {
        let Some(a) = src.annotation(id) else {
            continue;
        };
        let Some(on) = a.with_entities(&|e| map.get(&e).copied(), &|anchor| src.anchor_pos(anchor))
        else {
            continue;
        };
        // (In another drawing, a datum left behind is some other thing's id, or none.)
        if !same
            && let Annotation::Spot { what, .. } = a
            && what.from().is_some_and(|p| !map.contains_key(&p))
        {
            continue;
        }
        let mut copy = on.mapped(&|p| p + offset);
        // A copy of a section or elevation mark is a mark of its own, not the view's.
        copy.unlink(&|_| true);
        let mut look = src.style_override(AnnotationRef::Annotation(id));
        let note = match &mut copy {
            Annotation::Note { style, .. } => Some(style),
            _ => None,
        };
        dst.bring_style(src, &mut look, note);
        let Ok(made) = dst.add_annotation(copy) else {
            continue;
        };
        let of = |a| ViewThing::Mark(AnnotationRef::Annotation(a));
        out.things.insert(of(id), of(made));
        let (from, to) = (
            AnnotationRef::Annotation(id),
            AnnotationRef::Annotation(made),
        );
        dst.set_shown(to, src.shown(from));
        dst.set_style_override(to, look);
        out.annotations.push(made);
    }
    out
}

/// Everything in a document, as [`Picked`] (for pasting a copied fragment whole).
fn everything(doc: &Document) -> Picked {
    let referenced = doc.referenced_points();
    Picked {
        curves: doc
            .iter()
            .filter(|(id, _)| !referenced.contains(id))
            .map(|(id, _)| id)
            .collect(),
        instances: doc.instances().map(|(id, _)| id).collect(),
        texts: doc.texts().map(|(id, _)| id).collect(),
        fills: doc.fills().map(|(id, _)| id).collect(),
        annotations: doc.annotations().map(|(id, _)| id).collect(),
    }
}

/// The extent of what a fragment holds (for placing it under the pointer).
fn extent(doc: &Document) -> Bounds {
    let mut b: Bounds = doc
        .iter()
        .filter_map(|(id, _)| doc.shape(id))
        .map(|s| s.bounds())
        .collect();
    for (_, i) in doc.instances() {
        b.include(i.at);
    }
    for (_, t) in doc.texts() {
        b.include(t.at);
    }
    for (_, a) in doc.annotations() {
        if let Some(p) = crate::labels::label_world(doc, a) {
            b.include(p);
        }
    }
    b
}

/// Whether clipboard text is a copied piece of a sketch.
pub fn is_fragment(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with('{') && t.contains("\"format\": \"drift\"")
}

impl Editor {
    /// What is selected, for copying (and for picking again after a cancelled copy).
    pub fn picked(&self) -> Picked {
        let annotations = self.picked_notes_and_grids();
        // (A grid line picked by its bubble is picked.)
        let mut curves: Vec<EntityId> = self.selection.iter().copied().collect();
        for line in annotations.iter().filter_map(|n| self.grid_line(*n)) {
            if !curves.contains(&line) {
                curves.push(line);
            }
        }
        Picked {
            curves,
            instances: self.selected_instances.iter().copied().collect(),
            texts: self.selected_texts.iter().copied().collect(),
            fills: self.selected_fills.iter().copied().collect(),
            annotations,
        }
    }

    /// Pick `picked` again (what still exists), and nothing else.
    pub fn pick(&mut self, picked: &Picked) {
        self.selection = picked
            .curves
            .iter()
            .copied()
            .filter(|id| self.doc.contains(*id))
            .collect();
        self.selected_instances = picked
            .instances
            .iter()
            .copied()
            .filter(|id| self.doc.instance(*id).is_some())
            .collect();
        self.selected_texts = picked
            .texts
            .iter()
            .copied()
            .filter(|id| self.doc.text(*id).is_some())
            .collect();
        self.selected_fills = picked
            .fills
            .iter()
            .copied()
            .filter(|id| self.doc.fill(*id).is_some())
            .collect();
        self.selected_region = None;
        self.selected_annotation = None;
        self.annotation_picks = picked
            .annotations
            .iter()
            .copied()
            .filter(|id| self.doc.annotation(*id).is_some())
            .map(AnnotationRef::Annotation)
            .collect();
    }

    /// The selection as a small document of its own (`None` with nothing to copy: what
    /// walls and openings make copies only with them, so a door picked without its wall
    /// copies nothing; see [`openings_picked_alone`](Self::openings_picked_alone)).
    pub fn copy_fragment(&self) -> Option<Document> {
        let mut picked = self.picked();
        // What levels and coordinates are measured from goes with them, so they read the same.
        // (Not one whose own point or line stays behind: it isn't copied.)
        let copied: BTreeSet<EntityId> = picked
            .curves
            .iter()
            .copied()
            .chain(self.doc.defining_points(picked.curves.iter().copied()))
            .collect();
        for n in &picked.annotations {
            if let Some(Annotation::Spot { at, what, .. }) = self.doc.annotation(*n)
                && at.entity().is_none_or(|e| copied.contains(&e))
                && let Some(from) = what.from()
                && !picked.curves.contains(&from)
            {
                picked.curves.push(from);
            }
        }
        if picked.curves.is_empty()
            && picked.instances.is_empty()
            && picked.texts.is_empty()
            && picked.annotations.is_empty()
        {
            return None;
        }
        let mut fragment = Document::new();
        fragment.set_units(self.doc.units());
        fragment.begin();
        let made = copy_into(&self.doc, &mut fragment, &picked, DVec2::ZERO, false);
        fragment.commit("Copy");
        (!made.is_empty()).then_some(fragment)
    }

    /// The selection as clipboard text (`None` with nothing to copy).
    pub fn copy_selection(&self) -> Option<String> {
        let fragment = self.copy_fragment()?;
        Some(drift_io::save(&fragment, &drift_io::Metadata::default()))
    }

    /// Copy the selection and delete it. `None`, and nothing deleted, with nothing to copy
    /// or with openings picked without their wall: they don't copy, so a cut would lose them.
    pub fn cut_fragment(&mut self) -> Option<Document> {
        if self.openings_picked_alone() {
            return None;
        }
        let fragment = self.copy_fragment()?;
        self.delete_selection();
        Some(fragment)
    }

    /// Copy the selection as clipboard text and delete it.
    #[cfg(test)]
    pub fn cut_selection(&mut self) -> Option<String> {
        if self.openings_picked_alone() {
            return None;
        }
        let text = self.copy_selection()?;
        self.delete_selection();
        Some(text)
    }

    /// Paste copied geometry: centred on `at`, or where it was copied from (`None`). The
    /// pasted things become the selection. Returns how many were pasted.
    pub fn paste(&mut self, text: &str, at: Option<DVec2>) -> Result<usize, String> {
        let (fragment, _) = drift_io::load(text).map_err(|e| e.to_string())?;
        self.paste_fragment(&fragment, at)
    }

    /// Paste a copied piece of a sketch (see [`Editor::copy_fragment`]), as
    /// [`Editor::paste`] does.
    pub fn paste_fragment(
        &mut self,
        fragment: &Document,
        at: Option<DVec2>,
    ) -> Result<usize, String> {
        let picked = everything(fragment);
        let offset = match at {
            Some(at) => {
                let b = extent(fragment);
                if b.is_empty() {
                    DVec2::ZERO
                } else {
                    at - (b.min + b.max) * 0.5
                }
            }
            None => DVec2::ZERO,
        };
        let before = Records::of(&self.doc);
        self.doc.begin();
        let made = copy_into(fragment, &mut self.doc, &picked, offset, false);
        let unlinked = unlink_unmatched_formulas(&mut self.doc, &before);
        if !self.commit("Paste") {
            return Err("the pasted geometry could not be solved".into());
        }
        if !unlinked.is_empty() {
            self.out.inform(format!(
                "Kept the copied sizes and unlinked formulas this drawing's variables don't \
                 match: {}",
                unlinked.join(", ")
            ));
        }
        self.selection = picked
            .curves
            .iter()
            .filter_map(|id| made.entities.get(id).copied())
            .collect();
        self.pick_made_copies(made.instances.iter().copied());
        self.selected_fills = made.fills;
        self.selected_texts = made.texts.iter().copied().collect();
        self.selected_region = None;
        self.selected_annotation = None;
        self.annotation_picks = made
            .annotations
            .iter()
            .map(|id| drift_core::AnnotationRef::Annotation(*id))
            .collect();
        let n = self.selection.len()
            + self.selected_instances.len()
            + made.texts.len()
            + made.annotations.len();
        self.pick_trim_of_paths();
        Ok(n)
    }
}

/// The block of `dst` that a copy or a sweep of block `from` of `src`, drawn with `set`, is of
/// there, and its set: the one of that name, else brought along. `brought` keeps which is which.
fn bring_block(
    src: &Document,
    dst: &mut Document,
    (from, set): (BlockId, u32),
    brought: &mut BTreeMap<BlockId, BlockId>,
) -> Option<(BlockId, u32)> {
    let to = match brought.get(&from) {
        Some(b) => *b,
        None => {
            let source = src.block(from)?;
            let existing = dst
                .blocks()
                .find(|(_, b)| b.name == source.name)
                .map(|(id, _)| id);
            let to = existing.unwrap_or_else(|| {
                let mut block = source.clone();
                // (A file it follows is said in full there: its place from the drawing's
                // folder is from another drawing's.)
                if let Some(link) = &mut block.link {
                    link.relative.clear();
                }
                // (Its category is the other drawing's of that name.)
                dst.bring_category(src, &mut block);
                dst.add_block(block)
            });
            brought.insert(from, to);
            to
        }
    };
    // The values shown are a set of its own block's: in a block the other drawing already had
    // under that name, the same set if it is the same block (brought along when it lacks it),
    // and otherwise the block as drawn.
    let set = if set == drift_core::blocks::AS_DRAWN {
        set
    } else {
        carried_set(src, dst, from, to, set)
    };
    Some((to, set))
}

/// The walls, openings, offsets and sweeps a document has (to tell the ones a paste made).
struct Records {
    walls: BTreeSet<WallId>,
    openings: BTreeSet<OpeningId>,
    offsets: BTreeSet<OffsetId>,
    sweeps: BTreeSet<drift_core::SweepId>,
}

impl Records {
    fn of(doc: &Document) -> Self {
        Records {
            walls: doc.walls().map(|(id, _)| id).collect(),
            openings: doc.openings().map(|(id, _)| id).collect(),
            offsets: doc.offsets().map(|(id, _)| id).collect(),
            sweeps: doc.sweeps().map(|(id, _)| id).collect(),
        }
    }
}

/// The formulas of walls, openings, offsets and sweeps pasted into `doc` (those not in `before`)
/// that its variables don't give the size copied, unlinked: the size copied stays (#605).
/// That is a formula naming a variable the drawing lacks (it would refuse every later
/// variable change) or one of the same name with another value (it would resize the copy
/// at the next change without saying so). Formulas giving the size copied, as within the
/// drawing they were copied from, stay linked. Returns those unlinked, described.
fn unlink_unmatched_formulas(doc: &mut Document, before: &Records) -> Vec<String> {
    let eval = drift_core::params::evaluate(doc);
    let gives = |e: &str, size: f64| {
        drift_core::params::evaluate_text(doc, &eval, e, drift_core::Kind::Length)
            .is_ok_and(|v| (v.value - size).abs() <= 1e-9 * size.abs().max(1.0))
    };
    let unmatched = |a: &Option<drift_core::Amount>| {
        let expr = a.as_ref().and_then(|a| Some((a.expr.as_deref()?, a.value)));
        expr.filter(|(e, size)| !gives(e, *size))
            .map(|(e, _)| e.to_owned())
    };
    let mut unlinked = Vec::new();
    let mut walls = Vec::new();
    let mut heights = Vec::new();
    for (id, w) in doc.walls().filter(|(id, _)| !before.walls.contains(id)) {
        if let Some(e) = w
            .thickness_expr
            .as_deref()
            .filter(|e| !gives(e, w.thickness))
        {
            unlinked.push(format!("wall thickness `{e}`"));
            walls.push(id);
        }
        if let Some(e) = unmatched(&w.height) {
            unlinked.push(format!("wall height `{e}`"));
            heights.push(id);
        }
    }
    let mut openings = Vec::new();
    for (id, o) in doc
        .openings()
        .filter(|(id, _)| !before.openings.contains(id))
    {
        let mut o = o.clone();
        let mut changed = false;
        if let Some(e) = o.width_expr.take() {
            if gives(&e, o.width) {
                o.width_expr = Some(e);
            } else {
                unlinked.push(format!("opening width `{e}`"));
                changed = true;
            }
        }
        if let drift_core::OpeningAt::From { offset, expr, .. } = &mut o.at
            && let Some(e) = expr.take()
        {
            if gives(&e, *offset) {
                *expr = Some(e);
            } else {
                unlinked.push(format!("opening position `{e}`"));
                changed = true;
            }
        }
        if let Some(e) = unmatched(&o.sill) {
            unlinked.push(format!("opening sill `{e}`"));
            o.sill = o.sill.map(|s| s.value.into());
            changed = true;
        }
        if changed {
            openings.push((id, o));
        }
    }
    let mut offsets = Vec::new();
    for (id, o) in doc.offsets().filter(|(id, _)| !before.offsets.contains(id)) {
        if let Some(e) = o.distance_expr.as_deref().filter(|e| !gives(e, o.distance)) {
            unlinked.push(format!("offset distance `{e}`"));
            offsets.push(id);
        }
    }
    let mut sweeps = Vec::new();
    for (id, s) in doc.sweeps().filter(|(id, _)| !before.sweeps.contains(id)) {
        if let Some(e) = unmatched(&Some(s.reveal.clone())) {
            unlinked.push(format!("sweep reveal `{e}`"));
            let reveal = s.reveal.value.into();
            sweeps.push((
                id,
                drift_core::Sweep {
                    reveal,
                    ..s.clone()
                },
            ));
        }
    }
    for (id, s) in sweeps {
        let _ = doc.set_sweep(id, s);
    }
    for id in walls {
        if let Some(mut w) = doc.wall(id).cloned() {
            w.thickness_expr = None;
            let _ = doc.set_wall(id, w);
        }
    }
    for id in heights {
        if let Some(mut w) = doc.wall(id).cloned() {
            w.height = w.height.map(|h| h.value.into());
            let _ = doc.set_wall(id, w);
        }
    }
    for (id, o) in openings {
        let _ = doc.set_opening(id, o);
    }
    for id in offsets {
        if let Some(mut o) = doc.offset(id).cloned() {
            o.distance_expr = None;
            let _ = doc.set_offset(id, o);
        }
    }
    unlinked
}

/// The set of `to` (a block of `dst`) that shows what `set` of `from` (a block of `src`)
/// shows, brought along when `to` lacks it: a type by its name (when `to` has a type of
/// that name with other values, as a copy's own values instead), a copy's own values with
/// the type they change. The block as drawn when the two blocks aren't drawn the same way.
fn carried_set(src: &Document, dst: &mut Document, from: BlockId, to: BlockId, set: u32) -> u32 {
    let as_drawn = drift_core::blocks::AS_DRAWN;
    let (Some(source), Some(target)) = (src.block(from), dst.block(to)) else {
        return as_drawn;
    };
    let Some(wanted) = source.sets.get(&set) else {
        return as_drawn;
    };
    // (The sketches say whether the two are drawn the same way: a block's curves are
    // drawn from its sketch, and as text their angles aren't exactly what they were.)
    let Some(sketch) = source
        .sketch
        .as_ref()
        .filter(|s| Some(*s) == target.sketch.as_ref())
    else {
        return as_drawn;
    };
    let mut target = target.clone();
    let id = carry_into(&mut target, source, sketch, set, wanted);
    if dst.block(to) != Some(&target) {
        dst.set_block(to, target);
    }
    id
}

/// [`carried_set`], on the block the set goes to.
fn carry_into(
    target: &mut drift_core::Block,
    source: &drift_core::Block,
    sketch: &Document,
    set: u32,
    wanted: &drift_core::ValueSet,
) -> u32 {
    // Everything the set is drawn with that isn't the sketch's own.
    let differing = || -> std::collections::BTreeMap<_, _> {
        source
            .values_of(set)
            .into_iter()
            .filter(|(v, e)| sketch.variable(*v).is_some_and(|x| x.expr != *e))
            .collect()
    };
    let (base, values) = if wanted.is_type() {
        match target.type_named(&wanted.name) {
            Some(known) if target.sets[&known].values == wanted.values => return known,
            // The name is another type's there: these values are the copy's own.
            Some(_) => (None, differing()),
            None => {
                let id = target.free_set_id();
                let order = target.next_type_order();
                target.sets.insert(
                    id,
                    drift_core::ValueSet {
                        order,
                        ..wanted.clone()
                    },
                );
                return id;
            }
        }
    } else {
        // Its type first; then its changes to that, or (the type not being the same
        // there) everything it is drawn with.
        let base = source.type_of(set).and_then(|b| {
            let ty = &source.sets[&b];
            let there = carry_into(target, source, sketch, b, ty);
            target
                .sets
                .get(&there)
                .is_some_and(|s| s.is_type())
                .then_some(there)
        });
        match base {
            Some(_) => (base, wanted.values.clone()),
            None => (None, differing()),
        }
    };
    if values.is_empty() {
        return base.unwrap_or(drift_core::blocks::AS_DRAWN);
    }
    if let Some(known) = target.own_set_with(base, &values) {
        return known;
    }
    let id = target.free_set_id();
    target.sets.insert(
        id,
        drift_core::ValueSet {
            name: String::new(),
            base,
            order: 0,
            values,
            ..wanted.clone()
        },
    );
    id
}

#[cfg(test)]
#[path = "clipboard_formula_tests.rs"]
mod formula_tests;

#[cfg(test)]
mod tests {
    use drift_core::{LineKind, SketchText};

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A 20 × 10 rectangle with relations and a width dimension on a "Walls" layer, plus a
    /// line of text.
    fn sketch() -> Editor {
        let mut ed = Editor::default();
        let walls = ed.add_layer("Walls");
        ed.set_current_layer(walls);
        ed.doc.begin();
        let c =
            [v(0.0, 0.0), v(20.0, 0.0), v(20.0, 10.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
        let l: Vec<EntityId> = (0..4)
            .map(|n| ed.doc.add_line(c[n], c[(n + 1) % 4]).unwrap())
            .collect();
        ed.doc.set_style(l[3], LineKind::Construction);
        for (n, line) in l.iter().enumerate() {
            let rel = if n % 2 == 0 {
                Constraint::Horizontal { line: *line }
            } else {
                Constraint::Vertical { line: *line }
            };
            ed.doc.add_constraint(rel).unwrap();
        }
        ed.doc
            .add_constraint(Constraint::Distance {
                a: c[0],
                b: c[1],
                value: 20.0,
            })
            .unwrap();
        ed.commit("Rectangle");
        ed.add_text(SketchText::new("Hall", v(2.0, 2.0), 3.0));
        ed.selected_texts.clear();
        ed
    }

    #[test]
    fn copy_and_paste_within_a_sketch() {
        let mut ed = sketch();
        // (Select all takes the text too.)
        ed.select_all();
        let lines = ed.selection.len() + ed.selected_texts.len();
        let (entities, relations) = (ed.doc.len(), ed.doc.constraint_count());
        let text = ed.copy_selection().expect("something to copy");
        assert!(is_fragment(&text));
        // Pasted centred on a point: the copy's middle lands there.
        let n = ed.paste(&text, Some(v(110.0, 55.0))).unwrap();
        assert_eq!(n, lines);
        assert_eq!(ed.doc.len(), 2 * entities);
        assert_eq!(ed.doc.constraint_count(), 2 * relations);
        let b: Bounds = ed
            .selection
            .iter()
            .filter_map(|id| ed.doc.shape(*id))
            .map(|s| s.bounds())
            .collect();
        assert!(((b.min + b.max) * 0.5 - v(110.0, 55.0)).length() < 1e-9);
        // The copies keep their layer and style, and the layer isn't duplicated.
        assert_eq!(
            ed.doc.layers().filter(|(_, l)| l.name == "Walls").count(),
            1
        );
        let styles = ed
            .selection
            .iter()
            .filter(|id| ed.doc.get(**id).unwrap().style == LineKind::Construction)
            .count();
        assert_eq!(styles, 1);
        // One undo step.
        ed.undo();
        assert_eq!(ed.doc.len(), entities);
    }

    #[test]
    fn paste_into_another_sketch_brings_layers_and_text() {
        let mut from = sketch();
        from.select_all();
        from.selected_texts = from.doc.texts().map(|(id, _)| id).collect();
        let text = from.copy_selection().unwrap();
        let mut to = Editor::default();
        let n = to.paste(&text, None).unwrap();
        assert_eq!(n, 5, "four lines and the text");
        assert!(to.doc.layers().any(|(_, l)| l.name == "Walls"));
        assert_eq!(to.doc.texts().count(), 1);
        assert_eq!(to.doc.constraint_count(), 5);
        // In place: the same coordinates as the original.
        assert_eq!(to.bounds().min, v(0.0, 0.0));
    }

    /// A copy pasted into another drawing is of that drawing's category of the same name
    /// (#1020): added there if it has none, and as it is there if it has one. A block the
    /// drawing already has under that name stays what it is there.
    #[test]
    fn a_pasted_copy_is_of_the_category_of_the_same_name() {
        use drift_core::{Category, Height};
        let bed = crate::library::all().iter().find(|e| e.family == "Bed");
        let bed = bed.expect("a bed");
        let mut from = Editor::default();
        let block = from.place_library(bed, v(0.0, 0.0), 0.0, false);
        let name = from.doc.block(block).unwrap().name.clone();
        from.selected_instances = from.doc.instances().map(|(id, _)| id).collect();
        let text = from.copy_selection().unwrap();
        let of = |ed: &Editor| {
            let block = ed.doc.block_named(&name).and_then(|id| ed.doc.block(id));
            let block = block.expect("the bed's block");
            let category = block.category.and_then(|c| ed.doc.category(c));
            (
                category.map(|c| c.name.clone()),
                category.and_then(|c| c.height),
            )
        };

        // Into a drawing without it: the category comes along, with its height.
        let mut to = Editor::default();
        to.paste(&text, None).unwrap();
        assert_eq!(of(&to), (Some("Furniture".into()), Some(Height::to(750.0))));
        assert_eq!(to.doc.categories().count(), 1);
        to.undo();
        assert_eq!(to.doc.categories().count(), 0, "one undo step");

        // Into one that has a category of that name: its own, as it is there.
        let mut to = Editor::default();
        let low = Some(Height::to(500.0));
        to.doc.add_category(Category::new("furniture", low));
        to.paste(&text, None).unwrap();
        assert_eq!(of(&to), (Some("furniture".into()), low));
        assert_eq!(to.doc.categories().count(), 1);

        // Into one that has the block, as something else: it stays that.
        let mut to = Editor::default();
        let rugs = to.doc.add_category(Category::new("Rugs", None));
        let had = to.library_block(bed);
        to.doc.set_block_category(had, Some(rugs));
        to.paste(&text, None).unwrap();
        assert_eq!(of(&to), (Some("Rugs".into()), None));
    }

    #[test]
    fn cut_removes_and_plain_text_is_not_a_fragment() {
        let mut ed = sketch();
        ed.select_all();
        let text = ed.cut_selection().unwrap();
        assert!(ed.doc.iter().next().is_none());
        assert!(ed.paste(&text, None).is_ok());
        assert!(!is_fragment("hello"));
        assert!(ed.paste("hello", None).is_err());
        assert!(Editor::default().copy_selection().is_none());
    }

    #[test]
    fn groups_copied_whole_are_new_groups_and_a_part_of_one_is_loose() {
        assert_eq!(numbered_name("Panel", ["Panel"].into_iter()), "Panel 2");
        assert_eq!(
            numbered_name("Panel 2", ["Panel", "Panel 2"].into_iter()),
            "Panel 3"
        );
        assert_eq!(numbered_name("Desk", ["Panel"].into_iter()), "Desk");
        let mut ed = sketch();
        let lines: Vec<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        ed.selection = lines[..2].iter().copied().collect();
        let a = ed.make_group().unwrap();
        ed.selection = lines[2..].iter().copied().collect();
        let b = ed.make_group().unwrap();
        // Both groups, copied and pasted: two new groups of the copies.
        ed.selection = lines.iter().copied().collect();
        let text = ed.copy_selection().unwrap();
        ed.paste(&text, Some(v(100.0, 0.0))).unwrap();
        let names: Vec<String> = ed.doc.groups().map(|(_, g)| g.name.clone()).collect();
        assert_eq!(names, ["Group 1", "Group 2", "Group 3", "Group 4"]);
        for (id, g) in ed.doc.groups() {
            assert_eq!(g.members.len(), 2);
            if id != a && id != b {
                assert!(g.members.iter().all(|m| ed.selection.contains(m)));
            }
        }
        assert_eq!(
            ed.doc.group(a).unwrap().members,
            lines[..2].iter().copied().collect()
        );
        // One undo step takes the copies and their groups.
        ed.undo();
        assert_eq!(ed.doc.groups().count(), 2);
        // Part of a group: loose copies.
        ed.selection = [lines[0]].into();
        ed.duplicate_selection();
        assert_eq!(ed.doc.groups().count(), 2);
        assert_eq!(ed.doc.group_of(*ed.selection.first().unwrap()), None);
    }

    #[test]
    fn a_level_is_copied_with_what_it_is_on_and_measured_from() {
        use drift_core::{Anchor, SpotKind};
        let v = DVec2::new;
        let mut ed = Editor::default();
        ed.doc.begin();
        let ground = ed.doc.add_point(v(0.0, 100.0));
        let (p, q) = (
            ed.doc.add_point(v(0.0, 340.0)),
            ed.doc.add_point(v(50.0, 340.0)),
        );
        let floor = ed.doc.add_line(p, q).unwrap();
        let level = ed
            .doc
            .add_annotation(Annotation::Spot {
                at: Anchor::Curve {
                    curve: floor,
                    t: 0.5,
                },
                what: SpotKind::Level {
                    datum: Some(ground),
                },
                label: v(10.0, 0.0),
                prefix: String::new(),
                suffix: String::new(),
                text: String::new(),
            })
            .unwrap();
        ed.commit("Level");
        // Alone it has nothing to stand on: nothing is copied, and a cut takes nothing.
        ed.selected_annotation = Some(level);
        assert!(ed.cut_fragment().is_none());
        assert!(ed.doc.annotation(level).is_some());
        // With its line it reads the same in another drawing.
        ed.selection = [floor].into();
        let text = ed.copy_selection().unwrap();
        let mut other = Editor::default();
        other.paste(&text, Some(v(5000.0, -900.0))).unwrap();
        let (_, copy) = other.doc.annotations().next().expect("the level");
        let Annotation::Spot { at, what, .. } = copy else {
            panic!("a level");
        };
        let Some(drift_core::SpotValue::Level(height)) = other.doc.spot_value(at, *what) else {
            panic!("a height");
        };
        assert!((height - 240.0).abs() < 1e-9, "{height}");
    }

    /// A named style (#805) goes along to another drawing; one there of the same name is the
    /// one that is followed.
    #[test]
    fn what_is_pasted_follows_the_style_of_that_name_here_or_brings_its_own() {
        use drift_core::{ArrowStyle, NamedStyle, StyleOverride};
        let style = |arrow| NamedStyle {
            name: "Sizes".into(),
            look: StyleOverride {
                arrow: Some(arrow),
                ..Default::default()
            },
            note: None,
        };
        let mut from = sketch();
        let id = from.doc.add_named_style(style(ArrowStyle::Tick)).unwrap();
        let refs: Vec<AnnotationRef> = from
            .doc
            .constraints()
            .filter(|(_, c)| c.is_dimension())
            .map(|(id, _)| AnnotationRef::Dimension(id))
            .collect();
        assert!(!refs.is_empty(), "a dimension to copy");
        for r in &refs {
            from.doc.set_style_override(
                *r,
                StyleOverride {
                    named: Some(id),
                    text_height: Some(9.0),
                    arrow: Some(ArrowStyle::Tick),
                    ..Default::default()
                },
            );
        }
        from.select_all();
        let text = from.copy_selection().unwrap();
        let pasted = |to: &Editor| {
            let looks: Vec<_> = to.doc.style_overrides().map(|(_, l)| l).collect();
            assert_eq!(looks.len(), refs.len());
            looks[0]
        };
        // A drawing without it: its own comes, whatever ids are taken there.
        let mut to = Editor::default();
        for _ in 0..5 {
            to.doc.add_sheet(drift_core::Sheet::new("Spare"));
        }
        to.paste(&text, None).unwrap();
        let look = pasted(&to);
        let here = to.doc.named_style_called("Sizes", false);
        assert!(here.is_some() && look.named == here);
        assert_eq!(look.arrow, Some(ArrowStyle::Tick));
        // Pasted again, it isn't brought twice.
        to.paste(&text, None).unwrap();
        assert_eq!(to.doc.named_styles().len(), 1);
        // One with a style of that name: it looks as that says, but for what was its own.
        let mut to = Editor::default();
        let here = to.doc.add_named_style(style(ArrowStyle::Open)).unwrap();
        to.paste(&text, None).unwrap();
        let look = pasted(&to);
        assert_eq!(
            (look.named, look.arrow),
            (Some(here), Some(ArrowStyle::Open))
        );
        assert_eq!(look.text_height, Some(9.0));
        assert_eq!(to.doc.named_styles().len(), 1);
    }
}
