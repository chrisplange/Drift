//! Picking several kinds of things at once: what a selection box takes besides geometry
//! (sketch text here; dimensions and annotations in the app, which lays them out on screen),
//! and the text and annotations that move, turn, copy and mirror with the picked geometry.

use std::collections::{BTreeMap, BTreeSet};

use crate::array_copies::CopyPart;
use crate::build::BuildObject;
use crate::editor::{Editor, PickKind};
use crate::tools::Modifiers;
use drift_core::{
    Annotation, AnnotationId, AnnotationRef, Bounds, ConstraintId, DVec2, Document, EntityId,
    FillId, GroupId, OffsetId, SketchText, TextId,
};

/// What a selection box does to what was picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxMode {
    /// A plain box: only what's in it is picked.
    Replace,
    /// With Shift: what's in it is picked too.
    Add,
    /// With Ctrl: what's in it that was picked is let go, and the rest of it picked (#614).
    Toggle,
}

impl BoxMode {
    /// The mode of a box ended with `mods` held (Ctrl before Shift, as in a click).
    pub fn of(mods: Modifiers) -> Self {
        if mods.command {
            Self::Toggle
        } else if mods.shift {
            Self::Add
        } else {
            Self::Replace
        }
    }
}

/// What a selection box toggles as one, however many of its parts are in the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum BoxUnit {
    Build(BuildObject),
    Offset(OffsetId),
    Sweep(drift_core::SweepId),
    /// An array, or a copy (by its place) of the open one.
    Array(drift_core::ArrayId, Option<u32>),
    Group(GroupId),
    Alone(EntityId),
}

/// Put each of `found` in `picked`, or take it out if it is there.
pub(crate) fn toggle_each<T: Ord>(picked: &mut BTreeSet<T>, found: impl IntoIterator<Item = T>) {
    for t in found {
        if !picked.remove(&t) {
            picked.insert(t);
        }
    }
}

/// A selection box or lasso just made: its corners (world; a lasso's box), whether it is a
/// crossing box (dragged right to left), and what it does to what was picked.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxPick {
    pub rect: Bounds,
    pub crossing: bool,
    pub mode: BoxMode,
    /// A lasso's outline (world), which closes from its last point back to the first.
    pub lasso: Option<Vec<DVec2>>,
}

/// Sketch text and annotations picked with the geometry, as they were when a move, turn or
/// mirror began.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Riders {
    /// Each text, and the middle of its outline.
    pub texts: Vec<(TextId, SketchText, DVec2)>,
    /// Each annotation, and where its label was (world).
    pub notes: Vec<(AnnotationId, Annotation, Option<DVec2>)>,
}

impl Riders {
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty() && self.notes.is_empty()
    }

    /// Whether nothing rides along but grid lines' names, which go where their lines do.
    pub(crate) fn only_names(&self) -> bool {
        let name = |n: &(_, Annotation, _)| matches!(n.1, Annotation::Grid { .. });
        self.texts.is_empty() && self.notes.iter().all(name)
    }

    /// Whether grid lines are all that is picked, `curves` being the curves picked with these:
    /// copies of them are further lines of the same grid.
    fn only_grids(&self, doc: &Document, curves: &BTreeSet<EntityId>) -> bool {
        self.texts.is_empty()
            && crate::grids::only_grids(doc, curves, self.notes.iter().map(|n| &n.1))
    }

    /// Where the riders alone turn about: a lone text's anchor, or the middle of them all.
    pub fn centre(&self) -> Option<DVec2> {
        if let ([(_, t, _)], []) = (self.texts.as_slice(), self.notes.as_slice()) {
            return Some(t.at);
        }
        let mut b = Bounds::EMPTY;
        for (_, _, c) in &self.texts {
            b.include(*c);
        }
        for p in self.notes.iter().filter_map(|n| n.2) {
            b.include(p);
        }
        (!b.is_empty()).then(|| b.center())
    }

    /// Where a move of the riders alone goes from: the first text's anchor, or the first
    /// note's label.
    pub fn base(&self) -> Option<DVec2> {
        self.texts
            .first()
            .map(|t| t.1.at)
            .or_else(|| self.notes.iter().find_map(|n| n.2))
    }
}

/// The angle (degrees) a direction at `angle` turns to under `f`, from `at`.
fn mapped_angle(f: &dyn Fn(DVec2) -> DVec2, at: DVec2, angle: f64) -> f64 {
    let d = f(at + DVec2::from_angle(angle.to_radians())) - f(at);
    d.y.atan2(d.x).to_degrees().rem_euclid(360.0)
}

