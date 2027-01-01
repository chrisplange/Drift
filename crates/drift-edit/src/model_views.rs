//! Changing a drawing's views of a 3D model to what its changed file draws, in place: a curve
//! that is still there keeps its id, so dimensions, notes, hatches and relations on it stay and
//! read what it is now. What is lost is named, never dropped without a word.
//!
//! `drift_io::model::Model::redraw` says which curve is which; this puts it in the drawing, as
//! one step. What will become of the drawing is found by doing it on a copy
//! ([`Editor::plan_model_update`]), since much of it (fills, linked views, a solve that is
//! refused) is only known once it is committed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::{
    Anchor, Annotation, Bounds, Constraint, ConstraintId, DVec2, Document, DocumentError, EntityId,
    EntityKind, Fill, FillId, FillKind, LayerId, ModelCurve, ModelHatch, ModelId, ModelInk,
    ModelSource, ModelView, Shape, SheetAnnotation,
};
use drift_io::model::{
    HATCH_LAYER, Model, ModelFile, Redrawn, Side, ViewNow, ink_layer, layer_named, same_curve,
    turned,
};

use crate::editor::Editor;
use crate::model_marks::{mark_name, view_at_mark, view_of_camera};

/// What the step is called.
const LABEL: &str = "Update 3D views";

/// How far relations may be off (the share of their part of the drawing that a solve goes by)
/// and still say what the model now is.
const MET: f64 = 1e-6;

/// What an update does to a drawing, in words for the person to go by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelReport {
    /// How many curves are as they were, changed, new and gone.
    pub same: usize,
    pub changed: usize,
    pub added: usize,
    pub gone: usize,
    /// Dimensions on the model's curves that stay.
    pub dimensions_kept: usize,
    /// What can't be kept: dimensions, notes' leaders and the like, each with what it read.
    pub lost: Vec<String>,
    /// Dimensions that read something else now: from what, to what, and where.
    pub reads: Vec<String>,
    /// Dimensions that were driving what the model now says, and only measure it from here on.
    pub released: Vec<String>,
    /// Curves changed by hand where the model has changed too: they are what the model says.
    pub overwritten: Vec<String>,
    /// Views left as they are and why, and whatever else there is to say.
    pub notes: Vec<String>,
}

impl ModelReport {
    /// Add what another update did, to be said with this one's. (Not how many curves it drew.)
    pub fn take(&mut self, other: ModelReport) {
        self.lost.extend(other.lost);
        self.reads.extend(other.reads);
        self.released.extend(other.released);
        self.overwritten.extend(other.overwritten);
    }

    /// Whether the views are already as the file has them.
    pub fn is_nothing(&self) -> bool {
        self.changed + self.added + self.gone == 0
            && self.lost.is_empty()
            && self.reads.is_empty()
            && self.released.is_empty()
            && self.overwritten.is_empty()
    }
}

impl Editor {
    /// What [`update_model`](Self::update_model) would do, or why it can't.
    pub fn plan_model_update(&self, id: ModelId, to: &Redrawn) -> Result<ModelReport, String> {
        let mut trial = Editor::new(self.doc.clone());
        trial.prefs = self.prefs.clone();
        trial.update_model(id, to)
    }

    /// Draw the views of model `id` again from its file as it is now, and change the drawing to
    /// that: what a program that follows the file calls, with nobody to ask. The file is read in
    /// the unit it was.
    pub fn update_model_from(
        &mut self,
        id: ModelId,
        model: &Model,
        file: &ModelFile,
    ) -> Result<ModelReport, String> {
        let source = self.doc.model(id).ok_or(NO_RECORD)?;
        let to = model.redraw(source, file, source.unit_mm)?;
        self.update_model(id, &to)
    }

    /// Change the views of model `id` to `to`, which was drawn from their record as it is, in
    /// one step. Refused, nothing changes.
    pub fn update_model(&mut self, id: ModelId, to: &Redrawn) -> Result<ModelReport, String> {
        self.put_model_views(Some(id), to)
    }

    /// [`Self::update_model`], or with no `id` the first views of a model.
    pub(crate) fn put_model_views(
        &mut self,
        id: Option<ModelId>,
        to: &Redrawn,
    ) -> Result<ModelReport, String> {
        let source = match id {
            Some(id) => self.doc.model(id).ok_or(NO_RECORD)?.clone(),
            None => to.source.clone(),
        };
        if source.views.len() != to.views.len() {
            return Err(NO_RECORD.into());
        }
        let before = self.doc.clone();
        let broken = self.broken_links().len();
        self.doc.begin();
        let mut work = Work::new(&self.doc, &source, to);
        let changed = work.change(&mut self.doc);
        let pinned = match changed.and_then(|record| {
            let pinned = work.settle_relations(&mut self.doc, &before, &record);
            match id {
                Some(id) => self.doc.set_model(id, record)?,
                None => drop(self.doc.add_model(record)?),
            }
            Ok(pinned)
        }) {
            Ok(pinned) => pinned,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(format!("the drawing can't take the new views: {e}"));
            }
        };
        // (What is related to the model goes to it, not the model to that.)
        self.doc.set_constants(pinned);
        let done = self.commit_import(LABEL);
        self.doc.set_constants([]);
        // (What the drawing leaves free was worked out with the model fixed.)
        self.sync();
        if !done {
            let why = self.out.notice.take();
            return Err(why.unwrap_or_else(|| "the drawing's relations can't be met".into()));
        }
        let mut report = work.report;
        report.notes.extend(to.notes.iter().cloned());
        let told = Told {
            before: &before,
            after: &self.doc,
            source: &source,
            relations: work.relations,
            unhatched: work.unhatched,
        };
        told.tell(&mut report);
        let broken = self.broken_links().len().saturating_sub(broken);
        if broken > 0 {
            report.lost.push(format!(
                "{} of linked views, whose source is gone",
                counted(broken, "guide")
            ));
        }
        Ok(report)
    }
}

const NO_RECORD: &str = "the drawing has no record of where these views came from";

fn counted(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

/// What a view of the record is called: at a mark, as the mark is (or the view there was of it).
fn label(doc: &Document, v: &ModelView) -> String {
    let Some(cut) = &v.mark else {
        return Side::named(&v.side).map_or("", Side::label).to_owned();
    };
    let own = cut.mark.and_then(|m| doc.annotation(m));
    match (own, v.view.and_then(|w| doc.view(w))) {
        (Some(a), _) => mark_name(a, cut.arm as usize),
        (None, Some(view)) => view.name.clone(),
        (None, None) => "mark\u{2019}s".to_owned(),
    }
}

/// What a curve of the drawing is to its model's new views.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    /// It was deleted, and stays so.
    Deleted,
    /// The model hasn't changed there: it stays as it is, whether or not it was changed by hand.
    Stays {
        edited: bool,
    },
    Changes {
        edited: bool,
    },
    Goes {
        edited: bool,
    },
}

