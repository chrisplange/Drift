//! A chain of dimensions worked on as one. Dimensions that line up are drawn as one chain
//! (see [`crate::dim_merge`]) and stay each its own: nothing keeps the chain. What a chain
//! is here is found when it is asked for: the dimensions drawn as one that meet end to end
//! (on a sheet, through one viewport).
//!
//! - Select dimension chain: every dimension drawn in one chain with the picked one.
//! - EQ: "EQ" in place of each one's value (the value still holds), or off again.
//! - On a sheet, Add point and Remove point: the next clicks say where (Esc stops).
//!   [`drift_edit::dimension_rows`] makes the change.
//!
//! Dragging one of a sheet's chain by its line takes the chain along (Alt: it alone); that
//! is in the sheet's own dragging, with the rest of what moves together there.

use drift_core::{
    AnnotationRef, Constraint, ConstraintId, DVec2, Sheet, SheetAnnotation, SheetAnnotationId,
    SheetId,
};
use eframe::egui::{self, PointerButton};

use crate::app::sheet_select::label_now;
use crate::sheet_notes::{self, SheetLayout};
use crate::*;

/// What a dimension reads in place of its value when its chain is marked equal.
const EQ: &str = "EQ";

/// How near (screen points, along the chain) a click is to a chain's point to take it out.
const POINT_REACH: f64 = 12.0;

/// What is said while a chain takes clicks: as it starts, and in the status bar after.
pub(crate) const ADD_HINT: &str =
    "Click a point in the view to add it to the chain · Esc or right-click to stop";
pub(crate) const REMOVE_HINT: &str =
    "Click a point of the chain to take it out · Esc or right-click to stop";

/// A sheet's chain taking clicks: each adds a point to it, or takes one out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChainAim {
    pub sheet: SheetId,
    /// The dimension the chain is found from.
    pub id: SheetAnnotationId,
    pub remove: bool,
}

/// The sheet's dimension spanning chain `chain` end to end (its overall), if it has one:
/// through the same viewport, measuring the same way, not one of the chain.
fn overall_of(
    doc: &drift_core::Document,
    sheet: &Sheet,
    chain: &[SheetAnnotationId],
) -> Option<SheetAnnotationId> {
    use drift_edit::dimension_rows::{measure_dir, span};
    let part = |id: &SheetAnnotationId| match sheet.annotations.get(id)? {
        SheetAnnotation::Dimension { port, measure, .. } => {
            Some((*port, measure_dir(doc, measure)?, span(doc, measure)?))
        }
        SheetAnnotation::Note { .. }
        | SheetAnnotation::Line { .. }
        | SheetAnnotation::Region { .. }
        | SheetAnnotation::Symbol { .. }
        | SheetAnnotation::Table(_)
        | SheetAnnotation::Cloud(_) => None,
    };
    let parts: Vec<_> = chain.iter().filter_map(part).collect();
    let (port, u, _) = *parts.first()?;
    let low = parts.iter().map(|p| p.2.0).fold(f64::INFINITY, f64::min);
    let high = parts
        .iter()
        .map(|p| p.2.1)
        .fold(f64::NEG_INFINITY, f64::max);
    sheet
        .annotations
        .keys()
        .filter(|id| !chain.contains(id))
        .find(|id| {
            part(id).is_some_and(|(p, v, (a, b))| {
                p == port
                    && u.perp_dot(v).abs() <= 1e-6
                    && (a - low).abs() <= 1e-6
                    && (b - high).abs() <= 1e-6
            })
        })
        .copied()
}

/// The chain sheet dimension `id` is in, itself first: the dimensions drawn as one chain
/// with it (#781) through its own viewport that reach it end to end. Ones on the same
/// paper line under another view, or past a gap, are not of its chain. Just itself for one
/// on its own.
pub(crate) fn sheet_chain_of(
    doc: &drift_core::Document,
    sheet: &Sheet,
    layouts: &[SheetLayout],
    id: SheetAnnotationId,
) -> Vec<SheetAnnotationId> {
    let part = |id: &SheetAnnotationId| match sheet.annotations.get(id)? {
        SheetAnnotation::Dimension { port, measure, .. } => Some((*port, *measure)),
        SheetAnnotation::Note { .. }
        | SheetAnnotation::Line { .. }
        | SheetAnnotation::Region { .. }
        | SheetAnnotation::Symbol { .. }
        | SheetAnnotation::Table(_)
        | SheetAnnotation::Cloud(_) => None,
    };
    let Some((port, first)) = part(&id) else {
        return vec![id];
    };
    let drawn = sheet_notes::chain_of(layouts, id);
    let through = drawn
        .iter()
        .filter(|other| **other != id)
        .filter_map(|other| {
            part(other)
                .filter(|(p, _)| *p == port)
                .map(|(_, m)| (*other, m))
        });
    let all: Vec<_> = std::iter::once((id, first)).chain(through).collect();
    drift_edit::dimension_rows::joined(doc, &all)
}

