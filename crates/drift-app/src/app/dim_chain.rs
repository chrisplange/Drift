//! A chain of dimensions worked on as one. Dimensions that line up are drawn as one chain
//! (see [`crate::dim_merge`]) and stay each its own: nothing keeps the chain. What a chain
//! is here is what is drawn as one, found when it is asked for.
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
        SheetAnnotation::Note { .. } => None,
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

    /// The model's dimensions drawn as one chain with `id`, itself first.
    fn model_chain(&self, painter: &egui::Painter, id: ConstraintId) -> Vec<ConstraintId> {
        let doc = &self.drawing.editor.doc;
        let laid = self.layout_dimensions(painter, &self.canvas_map());
        let Some(at) = laid.iter().position(|l| l.id == Some(id)) else {
            return vec![id];
        };
        let group = crate::dim_merge::lined_up(&laid, |_, l| Self::chain_key(doc, l))
            .into_iter()
            .find(|g| g.members.contains(&at));
        let rest = group
            .iter()
            .flat_map(|g| g.members.iter().filter(|i| **i != at))
            .filter_map(|i| laid[*i].id);
        std::iter::once(id).chain(rest).collect()
    }

    /// The sheet dimensions a chain command works on: those picked, if several are, else
    /// the chain the picked one is drawn in.
    fn sheet_chain(&self, ctx: &egui::Context) -> Option<(SheetId, Vec<SheetAnnotationId>)> {
        let (sheet, ids) = self.picked_sheet_dimensions()?;
        if ids.len() > 1 {
            return Some((sheet, ids));
        }
        let s = self.drawing.editor.doc.sheet(sheet)?;
        let layouts = self.sheet_layouts(ctx, s);
        Some((sheet, sheet_notes::chain_of(&layouts, *ids.first()?)))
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
            let chain = sheet_notes::chain_of(&self.sheet_layouts(ctx, &s), *first);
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
            let why = "This dimension is on its own: no other is on its line in the same style";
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
    }

    /// EQ on the picked dimension's chain: "EQ" in place of every one's value, or (when
    /// every one reads it already) their values again. One undo step. On a sheet, an
    /// overall dimension of a chain whose dimensions are all the same gets "n × value"
    /// below it, if nothing is written there, and loses it again with the EQ.
    pub(crate) fn toggle_chain_eq(&mut self, ctx: &egui::Context, now: f64) {
        let (n, on, overall) = if let Some((sheet, chain)) = self.sheet_chain(ctx) {
            let Some(done) = self.toggle_sheet_chain_eq(sheet, &chain) else {
                return;
            };
            done
        } else {
            let chain = self.picked_model_chain(ctx);
            if chain.is_empty() {
                return;
            }
            let ed = &mut self.drawing.editor;
            let note = |ed: &drift_edit::editor::Editor, id| {
                ed.doc.dim_note(id).cloned().unwrap_or_default()
            };
            let on = !chain.iter().all(|id| note(ed, *id).text == EQ);
            ed.doc.begin();
            for id in &chain {
                let mut note = note(ed, *id);
                note.text = if on { EQ.to_owned() } else { String::new() };
                ed.doc.set_dim_note(*id, (!note.is_empty()).then_some(note));
            }
            ed.commit("Equal dimensions");
            (chain.len(), on, None)
        };
        let s = if n == 1 { "" } else { "s" };
        let mut text = if on {
            format!("{n} dimension{s} read EQ (the values still hold)")
        } else {
            format!("{n} dimension{s} read their values again")
        };
        if let Some(below) = overall {
            text.push_str(&format!(" · the overall reads {below} below"));
        }
        self.set_status(text, false, now);
    }

    /// [`toggle_chain_eq`](Self::toggle_chain_eq) for a sheet's `chain`: how many were
    /// changed, whether to EQ, and what the overall now reads below.
    fn toggle_sheet_chain_eq(
        &mut self,
        sheet: SheetId,
        chain: &[SheetAnnotationId],
    ) -> Option<(usize, bool, Option<String>)> {
        let doc = &self.drawing.editor.doc;
        let s = doc.sheet(sheet)?;
        let dims: Vec<(SheetAnnotationId, SheetAnnotation)> = chain
            .iter()
            .filter_map(|id| Some((*id, s.annotations.get(id)?.clone())))
            .filter(|(_, a)| matches!(a, SheetAnnotation::Dimension { .. }))
            .collect();
        if dims.is_empty() {
            return None;
        }
        let reads_eq = |a: &SheetAnnotation| matches!(a, SheetAnnotation::Dimension { note, .. } if note.text == EQ);
        let on = !dims.iter().all(|(_, a)| reads_eq(a));
        // "4 × 1200" for the overall, where every one of the chain reads the same.
        let (units, style) = (doc.units(), doc.draft_style());
        let values: Vec<String> = dims
            .iter()
            .filter_map(|(_, a)| match a {
                SheetAnnotation::Dimension { measure, .. } => {
                    let c = sheet_notes::measured(doc, measure)?;
                    Some(style.length(&units, c.value()?))
                }
                SheetAnnotation::Note { .. } => None,
            })
            .collect();
        let count = (values.len() == dims.len()
            && dims.len() > 1
            && values.iter().all(|v| *v == values[0]))
        .then(|| format!("{} × {}", dims.len(), values[0]));
        let overall = count.and_then(|count| {
            let id = overall_of(doc, s, chain)?;
            let mut a = s.annotations.get(&id)?.clone();
            let SheetAnnotation::Dimension { note, .. } = &mut a else {
                return None;
            };
            // Only its own writing: anything else below the overall is left as it is.
            if on && note.below.is_empty() {
                note.below.clone_from(&count);
            } else if !on && note.below == count {
                note.below.clear();
            } else {
                return None;
            }
            Some((id, a, on.then_some(count)))
        });
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        for (id, a) in &dims {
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
        Some((dims.len(), on, below))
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
        let text = if remove {
            "Click a point of the chain to take it out · Esc to stop"
        } else {
            "Click a point in the view to add it to the chain · Esc to stop"
        };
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
            let chain = sheet_notes::chain_of(layouts, aim.id);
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
                self.set_status(format!("{what} · Esc to stop"), true, now);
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
            SheetAnnotation::Note { .. } => None,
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