struct Work<'a> {
    source: &'a ModelSource,
    to: &'a Redrawn,
    /// The curves that are some model's.
    own: HashSet<EntityId>,
    /// Points of what is on a locked layer and isn't a model's: they don't move.
    held: BTreeSet<EntityId>,
    /// The layer the lines of each ink are on.
    layers: BTreeMap<ModelInk, LayerId>,
    /// How many relations of the model with itself it no longer met.
    relations: usize,
    /// The hatches of pieces the sections no longer cut.
    unhatched: BTreeSet<FillId>,
    report: ModelReport,
}

impl<'a> Work<'a> {
    fn new(doc: &Document, source: &'a ModelSource, to: &'a Redrawn) -> Self {
        let records = doc.models().flat_map(|(_, m)| m.curves());
        let own: HashSet<EntityId> = records.filter_map(|c| c.id).collect();
        let locked = |layer: LayerId| doc.layer(layer).is_some_and(|l| l.locked);
        let held = doc
            .iter()
            .filter(|(id, e)| !own.contains(id) && !e.kind.is_point() && locked(e.layer))
            .flat_map(|(_, e)| e.kind.points())
            .collect();
        // (Where most of them are: a layer may have been renamed, or the lines put on others.)
        let mut on: BTreeMap<ModelInk, BTreeMap<LayerId, usize>> = BTreeMap::new();
        for c in source.curves() {
            if let Some(e) = c.id.and_then(|id| doc.get(id)) {
                *on.entry(c.ink).or_default().entry(e.layer).or_default() += 1;
            }
        }
        let layers = on.into_iter().filter_map(|(ink, on)| {
            let most = on
                .into_iter()
                .max_by_key(|(id, n)| (*n, std::cmp::Reverse(*id)));
            Some((ink, most?.0))
        });
        Self {
            source,
            to,
            own,
            held,
            layers: layers.collect(),
            relations: 0,
            unhatched: BTreeSet::new(),
            report: ModelReport::default(),
        }
    }

    fn layer(&mut self, doc: &mut Document, ink: ModelInk) -> LayerId {
        let make = || layer_named(doc, ink_layer(ink));
        *self.layers.entry(ink).or_insert_with(make)
    }

    /// Change every view, and give the record as it now is.
    fn change(&mut self, doc: &mut Document) -> Result<ModelSource, DocumentError> {
        let (source, to) = (self.source, self.to);
        let mut record = to.source.clone();
        let mut grew: Vec<(usize, Bounds, Bounds)> = Vec::new();
        let mut gone: Vec<EntityId> = Vec::new();
        for (was, new) in source.views.iter().zip(&to.views) {
            // (A view that was all deleted is no more: it is let go of.)
            let mut ids = was.curves.iter().filter_map(|c| c.id);
            if !ids.any(|id| doc.contains(id)) {
                continue;
            }
            let how = match &new.now {
                Ok(now) => offset(doc, was, to.near).map(|by| (now, by)),
                Err(e) => Err(e.clone()),
            };
            let (now, by) = match how {
                Ok(how) => how,
                Err(why) => {
                    // (Drawn, but not put here: not asked for again either.)
                    let cut = new.now.as_ref().ok().and_then(|now| now.view.mark.clone());
                    record.undrawn.extend(cut);
                    // (One said to stay before has no more to say.)
                    if !why.is_empty() {
                        let of = label(doc, was);
                        self.report
                            .notes
                            .push(format!("The {of} view stays as it is: {why}"));
                    }
                    record.views.push(new.stays.clone());
                    continue;
                }
            };
            let mut view = self.change_view(doc, was, now, was.at + by, &mut gone)?;
            if view.view.is_none_or(|w| doc.view(w).is_none()) {
                view_at_mark(doc, &mut view)?;
            }
            let at = |b: Bounds| Bounds {
                min: b.min + view.at,
                max: b.max + view.at,
            };
            grew.push((record.views.len(), at(was.bounds), at(view.bounds)));
            record.views.push(view);
        }
        for now in &to.new {
            let none = ModelView {
                curves: Vec::new(),
                hatches: Vec::new(),
                ..now.view.clone()
            };
            let mut view = self.change_view(doc, &none, now, now.view.at, &mut gone)?;
            view_at_mark(doc, &mut view)?;
            // (What a camera sees has a view too; what goes over the plan is in the plan.)
            if view.mark.is_none() && !record.camera.is_empty() && !record.in_place {
                view_of_camera(doc, &mut view, &record.camera);
            }
            record.views.push(view);
        }
        doc.delete(gone);
        self.note_overlaps(doc, &record, &grew);
        self.note_locked(doc, &record);
        Ok(record)
    }