/// Whether every one of `values` is the same (and there is one).
fn all_same(values: &[String]) -> bool {
    values
        .first()
        .is_some_and(|v| values.iter().all(|w| w == v))
}

/// What EQ on a chain did.
struct EqDone {
    /// How many dimensions were changed.
    n: usize,
    /// Whether they read EQ now (else their values again).
    on: bool,
    /// What the overall now reads below, if that was written.
    overall: Option<String>,
    /// Whether they read EQ though they are not all the same.
    unequal: bool,
    /// How many were left as they were: text of their own is written on them.
    kept: usize,
}

impl EqDone {
    fn status(&self) -> (String, bool) {
        let EqDone { n, on, kept, .. } = *self;
        let mut text = match (on, n) {
            (true, 1) => "1 dimension reads EQ (its value still holds)".to_owned(),
            (true, _) => format!("{n} dimensions read EQ (the values still hold)"),
            (false, 1) => "1 dimension reads its value again".to_owned(),
            (false, _) => format!("{n} dimensions read their values again"),
        };
        if let Some(below) = &self.overall {
            text.push_str(&format!(" · the overall reads {below} below"));
        }
        if self.unequal {
            text.push_str(" · they are not all the same length");
        }
        if kept == 1 {
            text.push_str(" · 1 with text of its own left as it is");
        } else if kept > 1 {
            text.push_str(&format!(
                " · {kept} with text of their own left as they are"
            ));
        }
        (text, self.unequal)
    }
}

/// The angle by three points picked.
enum PickedAngle {
    Model(ConstraintId),
    Sheet(SheetId, SheetAnnotationId),
}

impl DriftApp {
    /// The dimension picked on the sheet shown: the one the Inspector shows.
    pub(crate) fn picked_sheet_dimension(&self) -> Option<(SheetId, SheetAnnotationId)> {
        let (sheet, ids) = self.picked_sheet_dimensions()?;
        let primary = self.picked_sheet_annotation().map(|(_, id)| id)?;
        (ids.first() == Some(&primary)).then_some((sheet, primary))
    }

    /// Whether a dimension is picked: the model's, or on a sheet the sheet's own.
    pub(crate) fn dimension_picked(&self) -> bool {
        match self.picked_sheet_dimensions() {
            Some((_, ids)) => !ids.is_empty(),
            None => !self.picked_dimensions().is_empty(),
        }
    }

    /// Whether a sheet's dimension along a line is picked: one a chain's points can be
    /// added to and taken from.
    pub(crate) fn sheet_chain_picked(&self) -> bool {
        let doc = &self.drawing.editor.doc;
        self.picked_sheet_dimension().is_some_and(|(sheet, id)| {
            matches!(
                doc.sheet_annotation(sheet, id),
                Some(SheetAnnotation::Dimension { measure, .. })
                    if drift_edit::dimension_rows::measure_dir(doc, measure).is_some()
            )
        })
    }

    /// The model's chain dimension `id` is in, itself first: the dimensions drawn as one
    /// chain with it that reach it end to end.
    fn model_chain(&self, painter: &egui::Painter, id: ConstraintId) -> Vec<ConstraintId> {
        let doc = &self.drawing.editor.doc;
        let laid = self.layout_dimensions(painter, &self.canvas_map());
        let Some(at) = laid.iter().position(|l| l.id == Some(id)) else {
            return vec![id];
        };
        let group = crate::dim_merge::lined_up(&laid, |_, l| Self::chain_key(doc, l))
            .into_iter()
            .find(|g| g.members.contains(&at));
        let drawn = group
            .iter()
            .flat_map(|g| g.members.iter().filter(|i| **i != at))
            .filter_map(|i| laid.get(*i)?.id);
        // Of those, the ones that reach it end to end: one past a gap is another chain.
        let all: Vec<(ConstraintId, Constraint)> = std::iter::once(id)
            .chain(drawn)
            .filter_map(|id| Some((id, *doc.constraint(id)?)))
            .collect();
        match all.first() {
            Some((first, _)) if *first == id => drift_edit::dimension_rows::joined(doc, &all),
            _ => vec![id],
        }
    }