impl Editor {
    /// Toggle the geometry and fills a Ctrl box found: what was picked is let go, the rest is
    /// picked, and nothing else changes. A wall, opening, offset or group goes once and whole
    /// (picked when all of it is), and a shape's fill with its outline, as a click in it does.
    pub(crate) fn toggle_in_box(&mut self, mut found: Vec<EntityId>, fills: Vec<FillId>) {
        // (With edges filtered out, a fill alone, as for a click.)
        let filter = self.prefs.pick_filter;
        let edges = filter.has(PickKind::Edges);
        let groups = edges || filter.has(PickKind::Blocks);
        let mut lone = Vec::new();
        // Each thing found: what picking it selects, and whether it is picked.
        let mut things: Vec<(BTreeSet<EntityId>, bool)> = Vec::new();
        let mut shapes = Vec::new();
        for f in fills {
            let outline = self.shape_outline(f);
            match outline {
                // (The group decides: its shapes' fills follow it.)
                // (Not one with nothing in it that can be picked.)
                Some(o)
                    if groups
                        && self.fill_group(f).is_some_and(|g| {
                            self.doc
                                .group(g)
                                .is_some_and(|g| g.members.iter().any(|m| self.can_stay_picked(*m)))
                        }) =>
                {
                    found.extend(o.first());
                }
                // (Picked if the fill is, or all of the outline.)
                Some(mut o) if edges => {
                    o.retain(|c| self.can_stay_picked(*c));
                    let picked = self.selected_fills.contains(&f)
                        || !o.is_empty() && o.iter().all(|c| self.selection.contains(c));
                    things.push((o.into_iter().collect(), picked));
                    shapes.push((f, picked));
                }
                _ => lone.push(f),
            }
        }
        let of_shapes: BTreeSet<EntityId> =
            things.iter().flat_map(|t| t.0.iter().copied()).collect();
        // (A shape's curves go with its fill.)
        let others = self.box_sets(&found);
        things.extend(others.into_iter().filter(|t| !t.0.is_subset(&of_shapes)));
        let area = self.region().map(|r| self.region_curves(&r));
        let fills_before = self.selected_fills.clone();
        // (What two of them share stays picked if either is.)
        for (set, _) in things.iter().filter(|t| t.1) {
            for id in set {
                self.selection.remove(id);
            }
        }
        for (set, _) in things.iter().filter(|t| !t.1) {
            self.selection.extend(set);
        }
        // An area picked goes with its outline.
        if area.is_some_and(|a| {
            let gone = |c: &EntityId| !self.selection.contains(c);
            a.iter()
                .any(|c| gone(c) && things.iter().any(|t| t.1 && t.0.contains(c)))
        }) {
            self.selected_region = None;
        }
        self.sync_group_fills();
        // (Other groups' fills stay as they were.)
        let changed: Vec<FillId> = fills_before
            .symmetric_difference(&self.selected_fills)
            .copied()
            .collect();
        for f in changed {
            let toggled = self
                .shape_outline(f)
                .is_some_and(|o| o.iter().any(|c| things.iter().any(|t| t.0.contains(c))));
            if !toggled && fills_before.contains(&f) {
                self.selected_fills.insert(f);
            } else if !toggled {
                self.selected_fills.remove(&f);
            }
        }
        for (f, picked) in shapes {
            if picked {
                self.selected_fills.remove(&f);
            } else {
                self.selected_fills.insert(f);
            }
        }
        toggle_each(&mut self.selected_fills, lone);
        // (A wall let go forgets the segment clicked last.)
        self.drop_stale_seg();
    }