    /// Change one view, whose middle is at `at` in the drawing, and give its record. What is no
    /// longer in it goes to `gone`.
    fn change_view(
        &mut self,
        doc: &mut Document,
        was: &ModelView,
        now: &ViewNow,
        at: DVec2,
        gone: &mut Vec<EntityId>,
    ) -> Result<ModelView, DocumentError> {
        let near = self.to.near;
        let fates = fates(doc, was, now, at, near);
        let old_points: BTreeSet<EntityId> = fates
            .iter()
            .zip(&was.curves)
            .filter(|(f, _)| matches!(f, Fate::Goes { .. } | Fate::Changes { .. }))
            .filter_map(|(_, c)| doc.get(c.id?))
            .flat_map(|e| e.kind.points())
            .collect();
        let mut points = self.points(doc, was, now, &fates, at);
        // The new curves that are in the drawing already, and its ids for all of them.
        let mut ids: Vec<Option<EntityId>> = vec![None; now.view.curves.len()];
        let mut deleted: Vec<bool> = vec![false; now.view.curves.len()];
        for ((fate, c), j) in fates.iter().zip(&was.curves).zip(&now.of) {
            let Some(j) = *j else {
                if let (Fate::Goes { edited }, Some(id)) = (fate, c.id) {
                    self.report.gone += 1;
                    if *edited {
                        self.note_edit(doc, was, (id, c, None), at);
                    }
                    gone.push(id);
                }
                continue;
            };
            let Some(id) = c.id else {
                deleted[j] = true;
                continue;
            };
            ids[j] = Some(id);
            let new = &now.view.curves[j];
            match fate {
                Fate::Deleted => deleted[j] = true,
                Fate::Goes { .. } => {}
                Fate::Stays { edited } => {
                    self.report.same += 1;
                    // (It may have shared a corner with one that has moved, and is to stay.)
                    if !edited && points.loose.contains(&id) {
                        points.reshape(doc, id, new, now)?;
                    }
                }
                Fate::Changes { edited } => {
                    self.report.changed += 1;
                    if *edited {
                        self.note_edit(doc, was, (id, c, Some(new)), at);
                    }
                    points.reshape(doc, id, new, now)?;
                    if new.ink != c.ink && doc.get(id).map(|e| e.layer) == self.on(c.ink) {
                        let layer = self.layer(doc, new.ink);
                        doc.set_entity_layer(id, layer)?;
                    }
                }
            }
        }
        for (j, new) in now.view.curves.iter().enumerate() {
            if ids[j].is_some() || deleted[j] {
                continue;
            }
            if let Some(id) = points.draw(doc, new, now)? {
                self.report.added += 1;
                let layer = self.layer(doc, new.ink);
                doc.set_entity_layer(id, layer)?;
                ids[j] = Some(id);
            }
        }
        // Corners nothing ends at now. (One that something else ends at stays where it is.)
        let used = doc.referenced_points();
        let bare = |p: &EntityId| doc.contains(*p) && !used.contains(p);
        gone.extend(old_points.into_iter().filter(bare));
        let hatches = self.change_hatches(doc, was, now, &ids, at);
        self.fit_crop(doc, was, &now.view);
        let mut view = now.view.clone();
        view.at = at;
        view.view = was.view;
        for (c, id) in view.curves.iter_mut().zip(ids) {
            c.id = id;
        }
        view.hatches = hatches;
        Ok(view)
    }

    fn on(&self, ink: ModelInk) -> Option<LayerId> {
        self.layers.get(&ink).copied()
    }

    /// Say that a curve changed by hand isn't what it was made: it is what the model now has
    /// there, or gone. With the pieces it was cut into, which are nothing's now.
    fn note_edit(
        &mut self,
        doc: &Document,
        was: &ModelView,
        (id, c, new): (EntityId, &ModelCurve, Option<&ModelCurve>),
        at: DVec2,
    ) {
        let (kind, near) = (curve_kind(&c.shape), self.to.near);
        let what = match new {
            Some(_) => "is as the model has it",
            None => "is gone",
        };
        let mut said = format!(
            "A {kind} changed by hand in the {} view {what}",
            label(doc, was)
        );
        let layer = doc.get(id).map(|e| e.layer);
        // (A piece's end may have gone with the corner it is at: it is along what it is now.)
        let along = [Some(c), new].into_iter().flatten();
        let along: Vec<Shape> = along.map(|c| shifted(&c.shape, at)).collect();
        let others = doc.iter().filter(|(other, e)| {
            !self.own.contains(other) && Some(e.layer) == layer && !e.kind.is_point()
        });
        let left = others.filter(|(other, _)| {
            let piece = doc.shape(*other);
            piece.is_some_and(|p| along.iter().any(|whole| is_along(&p, whole, near)))
        });
        let left = left.count();
        if left > 0 {
            let left = counted(left, "piece");
            said.push_str(&format!(". {left} of it that you cut off stays"));
        }
        self.report.overwritten.push(said);
    }

    // ----- Corners ---------------------------------------------------------------------------

    /// Which of the drawing's points each corner of the new view is, those that moved moved.
    fn points(
        &mut self,
        doc: &mut Document,
        was: &ModelView,
        now: &ViewNow,
        fates: &[Fate],
        at: DVec2,
    ) -> Points {
        let near = self.to.near;
        // How often each point of a curve is a corner of what that curve is now, and whether the
        // curve changed.
        let mut votes: BTreeMap<(EntityId, EntityId), (usize, bool)> = BTreeMap::new();
        let mut still: Vec<(EntityId, EntityId, EntityId)> = Vec::new();
        for ((fate, c), j) in fates.iter().zip(&was.curves).zip(&now.of) {
            let moves = match fate {
                Fate::Stays { edited: false } => false,
                Fate::Changes { .. } => true,
                _ => continue,
            };
            let (Some(id), Some(j)) = (c.id, *j) else {
                continue;
            };
            for (p, q) in corners(doc, id, &now.view.curves[j], now) {
                let there = now.doc.point(q).unwrap_or(DVec2::NAN) + at;
                let here = doc.point(p).unwrap_or(DVec2::NAN);
                // (Which end of an ellipse's axis its handle is at says nothing.)
                if moves || here.distance(there) <= near {
                    let vote = votes.entry((p, q)).or_default();
                    vote.0 += 1;
                    vote.1 |= moves;
                    if !moves {
                        still.push((id, p, q));
                    }
                }
            }
        }
        // One corner to each point: that which is where it was before any other.
        let mut best: Vec<_> = votes
            .into_iter()
            .map(|((p, q), (n, moves))| {
                let there = now.doc.point(q).unwrap_or(DVec2::NAN) + at;
                let off = doc.point(p).unwrap_or(DVec2::NAN).distance(there);
                (off > near, std::cmp::Reverse(n), off, p, q, there, moves)
            })
            .collect();
        best.sort_by(|a, b| {
            let first = (a.0, a.1).cmp(&(b.0, b.1));
            first
                .then(a.2.total_cmp(&b.2))
                .then((a.3, a.4).cmp(&(b.3, b.4)))
        });
        let mut of: HashMap<EntityId, EntityId> = HashMap::new();
        let mut taken: HashSet<EntityId> = HashSet::new();
        let mut held_back = 0;
        for (far, _, _, p, q, there, moves) in best {
            if taken.contains(&p) || of.contains_key(&q) {
                continue;
            }
            // What is on a locked layer isn't dragged along: it keeps the point, and the model
            // gets one of its own.
            if far && self.held.contains(&p) {
                taken.insert(p);
                held_back += 1;
                continue;
            }
            taken.insert(p);
            of.insert(q, p);
            if moves && doc.point(p) != Ok(there) {
                let _ = doc.set_point(p, there);
            }
        }
        let loose = still.into_iter().filter(|(_, p, q)| of.get(q) != Some(p));
        let loose = loose.map(|(id, ..)| id).collect();
        if held_back > 0 {
            self.report.notes.push(format!(
                "Lines on a locked layer that end at {} of the {} view stay where they are, no \
                 longer joined to it",
                counted(held_back, "corner"),
                label(doc, was)
            ));
        }
        Points { of, at, loose }
    }