    /// The sheet dimensions a chain command works on: those picked, if several are (but
    /// not one that spans the rest: that is their overall), else the chain of the picked
    /// one.
    fn sheet_chain(&self, ctx: &egui::Context) -> Option<(SheetId, Vec<SheetAnnotationId>)> {
        let (sheet, ids) = self.picked_sheet_dimensions()?;
        let doc = &self.drawing.editor.doc;
        let s = doc.sheet(sheet)?;
        if ids.len() > 2 {
            let overall = ids.iter().copied().find(|id| {
                let rest: Vec<_> = ids.iter().copied().filter(|o| o != id).collect();
                overall_of(doc, s, &rest) == Some(*id)
            });
            return Some((
                sheet,
                ids.into_iter().filter(|id| Some(*id) != overall).collect(),
            ));
        }
        if ids.len() > 1 {
            return Some((sheet, ids));
        }
        let layouts = self.sheet_layouts(ctx, s);
        Some((sheet, sheet_chain_of(doc, s, &layouts, *ids.first()?)))
    }

    /// The model's dimensions a chain command works on, as for a sheet's.
    fn picked_model_chain(&self, ctx: &egui::Context) -> Vec<ConstraintId> {
        let ids = self.picked_dimensions();
        match ids.as_slice() {
            [one] => self.model_chain(&ctx.layer_painter(egui::LayerId::background()), *one),
            _ => ids,
        }
    }

    /// Select dimension chain: pick every dimension drawn in one chain with the picked one.
    pub(crate) fn select_dimension_chain(&mut self, ctx: &egui::Context, now: f64) {
        let n = if let Some((_, ids)) = self.picked_sheet_dimensions() {
            let Some((first, s)) = ids
                .first()
                .zip(self.current_sheet().and_then(|id| self.sheet_of(id)))
            else {
                return;
            };
            let layouts = self.sheet_layouts(ctx, &s);
            let chain = sheet_chain_of(&self.drawing.editor.doc, &s, &layouts, *first);
            let n = chain.len();
            if n > 1 {
                self.pick_sheet_chain(*first, chain);
            }
            n
        } else {
            let Some(first) = self.picked_dimensions().first().copied() else {
                return;
            };
            let chain = self.model_chain(&ctx.layer_painter(egui::LayerId::background()), first);
            let n = chain.len();
            if n > 1 {
                self.drawing.editor.annotation_picks =
                    chain.into_iter().map(AnnotationRef::Dimension).collect();
            }
            n
        };
        if n > 1 {
            self.set_status(format!("{n} dimensions of the chain picked"), false, now);
        } else {
            let why =
                "This dimension is on its own: no other meets it on its line in the same style";
            self.set_status(why.into(), true, now);
        }
    }

    fn sheet_of(&self, id: SheetId) -> Option<Sheet> {
        self.drawing.editor.doc.sheet(id).cloned()
    }

    /// Pick `chain` on the sheet shown, `first` staying the one the Inspector shows.
    pub(crate) fn pick_sheet_chain(
        &mut self,
        first: SheetAnnotationId,
        chain: Vec<SheetAnnotationId>,
    ) {
        self.pick_sheet_annotation(Some(first));
        self.pick_sheet_annotations(chain.into_iter().collect());
        self.pick_whole_groups(None);
    }

    /// EQ on the picked dimension's chain: "EQ" in place of every one's value, or (when
    /// every one reads it already) their values again. One undo step. Only dimensions
    /// along a line, and one with text of its own written in place of its value keeps it.
    /// On a sheet, an overall dimension of a chain whose dimensions are all the same gets
    /// "n × value" below it, if nothing is written there, and loses it again with the EQ.
    pub(crate) fn toggle_chain_eq(&mut self, ctx: &egui::Context, now: f64) {
        let done = if let Some((sheet, chain)) = self.sheet_chain(ctx) {
            self.toggle_sheet_chain_eq(sheet, &chain)
        } else {
            let chain = self.picked_model_chain(ctx);
            self.toggle_model_chain_eq(&chain)
        };
        let (text, warn) = match done {
            Some(done) => done.status(),
            None => (
                "EQ is for dimensions along a line that have no text of their own".to_owned(),
                true,
            ),
        };
        self.set_status(text, warn, now);
    }