    /// What picking each thing among `found` selects, and whether it is picked: one set each
    /// for a wall, opening, offset or group, whichever parts of it are there, and one for
    /// anything else. Empty ones are left out.
    fn box_sets(&self, found: &[EntityId]) -> Vec<(BTreeSet<EntityId>, bool)> {
        let groups = self.doc.group_index();
        let mut units: BTreeMap<BoxUnit, Vec<EntityId>> = BTreeMap::new();
        // A wall's centreline points found (with the Points kind alone): they go with the
        // wall when it is there.
        let mut grips: BTreeMap<BoxUnit, Vec<EntityId>> = BTreeMap::new();
        for &id in found {
            let hit = self.build_at(id);
            // A picked wall's centreline shows, and so is in the box with its faces: it goes
            // with the wall, as a click on it does (with centrelines shown too, where a click
            // picks one alone). Its points are grips, and stay points.
            let of_picked = hit.is_some_and(|h| {
                h.centre().is_some_and(|w| self.wall_picked(w))
                    && self.doc.get(id).is_some_and(|e| !e.kind.is_point())
            });
            let unit = if let Some(hit) =
                hit.filter(|h| h.generated() || of_picked || self.clicked_whole(id).is_some())
            {
                BoxUnit::Build(hit.object())
            } else if let Some(x) = self.offset_of(id) {
                BoxUnit::Offset(x)
            } else if let Some(s) = self.sweep_of(id) {
                BoxUnit::Sweep(s)
            } else if let Some(a) = self.array_of(id) {
                let place = || self.array_place(CopyPart::Entity(id)).map(|(_, k)| k);
                BoxUnit::Array(a, (self.opened_array() == Some(a)).then(place).flatten())
            } else {
                match groups.get(&id) {
                    Some(g) if self.open_group != Some(*g) => BoxUnit::Group(*g),
                    _ => match hit {
                        Some(hit) if self.doc.get(id).is_some_and(|e| e.kind.is_point()) => {
                            let wall = BoxUnit::Build(hit.object());
                            grips.entry(wall).or_default().push(id);
                            continue;
                        }
                        _ => BoxUnit::Alone(id),
                    },
                }
            };
            units.entry(unit).or_default().push(id);
        }
        for (wall, ids) in &mut grips {
            if !units.contains_key(wall) {
                units.extend(ids.drain(..).map(|id| (BoxUnit::Alone(id), vec![id])));
            }
        }
        units
            .into_iter()
            .map(|(unit, ids)| {
                let set: BTreeSet<EntityId> = match unit {
                    BoxUnit::Alone(id) => [id].into(),
                    BoxUnit::Array(..) => self.whole_copies(ids.into_iter().take(1)),
                    // (As a plain box widens them.)
                    BoxUnit::Build(BuildObject::Wall(w)) => self.pick_sets(self.wall_curves(w)),
                    BoxUnit::Build(_) | BoxUnit::Offset(_) | BoxUnit::Sweep(_) => {
                        self.pick_sets(self.walls_for_picks(ids.into_iter().take(1)))
                    }
                    // (As `pick_sets`, which would look through every group for each: #317.)
                    BoxUnit::Group(g) => self
                        .doc
                        .group(g)
                        .into_iter()
                        .flat_map(|g| g.members.iter().copied())
                        .filter(|e| self.prefs.pick_filter.allows(&self.doc, *e))
                        .chain(ids)
                        .collect(),
                };
                (unit, set)
            })
            .filter_map(|(unit, mut set)| {
                // (What is hidden or locked can't stay picked, so it doesn't say what is.)
                set.retain(|id| self.can_stay_picked(*id));
                if set.is_empty() {
                    return None;
                }
                let picked = set.is_subset(&self.selection);
                set.extend(grips.get(&unit).into_iter().flatten());
                Some((set, picked))
            })
            .collect()
    }

    /// The annotations picked (not dimensions): the primary one and those added to it.
    pub fn picked_notes(&self) -> Vec<AnnotationId> {
        let mut out: Vec<AnnotationId> = self.selected_annotation.into_iter().collect();
        for r in &self.annotation_picks {
            if let AnnotationRef::Annotation(id) = r
                && !out.contains(id)
            {
                out.push(*id);
            }
        }
        out.retain(|id| self.doc.annotation(*id).is_some());
        out
    }