    // ----- Hatches ---------------------------------------------------------------------------

    /// The hatches of what a section cuts: each on the piece that has most of its outline.
    fn change_hatches(
        &mut self,
        doc: &mut Document,
        was: &ModelView,
        now: &ViewNow,
        ids: &[Option<EntityId>],
        at: DVec2,
    ) -> Vec<ModelHatch> {
        let edge = |h: &ModelHatch| -> BTreeSet<u32> {
            let of = h.boundary.iter().filter_map(|k| *now.of.get(*k as usize)?);
            of.map(|j| j as u32).collect()
        };
        let mut pairs = Vec::new();
        for (i, h) in was.hatches.iter().enumerate() {
            let edge = edge(h);
            for (j, new) in now.view.hatches.iter().enumerate() {
                let shared = new.boundary.iter().filter(|k| edge.contains(k)).count();
                if shared > 0 {
                    pairs.push((std::cmp::Reverse(shared), i, j));
                }
            }
        }
        pairs.sort_unstable();
        let mut of: BTreeMap<usize, usize> = BTreeMap::new();
        let mut kept: BTreeSet<usize> = BTreeSet::new();
        for (_, i, j) in pairs {
            if !of.contains_key(&j) && kept.insert(i) {
                of.insert(j, i);
            }
        }
        for (i, h) in was.hatches.iter().enumerate() {
            if let Some(id) = h.fill.filter(|_| !kept.contains(&i)) {
                doc.remove_fill(id);
                self.unhatched.insert(id);
            }
        }
        let new = now.view.hatches.iter().enumerate();
        new.map(|(j, h)| {
            let drawn = h.fill.and_then(|f| now.doc.fill(f));
            let edge = h.boundary.iter().filter_map(|k| *ids.get(*k as usize)?);
            let edge: Vec<EntityId> = edge.filter(|e| doc.contains(*e)).collect();
            let fill = match (of.get(&j).map(|i| was.hatches[*i].fill), drawn) {
                // (One that was deleted stays so.)
                (Some(id), Some(drawn)) => {
                    if let Some(id) = id {
                        refit(doc, id, edge, drawn.seed + at);
                    }
                    id
                }
                (None, Some(drawn)) if !edge.is_empty() => {
                    let on = was.hatches.iter().find_map(|h| doc.fill(h.fill?));
                    let layer = on.map(|f| f.layer);
                    let layer = layer.unwrap_or_else(|| layer_named(doc, HATCH_LAYER));
                    let id = doc.add_fill(Fill::new(edge, drawn.seed + at, drawn.kind.clone()));
                    if let Some(mut fill) = doc.fill(id).cloned() {
                        fill.layer = layer;
                        doc.set_fill(id, fill);
                    }
                    Some(id)
                }
                _ => None,
            };
            ModelHatch {
                fill,
                boundary: h.boundary.clone(),
            }
        })
        .collect()
    }

    // ----- The view on its sheets ------------------------------------------------------------

    /// Move each side of a view's crop by as much as that side of what it shows moved. On the
    /// sheets nothing moves: the frame only shows more, or less.
    fn fit_crop(&mut self, doc: &mut Document, was: &ModelView, now: &ModelView) {
        let (lo, hi) = (
            now.bounds.min - was.bounds.min,
            now.bounds.max - was.bounds.max,
        );
        if lo.abs().max(hi.abs()).max_element() <= self.to.near {
            return;
        }
        let Some((id, mut view)) = was.view.and_then(|id| Some((id, doc.view(id)?.clone()))) else {
            return;
        };
        let crop = view.crop();
        let (min, max) = (crop.min + lo, crop.max + hi);
        if !(max - min).cmpgt(DVec2::ZERO).all() {
            return;
        }
        let by = min.midpoint(max) - view.center;
        let scale = view.scale;
        view.center += by;
        view.size = max - min;
        doc.set_view(id, view);
        let sheets: Vec<_> = doc.sheets().map(|(id, s)| (id, s.clone())).collect();
        for (sheet, mut s) in sheets {
            let mut moved = false;
            // (One with a crop of its own shows what it showed.)
            let ports = s.viewports.iter_mut();
            for port in ports.filter(|p| p.view == id && p.framing.is_none()) {
                port.at += port.turn.apply(by) / scale;
                moved = true;
            }
            if moved {
                doc.set_sheet(sheet, s);
            }
        }
    }

    // ----- What to say -----------------------------------------------------------------------

    /// Views that have grown into each other. (They are left where they are: they may have been
    /// put there.)
    fn note_overlaps(
        &mut self,
        doc: &Document,
        record: &ModelSource,
        grew: &[(usize, Bounds, Bounds)],
    ) {
        let over = |a: &Bounds, b: &Bounds| a.min.cmplt(b.max).all() && b.min.cmplt(a.max).all();
        for (n, (i, was, is)) in grew.iter().enumerate() {
            for (j, was_too, is_too) in &grew[n + 1..] {
                if over(is, is_too) && !over(was, was_too) {
                    self.report.notes.push(format!(
                        "The {} view has grown into the {} view: move one of them",
                        label(doc, &record.views[*i]),
                        label(doc, &record.views[*j])
                    ));
                }
            }
        }
    }

    /// The model's own lines are changed on a locked layer too, but not without saying so.
    fn note_locked(&mut self, doc: &Document, record: &ModelSource) {
        if self.report.changed + self.report.added + self.report.gone == 0 {
            return;
        }
        let on: BTreeSet<LayerId> = record
            .curves()
            .filter_map(|c| Some(doc.get(c.id?)?.layer))
            .collect();
        for layer in on.iter().filter_map(|l| doc.layer(*l)) {
            if layer.locked {
                self.report.notes.push(format!(
                    "The layer {} is locked. The model\u{2019}s own lines on it change all the same",
                    layer.name
                ));
            }
        }
    }

    // ----- Relations -------------------------------------------------------------------------