    /// [`toggle_chain_eq`](Self::toggle_chain_eq) for the model's `chain`.
    fn toggle_model_chain_eq(&mut self, chain: &[ConstraintId]) -> Option<EqDone> {
        use drift_edit::dimension_rows::measure_dir;
        let ed = &mut self.drawing.editor;
        let (units, style) = (ed.doc.units(), ed.doc.draft_style());
        // (id, its note, what it reads) of each along a line.
        let linear: Vec<_> = chain
            .iter()
            .filter_map(|id| {
                let c = ed.doc.constraint(*id)?;
                measure_dir(&ed.doc, c)?;
                let value = style.length(&units, ed.dimension_value(*id)?);
                Some((
                    *id,
                    ed.doc.dim_note(*id).cloned().unwrap_or_default(),
                    value,
                ))
            })
            .collect();
        let own = |text: &str| !text.is_empty() && text != EQ;
        let kept = linear.iter().filter(|(_, n, _)| own(&n.text)).count();
        let dims: Vec<_> = linear
            .into_iter()
            .filter(|(_, n, _)| !own(&n.text))
            .collect();
        if dims.is_empty() {
            return None;
        }
        let on = !dims.iter().all(|(_, n, _)| n.text == EQ);
        let values: Vec<String> = dims.iter().map(|(.., v)| v.clone()).collect();
        ed.doc.begin();
        for (id, mut note, _) in dims {
            note.text = if on { EQ.to_owned() } else { String::new() };
            ed.doc.set_dim_note(id, (!note.is_empty()).then_some(note));
        }
        ed.commit("Equal dimensions");
        Some(EqDone {
            n: values.len(),
            on,
            overall: None,
            unequal: on && !all_same(&values),
            kept,
        })
    }