    /// [`Self::picked_notes`], and the names of the grid lines picked: a grid line's bubbles
    /// go wherever it is copied to.
    pub fn picked_notes_and_grids(&self) -> Vec<AnnotationId> {
        let mut out = self.picked_notes();
        for (id, a) in self.doc.annotations() {
            if let Annotation::Grid { line, .. } = a
                && self.selection.contains(line)
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
        out
    }

    /// The dimensions added to the pick (with Shift or a box), besides the app's own.
    pub fn picked_dimensions(&self) -> Vec<ConstraintId> {
        self.annotation_picks
            .iter()
            .filter_map(|r| match r {
                AnnotationRef::Dimension(id) => Some(*id),
                AnnotationRef::Annotation(_) => None,
            })
            .filter(|id| self.doc.constraint(*id).is_some())
            .collect()
    }

    /// The picked text and annotations, as they are now.
    pub fn riders(&self) -> Riders {
        let texts = self
            .selected_texts
            .iter()
            .filter_map(|id| {
                let t = self.doc.text(*id)?.clone();
                let centre = self
                    .text_outline(*id)
                    .map_or(t.at, |o| (o.bounds.min + o.bounds.max) * 0.5);
                Some((*id, t, centre))
            })
            .collect();
        let notes = self
            .picked_notes_and_grids()
            .into_iter()
            .filter_map(|id| {
                let a = self.doc.annotation(id)?.clone();
                let label = crate::labels::label_world(&self.doc, &a);
                Some((id, a, label))
            })
            .collect();
        Riders { texts, notes }
    }

    /// Put the riders where the affine map `f` takes them from where they were, inside an
    /// open transaction (after the geometry has moved). A note's text lands where `f` takes
    /// it, whatever its leaders' geometry did; callouts follow their geometry.
    pub fn place_riders(&mut self, riders: &Riders, f: &dyn Fn(DVec2) -> DVec2) {
        for (id, t, _) in &riders.texts {
            let mut moved = t.clone();
            moved.at = f(t.at);
            moved.angle = mapped_angle(f, t.at, t.angle);
            self.doc.set_text(*id, moved);
        }
        for (id, a, label) in &riders.notes {
            let mut moved = a.mapped(f);
            if let (Annotation::Note { .. }, Some(label)) = (a, label)
                && let Some(placed) = crate::labels::with_label_at(&self.doc, &moved, f(*label))
            {
                moved = placed;
            }
            let _ = self.doc.set_annotation(*id, moved);
        }
    }

    /// Copies of the riders where `f` takes them, on the geometry `map` gives for each
    /// entity (inside an open transaction). Mirrored text still reads forwards: it keeps its
    /// angle, its middle landing where `f` takes it. Returns the copies.
    pub fn copy_riders(
        &mut self,
        riders: &Riders,
        map: &dyn Fn(EntityId) -> Option<EntityId>,
        f: &dyn Fn(DVec2) -> DVec2,
    ) -> (Vec<TextId>, Vec<AnnotationId>) {
        let o = f(DVec2::ZERO);
        let mirrored = (f(DVec2::X) - o).perp_dot(f(DVec2::Y) - o) < 0.0;
        let mut texts = Vec::new();
        for (_, t, centre) in &riders.texts {
            let mut copy = t.clone();
            if mirrored {
                copy.at = f(*centre) + (t.at - *centre);
            } else {
                copy.at = f(t.at);
                copy.angle = mapped_angle(f, t.at, t.angle);
            }
            let id = self.doc.add_text(copy.clone());
            self.doc.set_text(id, copy);
            texts.push(id);
        }
        let mut notes = Vec::new();
        for (id, a, _) in &riders.notes {
            let doc = &self.doc;
            let Some(on) = a.with_entities(map, &|anchor| doc.anchor_pos(anchor)) else {
                continue;
            };
            let mut copy = on.mapped(f);
            // A copied mark is a new mark: it isn't the view's.
            copy.unlink(&|_| true);
            let shown = self.doc.shown(AnnotationRef::Annotation(*id));
            let look = self.doc.style_override(AnnotationRef::Annotation(*id));
            if let Ok(new) = self.doc.add_annotation(copy) {
                self.doc.set_shown(AnnotationRef::Annotation(new), shown);
                self.doc
                    .set_style_override(AnnotationRef::Annotation(new), look);
                notes.push(new);
            }
        }
        if self.selected_instances.is_empty()
            && self.selected_fills.is_empty()
            && riders.only_grids(&self.doc, &self.selection)
        {
            self.name_grids_on(&notes);
        }
        (texts, notes)
    }

    /// The sketch texts in a box (world): all of their outline inside it, or (crossing) any
    /// of it. Text on hidden or locked layers is left out.
    pub fn texts_in(&self, rect: &Bounds, crossing: bool) -> Vec<TextId> {
        self.texts_in_area(&drift_geom::SelectArea::Rect(*rect), crossing)
    }

    /// The sketch texts in a selection box or lasso, by their outlines' boxes as
    /// [`Self::texts_in`].
    pub fn texts_in_area(&self, area: &drift_geom::SelectArea, crossing: bool) -> Vec<TextId> {
        self.doc
            .texts()
            .filter(|(_, t)| {
                self.doc
                    .layer(t.layer)
                    .is_some_and(|l| l.visible && !l.locked)
            })
            .filter_map(|(id, _)| {
                let b = self.text_outline(id)?.bounds;
                area.takes_bounds(&b, crossing).then_some(id)
            })
            .collect()
    }

    /// The one text picked, when it is the only one.
    pub fn sole_text(&self) -> Option<TextId> {
        match self.selected_texts.len() {
            1 => self.selected_texts.first().copied(),
            _ => None,
        }
    }

    /// Whether anything besides geometry is picked: text or annotations.
    pub fn picks_annotations(&self) -> bool {
        !self.selected_texts.is_empty()
            || self.selected_annotation.is_some()
            || !self.annotation_picks.is_empty()
    }
}