    /// Let go of the relations that only tie the model to itself and that it no longer meets: a
    /// dimension measures it from now on, and another relation goes. A dimension that is off by no
    /// more than a file's rounding stays, and is what it measures. Returns the model's curves,
    /// which the rest is solved round.
    fn settle_relations(
        &mut self,
        doc: &mut Document,
        before: &Document,
        record: &ModelSource,
    ) -> Vec<EntityId> {
        let curves: Vec<EntityId> = record
            .curves()
            .filter_map(|c| c.id)
            .filter(|id| doc.contains(*id))
            .collect();
        if doc.constraint_count() == 0 {
            return Vec::new();
        }
        let mut model: BTreeSet<EntityId> = curves.iter().copied().collect();
        model.extend(doc.defining_points(curves.iter().copied()));
        let mut fixed: BTreeSet<EntityId> = doc.locked_entities();
        fixed.extend(&model);
        // (By their points, whoever drew them: a line between two corners of the model is as
        // set as they are.)
        let set = |e: EntityId| {
            fixed.contains(&e)
                || doc.get(e).is_some_and(|e| {
                    !matches!(e.kind, EntityKind::Point(_) | EntityKind::Circle { .. })
                        && e.kind.points().all(|p| fixed.contains(&p))
                })
        };
        let mut own: Vec<(ConstraintId, Constraint)> = doc
            .constraints()
            .filter(|(id, c)| !doc.is_driven(*id) && c.entities().all(set))
            .map(|(id, c)| (id, *c))
            .collect();
        own.sort_by_key(|(id, _)| *id);
        if !own.is_empty() {
            let far = drift_solver::unmet(doc, MET);
            // (By the bar the commit has for what is fixed, which nothing can be moved to meet.)
            doc.set_constants(curves.iter().copied());
            let refused = |doc: &Document| -> HashSet<ConstraintId> {
                let refused = drift_solver::analyze(doc).conflicts.into_iter();
                let of_it = |c: &Constraint| c.entities().any(|e| model.contains(&e));
                refused
                    .filter(|id| doc.constraint(*id).is_some_and(of_it))
                    .collect()
            };
            let mut unmet = refused(doc);
            let mut off = false;
            for (id, c) in own.iter().filter(|(id, _)| unmet.contains(id)) {
                // (One by a formula is what that says.)
                if !far.contains(id)
                    && c.is_dimension()
                    && doc.expression(*id).is_none()
                    && let Some(is) = drift_solver::measure(doc, c)
                {
                    off |= doc.set_constraint(*id, c.with_value(is)).is_ok();
                }
            }
            if off {
                unmet = refused(doc);
            }
            doc.set_constants([]);
            own.retain(|(id, _)| far.contains(id) || unmet.contains(id));
        }
        let mut dropped: BTreeMap<&str, usize> = BTreeMap::new();
        for (id, c) in own {
            if c.is_dimension() {
                doc.set_expression(id, None);
                if doc.set_driven(id, true).is_ok() {
                    let said = said(doc, &c, c.value());
                    let place = place(self.source, doc, c.entities());
                    self.report.released.push(format!("{said}{place}"));
                    continue;
                }
            }
            doc.remove_constraint(id);
            *dropped.entry(relation(&c)).or_default() += 1;
            self.relations += 1;
        }
        carry_along(doc, before, &fixed);
        for (what, n) in dropped {
            let what = match n {
                1 => format!("A relation the model no longer has: {what}"),
                _ => format!("{n} relations the model no longer has: {what}"),
            };
            self.report.lost.push(what);
        }
        curves
    }
}

/// Move what is related to the model as the model there moved, before that is solved: a line
/// held 30 off an edge that jumps past it would else be 30 off its other side.
fn carry_along(doc: &mut Document, before: &Document, fixed: &BTreeSet<EntityId>) {
    let relations: Vec<Constraint> = doc
        .constraints()
        .filter(|(id, _)| !doc.is_driven(*id))
        .map(|(_, c)| *c)
        .collect();
    // The points of a curve, or a point, that aren't the model's.
    let loose = |e: EntityId| -> Vec<EntityId> {
        let points = doc.defining_points([e]).into_iter();
        points.filter(|p| !fixed.contains(p)).collect()
    };
    let tied = |c: &Constraint| c.entities().any(|e| fixed.contains(&e));
    // What goes together: points of one curve, and of what relations of it say.
    let mut one_with: BTreeMap<EntityId, EntityId> = BTreeMap::new();
    fn first(one_with: &BTreeMap<EntityId, EntityId>, mut p: EntityId) -> EntityId {
        while let Some(q) = one_with.get(&p).filter(|q| **q != p) {
            p = *q;
        }
        p
    }
    let mut join = |points: &[EntityId]| {
        for p in points {
            one_with.entry(*p).or_insert(*p);
            let (a, b) = (first(&one_with, points[0]), first(&one_with, *p));
            one_with.insert(a.max(b), a.min(b));
        }
    };
    let mut starts: Vec<EntityId> = Vec::new();
    for c in &relations {
        let points: Vec<EntityId> = c.entities().flat_map(loose).collect();
        join(&points);
        if tied(c) {
            starts.extend(&points);
        }
    }
    if starts.is_empty() {
        return;
    }
    for (id, e) in doc.iter() {
        if !e.kind.is_point() && !fixed.contains(&id) {
            join(&loose(id));
        }
    }
    // How each lot is to go: what every relation asks of it, evened out.
    let mut ways: BTreeMap<EntityId, (DVec2, DVec2, f64)> = BTreeMap::new();
    for c in relations.iter().filter(|c| tied(c)) {
        let Some(own) = c.entities().flat_map(loose).next() else {
            continue;
        };
        let (own, axes) = (first(&one_with, own), asked(c));
        for e in c.entities().filter(|e| fixed.contains(e)) {
            let Some((by, along)) = went(before, doc, e) else {
                continue;
            };
            for axis in axes {
                // (A line says nothing of where along it anything is.)
                let axis = along.map_or(*axis, |l| (*axis - l * l.dot(*axis)).normalize_or_zero());
                let (diagonal, to, cross) = ways.entry(own).or_default();
                *diagonal += axis * axis;
                *cross += axis.x * axis.y;
                *to += axis * axis.dot(by);
            }
        }
    }
    for (lot, (diagonal, to, cross)) in ways {
        let size = diagonal.x * diagonal.y - cross * cross;
        let by = if size > 1e-9 {
            DVec2::new(
                diagonal.y * to.x - cross * to.y,
                diagonal.x * to.y - cross * to.x,
            ) / size
        } else {
            // (All one way.)
            to / (diagonal.x + diagonal.y).max(1e-9)
        };
        if by.length() < 1e-9 || !by.is_finite() {
            continue;
        }
        let of_it = one_with.keys().copied();
        for p in of_it.filter(|p| first(&one_with, *p) == lot) {
            if let Ok(at) = doc.point(p) {
                let _ = doc.set_point(p, at + by);
            }
        }
    }
}