    /// [`toggle_chain_eq`](Self::toggle_chain_eq) for a sheet's `chain`.
    fn toggle_sheet_chain_eq(
        &mut self,
        sheet: SheetId,
        chain: &[SheetAnnotationId],
    ) -> Option<EqDone> {
        use drift_edit::dimension_rows::measure_dir;
        let doc = &self.drawing.editor.doc;
        let s = doc.sheet(sheet)?;
        let (units, style) = (doc.units(), doc.draft_style());
        // (id, as it is, what it reads) of each along a line.
        let linear: Vec<(SheetAnnotationId, SheetAnnotation, String)> = chain
            .iter()
            .filter_map(|id| {
                let a = s.annotations.get(id)?;
                let SheetAnnotation::Dimension { measure, .. } = a else {
                    return None;
                };
                measure_dir(doc, measure)?;
                let value = sheet_notes::measured(doc, measure)?.value()?;
                Some((*id, a.clone(), style.length(&units, value)))
            })
            .collect();
        let text = |a: &SheetAnnotation| match a {
            SheetAnnotation::Dimension { note, .. } => note.text.clone(),
            SheetAnnotation::Note { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => String::new(),
        };
        let own = |a: &SheetAnnotation| !text(a).is_empty() && text(a) != EQ;
        let kept = linear.iter().filter(|(_, a, _)| own(a)).count();
        let dims: Vec<_> = linear.into_iter().filter(|(_, a, _)| !own(a)).collect();
        if dims.is_empty() {
            return None;
        }
        let on = !dims.iter().all(|(_, a, _)| text(a) == EQ);
        let values: Vec<String> = dims.iter().map(|(.., v)| v.clone()).collect();
        let same = all_same(&values);
        let ids: Vec<SheetAnnotationId> = dims.iter().map(|(id, ..)| *id).collect();
        // "4 × 1200" below the overall, where every one of the chain reads the same.
        let times = format!("{} × ", dims.len());
        let overall = overall_of(doc, s, &ids).and_then(|id| {
            let mut a = s.annotations.get(&id)?.clone();
            let SheetAnnotation::Dimension { note, look, .. } = &mut a else {
                return None;
            };
            // Only its own writing: anything else below the overall is left as it is. What
            // it wrote may be out of date by now (the geometry has changed since), so off
            // takes away whatever count of this many is there.
            if on && same && dims.len() > 1 && note.below.is_empty() {
                // (Written as the overall itself is.)
                let (_, first, _) = dims.first()?;
                let SheetAnnotation::Dimension { measure, .. } = first else {
                    return None;
                };
                let each = sheet_notes::measured(doc, measure)?.value()?;
                note.below = format!("{times}{}", look.apply(&style).stepped_length(&units, each));
            } else if !on && note.below.starts_with(&times) {
                note.below.clear();
            } else {
                return None;
            }
            let reads = on.then(|| note.below.clone());
            Some((id, a, reads))
        });
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        for (id, a, _) in &dims {
            let mut a = a.clone();
            if let SheetAnnotation::Dimension { note, .. } = &mut a {
                note.text = if on { EQ.to_owned() } else { String::new() };
            }
            let _ = doc.set_sheet_annotation(sheet, *id, a);
        }
        let mut below = None;
        if let Some((id, a, reads)) = overall {
            let _ = doc.set_sheet_annotation(sheet, id, a);
            below = reads;
        }
        self.drawing.editor.commit("Equal dimensions");
        Some(EqDone {
            n: dims.len(),
            on,
            overall: below,
            unequal: on && !same,
            kept,
        })
    }

    /// Add point to chain, or Remove point: the next clicks on the sheet say where.
    pub(crate) fn aim_chain_point(&mut self, remove: bool, now: f64) {
        if !self.sheet_chain_picked() {
            let why = "Pick a dimension along a line on a sheet first";
            self.set_status(why.into(), true, now);
            return;
        }
        let Some((sheet, id)) = self.picked_sheet_dimension() else {
            return;
        };
        self.ensure_select_tool();
        self.cancel_sheet_leader();
        self.drawing.view.sheet_chain_aim = Some(ChainAim { sheet, id, remove });
        let text = if remove { REMOVE_HINT } else { ADD_HINT };
        self.set_status(text.into(), false, now);
    }

    /// The clicks after Add point to chain or Remove point. True when the pointer is theirs
    /// this frame.
    pub(crate) fn sheet_chain_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        sheet: SheetId,
        layouts: &[SheetLayout],
    ) -> bool {
        let Some(aim) = self.drawing.view.sheet_chain_aim else {
            return false;
        };
        let doc = &self.drawing.editor.doc;
        let Some(was) = doc
            .sheet_annotation(aim.sheet, aim.id)
            .filter(|_| aim.sheet == sheet)
            .cloned()
        else {
            // (Undone, deleted, or another sheet shown.)
            self.drawing.view.sheet_chain_aim = None;
            return false;
        };
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if response.clicked_by(PointerButton::Secondary) {
            self.drawing.view.sheet_chain_aim = None;
            return true;
        }
        let now = ui.input(|i| i.time);
        if response.clicked_by(PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
            && let Some(label) = label_now(doc, &was, layouts.iter().find(|l| l.id == aim.id))
        {
            let paper = self.paper_map(rect).to_world(pos);
            let chain = match doc.sheet(aim.sheet) {
                Some(s) => sheet_chain_of(doc, s, layouts, aim.id),
                None => vec![aim.id],
            };
            self.chain_click(aim, &was, &chain, label, paper, now);
        }
        true
    }

    /// A click at `paper` while `aim` takes them, on the chain `chain` (its first is the
    /// aim's own dimension, `was`, with its label `label` from its anchor now).
    fn chain_click(
        &mut self,
        aim: ChainAim,
        was: &SheetAnnotation,
        chain: &[SheetAnnotationId],
        label: DVec2,
        paper: DVec2,
        now: f64,
    ) {
        // (A point changes the dimensions beside it, and may take one off: not a locked one.)
        if self.say_locked(aim.sheet, &chain.iter().copied().collect()) {
            self.drawing.view.sheet_chain_aim = None;
            return;
        }
        let reach = self.sheet_reach();
        let zoom = f64::from(self.drawing.view.preview.zoom);
        let ed = &mut self.drawing.editor;
        if !aim.remove {
            let Some(pick) = ed.row_pick(aim.sheet, aim.id, paper, reach) else {
                let square = matches!(
                    was,
                    SheetAnnotation::Dimension {
                        measure: Constraint::PointLineDistance { .. },
                        ..
                    }
                );
                let what = if square {
                    "Click a point, or a line alongside the chain's lines, in its view"
                } else {
                    "Click a point in the chain's view"
                };
                self.set_status(format!("{what} · Esc or right-click to stop"), true, now);
                return;
            };
            match ed.add_row_point(aim.sheet, chain, label, pick) {
                Ok(row) => {
                    let text = format!(
                        "Point added: {} dimensions in the chain · click another, or Esc to stop",
                        row.len()
                    );
                    self.set_status(text, false, now);
                }
                Err(e) => self.set_status(format!("Not added: {e}"), true, now),
            }
            return;
        }
        // The point's extension line runs across the chain: a click anywhere along it.
        let through = ed.doc.sheet(aim.sheet).and_then(|s| match was {
            SheetAnnotation::Dimension { port, .. } => ed.doc.port_view(s, *port),
            SheetAnnotation::Note { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => None,
        });
        let Some(view) = through else {
            return;
        };
        let (at, reach) = (view.to_world(paper), POINT_REACH / zoom * view.scale);
        match ed.remove_row_point(aim.sheet, chain, label, at, reach) {
            Ok(row) => {
                // The dimension the chain was found from may be the one that went.
                if !row.contains(&aim.id) {
                    let next = row.first().copied();
                    self.pick_sheet_annotation(next);
                    self.drawing.view.sheet_chain_aim = next.map(|id| ChainAim { id, ..aim });
                }
                let text = if row.len() > 1 {
                    "Point taken out · click another, or Esc to stop"
                } else {
                    self.drawing.view.sheet_chain_aim = None;
                    "Point taken out: one dimension is left"
                };
                self.set_status(text.into(), false, now);
            }
            Err(e) => self.set_status(format!("Not taken out: {e}"), true, now),
        }
    }

    /// The one angle by three points picked: the model's, or on a sheet the sheet's own.
    fn picked_point_angle(&self) -> Option<PickedAngle> {
        let is = |c: &Constraint| matches!(c, Constraint::PointAngle { .. });
        let doc = &self.drawing.editor.doc;
        if let Some((sheet, ids)) = self.picked_sheet_dimensions() {
            let [id] = ids[..] else { return None };
            let Some(SheetAnnotation::Dimension { measure, .. }) = doc.sheet_annotation(sheet, id)
            else {
                return None;
            };
            return is(measure).then_some(PickedAngle::Sheet(sheet, id));
        }
        let [id] = self.picked_dimensions()[..] else {
            return None;
        };
        (doc.constraint(id).is_some_and(is)).then_some(PickedAngle::Model(id))
    }

    /// Whether an angle by three points is picked whose other angle can be had.
    pub(crate) fn other_angle_picked(&self) -> bool {
        match self.picked_point_angle() {
            Some(PickedAngle::Model(id)) => self.drawing.editor.has_other_angle(id),
            Some(PickedAngle::Sheet(..)) => true,
            None => false,
        }
    }

    pub(crate) fn dimension_other_angle(&mut self, now: f64) {
        let picked = self.picked_point_angle();
        // (Its label goes to the other side: one locked in place stays as it is.)
        if let Some(PickedAngle::Sheet(sheet, id)) = &picked
            && self.say_locked(*sheet, &[*id].into())
        {
            return;
        }
        let done = match picked {
            Some(PickedAngle::Model(id)) => self.drawing.editor.other_angle(id),
            Some(PickedAngle::Sheet(sheet, id)) => self.drawing.editor.other_sheet_angle(sheet, id),
            None => return,
        };
        if let Err(e) = done {
            self.set_status(format!("Not changed: {e}"), true, now);
        }
    }

    /// Its item in a right-click menu, for an angle by three points alone.
    pub(crate) fn other_angle_item(&mut self, ui: &mut egui::Ui) {
        if self.picked_point_angle().is_some() {
            self.command_items(ui, &[Some(crate::commands::Command::OtherAngle)]);
        }
    }

    /// The right-click menu of a sheet's picked dimension: its chain, and lining up.
    pub(crate) fn sheet_dimension_menu(&mut self, ui: &mut egui::Ui) {
        use crate::commands::Command;
        self.command_items(
            ui,
            &[
                Some(Command::SelectDimensionChain),
                Some(Command::AddChainPoint),
                Some(Command::RemoveChainPoint),
                Some(Command::ChainEq),
            ],
        );
        self.other_angle_item(ui);
        if self.can_align_dimensions().0 {
            ui.separator();
            self.command_items(
                ui,
                &[
                    Some(Command::AlignDimensions),
                    Some(Command::SpaceDimensions),
                ],
            );
        }
    }
}