/// Which ways a relation says anything of where things are.
fn asked(c: &Constraint) -> &'static [DVec2] {
    match c {
        Constraint::Parallel { .. }
        | Constraint::Perpendicular { .. }
        | Constraint::Equal { .. }
        | Constraint::Angle { .. }
        | Constraint::EqualDistance { .. }
        | Constraint::Horizontal { .. }
        | Constraint::Vertical { .. } => &[],
        Constraint::HorizontalDistance { .. } | Constraint::VerticalPoints { .. } => &[DVec2::X],
        Constraint::VerticalDistance { .. } | Constraint::HorizontalPoints { .. } => &[DVec2::Y],
        _ => &[DVec2::X, DVec2::Y],
    }
}

/// How far a point or a curve of the model went, and which way it runs if it is a line.
fn went(before: &Document, now: &Document, e: EntityId) -> Option<(DVec2, Option<DVec2>)> {
    let (was, is) = (before.shape(e)?, now.shape(e)?);
    let middle = |s: &Shape| match *s {
        Shape::Point(p) => p,
        Shape::Line { a, b } => a.midpoint(b),
        Shape::Circle { center, .. }
        | Shape::Arc { center, .. }
        | Shape::Ellipse { center, .. } => center,
        Shape::Bezier { p } => p[0].midpoint(p[3]),
    };
    let along = match is {
        Shape::Line { a, b } => (b - a).try_normalize(),
        _ => None,
    };
    Some((middle(&is) - middle(&was), along))
}

/// A relation's name, in words.
fn relation(c: &Constraint) -> &'static str {
    match c {
        Constraint::Coincident { .. } => "coincident",
        Constraint::Horizontal { .. } | Constraint::HorizontalPoints { .. } => "horizontal",
        Constraint::Vertical { .. } | Constraint::VerticalPoints { .. } => "vertical",
        Constraint::Parallel { .. } => "parallel",
        Constraint::Perpendicular { .. } => "perpendicular",
        Constraint::Equal { .. } => "equal",
        Constraint::Tangent { .. } => "tangent",
        Constraint::Concentric { .. } => "concentric",
        Constraint::Collinear { .. } => "collinear",
        Constraint::Symmetric { .. } => "symmetric",
        Constraint::Midpoint { .. } | Constraint::MidpointOf { .. } => "midpoint",
        Constraint::Fix { .. } | Constraint::FixX { .. } | Constraint::FixY { .. } => "fixed",
        _ => "held",
    }
}

/// Which of the drawing's points the new view's corners are.
struct Points {
    /// By the corner's id in the view's own drawing.
    of: HashMap<EntityId, EntityId>,
    /// Where the view is.
    at: DVec2,
    /// The curves that are where they were, but one of whose points is another corner now.
    loose: HashSet<EntityId>,
}

impl Points {
    /// The drawing's point for a corner, made if it is a new one.
    fn corner(
        &mut self,
        doc: &mut Document,
        now: &ViewNow,
        q: EntityId,
    ) -> Result<EntityId, DocumentError> {
        if let Some(p) = self.of.get(&q) {
            return Ok(*p);
        }
        let p = doc.add_point(now.doc.point(q)? + self.at);
        self.of.insert(q, p);
        Ok(p)
    }

    /// What a curve of the view's own drawing is in this one.
    fn kind(
        &mut self,
        doc: &mut Document,
        new: &ModelCurve,
        now: &ViewNow,
    ) -> Result<Option<EntityKind>, DocumentError> {
        let Some(e) = new.id.and_then(|id| now.doc.get(id)) else {
            return Ok(None);
        };
        let mut p = |q: EntityId| self.corner(doc, now, q);
        Ok(Some(match e.kind {
            EntityKind::Point(_) => return Ok(None),
            EntityKind::Line { a, b } => EntityKind::Line { a: p(a)?, b: p(b)? },
            EntityKind::Circle { center, radius } => EntityKind::Circle {
                center: p(center)?,
                radius,
            },
            EntityKind::Arc { center, start, end } => EntityKind::Arc {
                center: p(center)?,
                start: p(start)?,
                end: p(end)?,
            },
            EntityKind::Ellipse {
                center,
                major,
                minor,
            } => EntityKind::Ellipse {
                center: p(center)?,
                major: p(major)?,
                minor: p(minor)?,
            },
            EntityKind::Bezier { a, c1, c2, b } => EntityKind::Bezier {
                a: p(a)?,
                c1: p(c1)?,
                c2: p(c2)?,
                b: p(b)?,
            },
            EntityKind::EllipseArc {
                center,
                major,
                minor,
                start,
                end,
            } => EntityKind::EllipseArc {
                center: p(center)?,
                major: p(major)?,
                minor: p(minor)?,
                start: p(start)?,
                end: p(end)?,
            },
        }))
    }

    /// Make curve `id` what `new` is, running the way it ran.
    fn reshape(
        &mut self,
        doc: &mut Document,
        id: EntityId,
        new: &ModelCurve,
        now: &ViewNow,
    ) -> Result<(), DocumentError> {
        let back = is_turned(doc, id, new, now);
        let kind = match self.kind(doc, new, now)? {
            Some(EntityKind::Line { a, b }) if back => EntityKind::Line { a: b, b: a },
            Some(EntityKind::Bezier { a, c1, c2, b }) if back => EntityKind::Bezier {
                a: b,
                c1: c2,
                c2: c1,
                b: a,
            },
            Some(kind) => kind,
            None => return Ok(()),
        };
        doc.set_entity_kind_exact(id, kind)
    }

    /// Draw a curve there was none of.
    fn draw(
        &mut self,
        doc: &mut Document,
        new: &ModelCurve,
        now: &ViewNow,
    ) -> Result<Option<EntityId>, DocumentError> {
        Ok(Some(match self.kind(doc, new, now)? {
            None | Some(EntityKind::Point(_)) => return Ok(None),
            Some(EntityKind::Line { a, b }) => doc.add_line(a, b)?,
            Some(EntityKind::Circle { center, radius }) => doc.add_circle(center, radius)?,
            Some(EntityKind::Arc { center, start, end }) => {
                doc.add_arc_exact(center, start, end)?
            }
            Some(EntityKind::Ellipse {
                center,
                major,
                minor,
            }) => doc.add_ellipse(center, major, minor)?,
            Some(EntityKind::Bezier { a, c1, c2, b }) => doc.add_bezier(a, c1, c2, b)?,
            Some(EntityKind::EllipseArc {
                center,
                major,
                minor,
                start,
                end,
            }) => doc.add_ellipse_arc(center, major, minor, start, end)?,
        }))
    }
}

/// Whether curve `id` runs the other way from what it is now.
fn is_turned(doc: &Document, id: EntityId, new: &ModelCurve, now: &ViewNow) -> bool {
    let is = new.id.and_then(|n| now.doc.shape(n));
    doc.shape(id).zip(is).is_some_and(|(a, b)| turned(&a, &b))
}

/// The points of curve `id`, each with the corner of what it is now that is the same end of it.
fn corners(
    doc: &Document,
    id: EntityId,
    new: &ModelCurve,
    now: &ViewNow,
) -> Vec<(EntityId, EntityId)> {
    let (Some(a), Some(b)) = (doc.get(id), new.id.and_then(|n| now.doc.get(n))) else {
        return Vec::new();
    };
    let mut of: Vec<EntityId> = a.kind.points().collect();
    let to: Vec<EntityId> = b.kind.points().collect();
    use EntityKind::{Arc, Bezier, Circle, Ellipse, EllipseArc, Line};
    match (a.kind, b.kind) {
        (Line { .. }, Line { .. }) | (Bezier { .. }, Bezier { .. }) => {
            if is_turned(doc, id, new, now) {
                of.reverse();
            }
        }
        (Arc { .. }, Arc { .. }) | (EllipseArc { .. }, EllipseArc { .. }) => {}
        // (Whole now, or whole before: they share their middle, and an ellipse its axes.)
        (Circle { .. } | Arc { .. }, Circle { .. } | Arc { .. }) => of.truncate(1),
        (Ellipse { .. } | EllipseArc { .. }, Ellipse { .. } | EllipseArc { .. }) => of.truncate(3),
        _ => return Vec::new(),
    }
    of.into_iter().zip(to).collect()
}

/// What becomes of each curve of a view whose middle is at `at`.
fn fates(doc: &Document, was: &ModelView, now: &ViewNow, at: DVec2, near: f64) -> Vec<Fate> {
    let all = was.curves.iter().zip(&now.of);
    all.map(|(c, j)| {
        let Some(shape) = c.id.and_then(|id| doc.shape(id)) else {
            return Fate::Deleted;
        };
        let edited = !same_curve(&shifted(&c.shape, at), &shape, near);
        let Some(new) = j.map(|j| &now.view.curves[j]) else {
            return Fate::Goes { edited };
        };
        if same_curve(&c.shape, &new.shape, near) && c.ink == new.ink {
            Fate::Stays { edited }
        } else {
            Fate::Changes { edited }
        }
    })
    .collect()
}

/// How far a view was moved in the drawing since its record was made.
fn offset(doc: &Document, was: &ModelView, near: f64) -> Result<DVec2, String> {
    let there: Vec<(Shape, Shape)> = was
        .curves
        .iter()
        .filter_map(|c| Some((shifted(&c.shape, was.at), doc.shape(c.id?)?)))
        .collect();
    let mut by: Vec<DVec2> = there
        .iter()
        .map(|(a, b)| b.bounds().center() - a.bounds().center())
        .collect();
    if by.is_empty() {
        return Ok(DVec2::ZERO);
    }
    let half = by.len() / 2;
    by.sort_by(|a, b| a.x.total_cmp(&b.x));
    let x = by[half].x;
    by.sort_by(|a, b| a.y.total_cmp(&b.y));
    let by = DVec2::new(x, by[half].y);
    let by = if by.length() <= near { DVec2::ZERO } else { by };
    let as_drawn = there
        .iter()
        .filter(|(a, b)| same_curve(&shifted(a, by), b, near))
        .count();
    if as_drawn * 2 < there.len() {
        return Err("it was turned, or most of it was changed, since it was drawn".into());
    }
    Ok(by)
}

fn curve_kind(shape: &Shape) -> &'static str {
    match shape {
        Shape::Line { .. } => "line",
        Shape::Circle { .. } => "circle",
        Shape::Arc { .. } => "arc",
        Shape::Ellipse { .. } => "ellipse",
        _ => "curve",
    }
}

/// Whether a line is all along another.
fn is_along(piece: &Shape, whole: &Shape, near: f64) -> bool {
    let (Shape::Line { a: p, b: q }, Shape::Line { a, b }) = (*piece, *whole) else {
        return false;
    };
    let way = (b - a).normalize_or_zero();
    [p, q].into_iter().all(|p| {
        let s = way.dot(p - a);
        way.perp_dot(p - a).abs() <= near && s >= -near && s <= a.distance(b) + near
    })
}

/// Put a hatch on another edge, with its pattern as it is.
fn refit(doc: &mut Document, id: FillId, edge: Vec<EntityId>, seed: DVec2) {
    let Some(mut fill) = doc.fill(id).cloned() else {
        return;
    };
    if edge.is_empty() {
        doc.remove_fill(id);
        return;
    }
    let edge = Fill::new(edge, seed, fill.kind.clone()).boundary;
    // (Drawn as a shape's fill, it goes by the shape, which has other curves now.)
    if edge != fill.boundary {
        fill.path = None;
    }
    fill.boundary = edge;
    fill.seed = seed;
    doc.set_fill(id, fill);
}

fn shifted(shape: &Shape, by: DVec2) -> Shape {
    let mut s = *shape;
    match &mut s {
        Shape::Point(p) => *p += by,
        Shape::Line { a, b } => {
            *a += by;
            *b += by;
        }
        Shape::Circle { center, .. }
        | Shape::Arc { center, .. }
        | Shape::Ellipse { center, .. } => *center += by,
        Shape::Bezier { p } => p.iter_mut().for_each(|p| *p += by),
    }
    s
}

// ----- What it did to what is on the model --------------------------------------------------------

/// What a dimension reads, in the drawing's units.
fn said(doc: &Document, c: &Constraint, value: Option<f64>) -> String {
    let Some(value) = value else {
        return "A dimension".to_owned();
    };
    let units = doc.units();
    let length = |mm: f64| {
        let said = units.format_length(mm);
        if units.length.is_metric() {
            format!("{said} {}", units.length.symbol())
        } else {
            said
        }
    };
    match c {
        Constraint::Angle { .. } | Constraint::PointAngle { .. } => units.format_angle(value),
        Constraint::Diameter { .. } => format!("\u{d8}{}", length(value)),
        Constraint::Radius { .. } => format!("R{}", length(value)),
        _ => length(value),
    }
}

/// The view some of the model's geometry is in, to say after what is on it.
fn place(source: &ModelSource, doc: &Document, of: impl Iterator<Item = EntityId>) -> String {
    let of: HashSet<EntityId> = of.collect();
    let in_view = |v: &&ModelView| {
        v.curves.iter().filter_map(|c| c.id).any(|id| {
            of.contains(&id)
                || doc
                    .get(id)
                    .is_some_and(|e| e.kind.points().any(|p| of.contains(&p)))
        })
    };
    match source.views.iter().find(in_view) {
        Some(v) => format!(" in the {} view", label(doc, v)),
        None => String::new(),
    }
}

/// The drawing before and after an update, to say what became of what is on the model.
struct Told<'a> {
    before: &'a Document,
    after: &'a Document,
    source: &'a ModelSource,
    /// The relations that went, and were said already.
    relations: usize,
    /// The hatches that went with what they were of.
    unhatched: BTreeSet<FillId>,
}

impl Told<'_> {
    fn tell(&self, report: &mut ModelReport) {
        self.dimensions(report);
        self.fills(report);
        self.notes(report);
        self.on_sheets(report);
    }

    fn read(&self, doc: &Document, c: &Constraint) -> String {
        said(doc, c, drift_solver::measure(doc, c).or(c.value()))
    }

    /// Say what a dimension reads now, if that is something else.
    fn compare(&self, was: &Constraint, is: &Constraint, place: &str, report: &mut ModelReport) {
        report.dimensions_kept += 1;
        let (a, b) = (self.read(self.before, was), self.read(self.after, is));
        if a != b {
            report.reads.push(format!("{a} \u{2192} {b}{place}"));
        }
    }

    fn place(&self, c: &Constraint) -> String {
        place(self.source, self.before, c.entities())
    }

    fn dimensions(&self, report: &mut ModelReport) {
        let (before, after) = (self.before, self.after);
        let mut relations = 0usize;
        for (id, c) in before.constraints() {
            let place = self.place(c);
            match after.constraint(id) {
                Some(now) if c.is_dimension() && !place.is_empty() => {
                    self.compare(c, now, &place, report);
                }
                Some(_) => {}
                None if c.is_dimension() => {
                    let said = self.read(before, c);
                    report.lost.push(format!("The dimension {said}{place}"));
                }
                None => relations += 1,
            }
        }
        let relations = relations.saturating_sub(self.relations);
        if relations > 0 {
            let relations = counted(relations, "relation");
            report
                .lost
                .push(format!("{relations} on lines that are gone"));
        }
        let kept: BTreeSet<_> = after.measurements().map(|(id, _)| id).collect();
        for (_, c) in before.measurements().filter(|(id, _)| !kept.contains(id)) {
            let said = self.read(before, c);
            let place = self.place(c);
            report.lost.push(format!("The measurement {said}{place}"));
        }
    }

    /// Fills whose area is no more, and hatches the drawing couldn't fit to what is cut now.
    fn fills(&self, report: &mut ModelReport) {
        for (id, f) in self.before.fills() {
            if self.after.fill(id).is_some() || self.unhatched.contains(&id) {
                continue;
            }
            let what = match f.kind {
                FillKind::Hatch(_) => "A hatch",
                _ => "A fill",
            };
            let place = place(self.source, self.before, f.boundary.iter().copied());
            report.lost.push(format!("{what}{place}"));
        }
    }

    /// The model's own notes and marks.
    fn notes(&self, report: &mut ModelReport) {
        for (id, a) in self.before.annotations() {
            let place = place(self.source, self.before, a.entities().into_iter());
            let what = match (a, self.after.annotation(id)) {
                (
                    Annotation::Note { text, leaders, .. },
                    Some(Annotation::Note { leaders: now, .. }),
                ) if now.len() < leaders.len() => leader_lost(text),
                (_, Some(_)) => continue,
                (Annotation::Note { text, .. }, None) => format!("The note {}", quoted(text)),
                (Annotation::CentreMark { .. }, None) => "A center mark".into(),
                (Annotation::Centreline { .. }, None) => "A centerline".into(),
                (Annotation::HoleCallout { .. }, None) => "A hole callout".into(),
                (Annotation::ChamferCallout { .. }, None) => "A chamfer callout".into(),
                (Annotation::Ordinate { .. }, None) => "An ordinate dimension".into(),
                (_, None) => "A mark".into(),
            };
            report.lost.push(format!("{what}{place}"));
        }
    }

    /// The sheets' own dimensions and notes.
    fn on_sheets(&self, report: &mut ModelReport) {
        for (id, sheet) in self.before.sheets() {
            let name = &sheet.name;
            for (a, was) in &sheet.annotations {
                let now = self.after.sheet_annotation(id, *a);
                match (was, now) {
                    (
                        SheetAnnotation::Dimension { measure, .. },
                        Some(SheetAnnotation::Dimension { measure: now, .. }),
                    ) => {
                        let place = self.place(measure);
                        if !place.is_empty() {
                            let place = format!("{place}, on {name}");
                            self.compare(measure, now, &place, report);
                        }
                    }
                    (SheetAnnotation::Dimension { measure, .. }, None) => {
                        let (said, place) = (self.read(self.before, measure), self.place(measure));
                        let said = format!("The dimension {said}{place}, on {name}");
                        report.lost.push(said);
                    }
                    (
                        SheetAnnotation::Note { text, leaders, .. },
                        Some(SheetAnnotation::Note { leaders: now, .. }),
                    ) if now.len() < leaders.len() || came_off(leaders, now) => {
                        report
                            .lost
                            .push(format!("{}, on {name}", leader_lost(text)));
                    }
                    (SheetAnnotation::Note { text, .. }, None) => {
                        report
                            .lost
                            .push(format!("The note {}, on {name}", quoted(text)));
                    }
                    (_, None) => report.lost.push(format!("A symbol or table on {name}")),
                    _ => {}
                }
            }
        }
    }
}

/// Whether a leader that pointed at something of the model points at nothing now.
fn came_off(was: &[drift_core::SheetLeader], now: &[drift_core::SheetLeader]) -> bool {
    let tied = |l: &drift_core::SheetLeader| !matches!(l.leader.to, Anchor::Free(_));
    was.iter().zip(now).any(|(a, b)| tied(a) && !tied(b))
}

fn leader_lost(text: &str) -> String {
    format!("What the note {} pointed at", quoted(text))
}

/// The start of a note, to tell it by.
fn quoted(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    let short: String = line.chars().take(40).collect();
    let more = if short.len() < line.len() || text.lines().count() > 1 {
        "\u{2026}"
    } else {
        ""
    };
    format!("\u{201c}{short}{more}\u{201d}")
}
