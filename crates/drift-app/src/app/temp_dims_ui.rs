//! Temporary dimensions on the canvas (as in Revit): drawn dashed by the picked curve or wall
//! segment. Click the value to type a new one (what's picked moves to suit), the lock beside it to make
//! it a real dimension, and drag the square at its far end onto other geometry to measure to
//! that instead. At a wall or an opening, a click on the square at either end steps it
//! between near face, centreline and far face, or near jamb, middle and far jamb. The piece
//! of a wall between openings under the pointer shows its length too, only to read.

use crate::annotations::{AnnotationColors, AnnotationState, DimLayout, Pen};
use crate::*;
use drift_edit::temp_dims::{TempDim, TempDimPrefs, TempMove, TempSubject};

/// How far beside the picked line its length shows (points).
const LENGTH_OUT_PT: f64 = 26.0;
/// An end's square: drawn this size, and picked this close (points).
const HANDLE_PT: f32 = 7.0;

/// The part of a temporary dimension under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TempPart {
    Value,
    Lock,
    /// The square at its far end.
    End,
    /// The square at the picked geometry's end.
    Own,
}

/// The temporary dimensions shown: kept while the same curve or segment stays picked, so a far end
/// moved onto other geometry stays there.
#[derive(Default)]
pub(crate) struct TempDims {
    pub(crate) subject: Option<TempSubject>,
    /// Where they were set to measure from when they were made.
    prefs: TempDimPrefs,
    pub(crate) dims: Vec<TempDim>,
    /// The one whose value is being typed: its index, the text, and whether to focus it.
    pub(crate) edit: Option<(usize, String, bool)>,
    /// The one with an end being dragged, and which end (only the far one goes anywhere).
    drag: Option<(usize, TempPart)>,
    hover: Option<(usize, TempPart)>,
    /// Where each one's value showed last frame (screen; by index).
    pub(crate) values: Vec<(usize, egui::Pos2)>,
    /// The length of the piece of wall under the pointer, between openings: only read.
    pub(crate) piece: Option<DimLayout>,
}

/// A temporary dimension as laid out this frame.
pub(crate) struct TempLayout {
    index: usize,
    dim: DimLayout,
    /// None where it can't be made permanent.
    lock: Option<egui::Rect>,
    /// Its ends' squares, where they do something.
    end: Option<egui::Pos2>,
    own: Option<egui::Pos2>,
}

impl TempLayout {
    /// What of it is read and clicked on the canvas: its value, its lock and its ends'
    /// handles. The quick-constrain bar keeps off these.
    pub(crate) fn keep_clear(&self) -> impl Iterator<Item = egui::Rect> + '_ {
        let square = |p| egui::Rect::from_center_size(p, egui::Vec2::splat(HANDLE_PT + 6.0));
        [
            Some(self.dim.text_rect.expand(4.0)),
            self.lock,
            self.end.map(square),
            self.own.map(square),
        ]
        .into_iter()
        .flatten()
    }

    /// Its squares, and which each is.
    fn squares(&self) -> impl Iterator<Item = (TempPart, egui::Pos2)> + '_ {
        [(TempPart::End, self.end), (TempPart::Own, self.own)]
            .into_iter()
            .filter_map(|(part, at)| Some((part, at?)))
    }
}

/// Draws dimension lines dashed.
struct Dashed<'a>(&'a egui::Painter);

impl Pen for Dashed<'_> {
    fn painter(&self) -> &egui::Painter {
        self.0
    }

    fn line(&self, points: &[egui::Pos2], stroke: egui::Stroke) {
        crate::overlay::dashed(self.0, points, stroke, 4.0, 3.0);
    }

    fn polygon(&self, points: Vec<egui::Pos2>, color: egui::Color32) {
        Pen::polygon(self.0, points, color);
    }

    fn dot(&self, at: egui::Pos2, radius: f32, color: egui::Color32) {
        Pen::dot(self.0, at, radius, color);
    }

    fn mask(&self, points: Vec<egui::Pos2>, color: egui::Color32) {
        Pen::mask(self.0, points, color);
    }

    fn text(
        &self,
        top_left: egui::Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        color: egui::Color32,
    ) {
        Pen::text(self.0, top_left, galley, angle, color);
    }

    fn highlight(&self, rect: egui::Rect, color: egui::Color32) {
        Pen::highlight(self.0, rect, color);
    }
}

/// An open padlock: click to lock the dimension in (make it permanent).
fn paint_lock(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.2, color);
    let body = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 1.0, rect.center().y),
        egui::pos2(rect.right() - 1.0, rect.bottom()),
    );
    painter.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Inside);
    // The shackle, open: raised on its left leg.
    let (r, cx) = (body.width() * 0.3, body.center().x);
    let top = rect.top() + r;
    let arc: Vec<egui::Pos2> = (0..=8)
        .map(|i| {
            let a = std::f32::consts::PI * (i as f32 / 8.0);
            egui::pos2(cx - r * a.cos(), top - r * a.sin() + 1.0)
        })
        .collect();
    painter.add(egui::Shape::line(arc, stroke));
    painter.line_segment(
        [
            egui::pos2(cx - r, top + 1.0),
            egui::pos2(cx - r, body.top()),
        ],
        stroke,
    );
    painter.line_segment(
        [egui::pos2(cx + r, top + 1.0), egui::pos2(cx + r, top + 3.0)],
        stroke,
    );
}

impl DriftApp {
    /// Lay out the temporary dimensions for this frame, refreshing them when what's picked
    /// changes. None unless the preference is on and one curve, wall or opening is picked with
    /// the select tool at rest.
    pub(crate) fn layout_temp_dims(
        &mut self,
        painter: &egui::Painter,
        map: &ScreenMap,
    ) -> Vec<TempLayout> {
        let idle = self.show_temp_dims
            && self.tool.kind() == ToolKind::Select
            && !self.tool.is_busy()
            && self.drawing.label_drag.is_none();
        let subject = if idle {
            self.drawing.editor.temp_dims_subject()
        } else {
            None
        };
        let prefs = self.drawing.editor.prefs.temp_dims;
        if (subject, prefs) != (self.drawing.temp_dims.subject, self.drawing.temp_dims.prefs) {
            self.drawing.temp_dims = TempDims {
                subject,
                prefs,
                dims: if subject.is_some() {
                    self.drawing.editor.temp_dims()
                } else {
                    Vec::new()
                },
                ..Default::default()
            };
        }
        self.drawing.temp_dims.values.clear();
        self.drawing.temp_dims.piece = None;
        let doc = &self.drawing.editor.doc;
        let out = LENGTH_OUT_PT / map.camera.scale;
        let mut layouts = Vec::new();
        for (index, t) in self.drawing.temp_dims.dims.iter().enumerate() {
            let ed = &self.drawing.editor;
            let Some(c) = t.measured(ed) else {
                continue;
            };
            // Canvas aids: a fixed size on screen, whatever the drawing scale.
            let space = annotations::AnnoSpace::screen(map, 1.0);
            // Between faces or along a wall: drawn where it measures, not where its
            // constraint's geometry is.
            let dim = if let Some(gap) = t.gap(ed, out) {
                annotations::layout_gap(painter, doc, &gap, &space)
            } else {
                let placement = drift_edit::temp_dims::label_spot(ed, t, out)
                    .zip(drift_edit::labels::dimension_anchor(doc, &c))
                    .map(|(spot, anchor)| spot - anchor);
                annotations::layout_dimension(painter, doc, None, &c, placement, &space)
            };
            let Some(dim) = dim else {
                continue;
            };
            let lock = t.can_keep(ed).then(|| {
                egui::Rect::from_center_size(
                    dim.text_rect.right_center() + egui::vec2(10.0, 0.0),
                    egui::vec2(10.0, 12.0),
                )
            });
            let [end, own] = [false, true].map(|own| t.grip(ed, own).map(|p| map.to_screen(p)));
            self.drawing
                .temp_dims
                .values
                .push((index, dim.text_rect.center()));
            layouts.push(TempLayout {
                index,
                dim,
                lock,
                end,
                own,
            });
        }
        // (Not while a value is typed or an end is dragged.)
        let still = self.drawing.temp_dims.edit.is_none() && self.drawing.temp_dims.drag.is_none();
        if idle
            && still
            && let Some(p) = self.drawing.view.pointer
        {
            let ed = &self.drawing.editor;
            let gap = ed
                .hovered_piece_dim(p.raw)
                .and_then(|t| t.gap(ed, LENGTH_OUT_PT / map.camera.scale));
            let space = annotations::AnnoSpace::screen(map, 1.0);
            self.drawing.temp_dims.piece =
                gap.and_then(|gap| annotations::layout_gap(painter, &ed.doc, &gap, &space));
        }
        layouts
    }

    pub(crate) fn paint_temp_dims(
        &self,
        painter: &egui::Painter,
        map: &ScreenMap,
        layouts: &[TempLayout],
        dark: bool,
    ) {
        let colors = AnnotationColors::drafting(dark, self.drawing.editor.doc.draft_style().color);
        let colors = AnnotationColors {
            normal: colors.normal.gamma_multiply(0.8),
            ..colors
        };
        let pen = Dashed(painter);
        let hover = self.drawing.temp_dims.hover;
        for l in layouts {
            let editing = self
                .drawing
                .temp_dims
                .edit
                .as_ref()
                .is_some_and(|e| e.0 == l.index);
            let state = if hover == Some((l.index, TempPart::Value)) || editing {
                AnnotationState::Hovered
            } else {
                AnnotationState::Normal
            };
            annotations::paint_dimension(&pen, &l.dim, state, &colors);
            let lock = if hover == Some((l.index, TempPart::Lock)) {
                colors.hovered
            } else {
                colors.normal
            };
            if let Some(rect) = l.lock {
                paint_lock(painter, rect, lock);
            }
            for (part, end) in l.squares() {
                let color = if hover == Some((l.index, part))
                    || self.drawing.temp_dims.drag == Some((l.index, part))
                {
                    colors.hovered
                } else {
                    colors.normal
                };
                let square = egui::Rect::from_center_size(end, egui::Vec2::splat(HANDLE_PT));
                painter.rect_filled(square, 1.0, colors.text_background);
                painter.rect_stroke(
                    square,
                    1.0,
                    egui::Stroke::new(1.2, color),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if let Some(piece) = &self.drawing.temp_dims.piece {
            annotations::paint_dimension(&pen, piece, AnnotationState::Normal, &colors);
        }
        // A far end being dragged: a line to where it would go.
        if let Some((i, TempPart::End)) = self.drawing.temp_dims.drag
            && let Some(from) = layouts.iter().find(|l| l.index == i).and_then(|l| l.end)
            && let Some(to) = self.drawing.view.pointer.map(|p| map.to_screen(p.raw))
        {
            crate::overlay::dashed(
                painter,
                &[from, to],
                egui::Stroke::new(1.0, colors.hovered),
                4.0,
                3.0,
            );
        }
    }

    /// Pointer input on temporary dimensions; true if it took this frame's input.
    pub(crate) fn temp_dim_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
        layouts: &[TempLayout],
        pos: Option<egui::Pos2>,
    ) -> bool {
        let value_at = |p: egui::Pos2| {
            layouts
                .iter()
                .find(|l| l.dim.text_rect.expand(annotations::TEXT_REACH).contains(p))
        };
        let lock_at = |p: egui::Pos2| {
            let at = |l: &&TempLayout| l.lock.is_some_and(|r| r.expand(3.0).contains(p));
            layouts.iter().find(at)
        };
        let end_at = |p: egui::Pos2| {
            let squares = layouts
                .iter()
                .flat_map(|l| l.squares().map(|(part, at)| (l.index, part, at)));
            squares
                .filter(|(.., at)| at.distance(p) <= HANDLE_PT)
                .min_by(|a, b| a.2.distance(p).total_cmp(&b.2.distance(p)))
                .map(|(index, part, _)| (index, part))
        };
        let part_at = |p: egui::Pos2| {
            lock_at(p)
                .map(|l| (l.index, TempPart::Lock))
                .or_else(|| end_at(p))
                .or_else(|| value_at(p).map(|l| (l.index, TempPart::Value)))
        };
        self.drawing.temp_dims.hover = pos.and_then(part_at);
        match self.drawing.temp_dims.hover.map(|h| h.1) {
            Some(TempPart::Value) => ui.ctx().set_cursor_icon(egui::CursorIcon::Text),
            Some(TempPart::Lock) => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
            Some(TempPart::End) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
            Some(TempPart::Own) => ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand),
            None if self.drawing.temp_dims.drag.is_some() => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            None => {}
        }
        let now = ui.input(|i| i.time);

        // Dragging a far end onto other geometry.
        if self.drawing.temp_dims.drag.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(end) = end_at(origin)
        {
            self.drawing.temp_dims.drag = Some(end);
        }
        if let Some((i, part)) = self.drawing.temp_dims.drag {
            if !response.dragged_by(PointerButton::Primary) {
                self.drawing.temp_dims.drag = None;
                let far = self.drawing.temp_dims.dims.get(i);
                if part == TempPart::Own || !far.is_some_and(TempDim::can_retarget) {
                    return true;
                }
                let opening = far.is_some_and(|t| t.on_opening().is_some());
                let dropped = release_pos(ui, PointerButton::Primary).or(pos);
                let target = dropped.and_then(|at| {
                    let p = self.make_pointer(map, at, true);
                    drift_edit::tools::reference_at(&self.drawing.editor, &p)
                });
                let moved = target.and_then(|id| {
                    let t = self.drawing.temp_dims.dims.get(i)?;
                    self.drawing.editor.retarget_temp_dim(t, id)
                });
                match moved {
                    Some(t) => self.drawing.temp_dims.dims[i] = t,
                    None => self.set_status(
                        if opening {
                            "Drop the end on another opening in the wall, a wall that meets it \
                             or a point, to measure to it"
                        } else {
                            "Drop the end on a point, or on a line beside the picked one, to \
                             measure to it"
                        }
                        .into(),
                        true,
                        now,
                    ),
                }
            }
            return true;
        }

        if response.clicked_by(PointerButton::Primary)
            && let Some(at) = release_pos(ui, PointerButton::Primary).or(pos)
            && let Some((index, part)) = part_at(at)
        {
            let ends = matches!(part, TempPart::End | TempPart::Own);
            if ends
                && self.drawing.editor.cycle_temp_end(
                    &mut self.drawing.temp_dims.dims,
                    index,
                    part == TempPart::Own,
                )
            {
                self.drawing.temp_dims.edit = None;
                return true;
            }
            match part {
                TempPart::Lock => {
                    let out = LENGTH_OUT_PT / map.camera.scale;
                    self.keep_temp_dim(index, out, now);
                }
                TempPart::Value | TempPart::End | TempPart::Own => {
                    let t = self.drawing.temp_dims.dims.get(index);
                    if let Some(text) = t.and_then(|t| self.drawing.editor.temp_dim_text(t)) {
                        self.drawing.temp_dims.edit = Some((index, text, true));
                    }
                }
            }
            return true;
        }
        false
    }

    /// Make a temporary dimension a real one, where it shows: `out` (world) off what it
    /// measures.
    fn keep_temp_dim(&mut self, index: usize, out: f64, now: f64) {
        let Some(t) = self.drawing.temp_dims.dims.get(index).copied() else {
            return;
        };
        match self.drawing.editor.keep_temp_dim(&t, out) {
            Ok((_, driven)) => {
                // (A thickness hides itself while its dimension shows, so undo brings it back.)
                if !t.is_thickness() {
                    self.drawing.temp_dims.dims.remove(index);
                }
                self.drawing.temp_dims.edit = None;
                let opening = matches!(t.moves, TempMove::Slide { .. } | TempMove::Width { .. });
                // (Why it only measures, where walls can't be held by it.)
                let why = self.drawing.editor.out.info.take();
                let text = if let Some(why) = why.filter(|_| driven) {
                    self.set_status(why, false, now);
                    return;
                } else if driven && opening {
                    "Added as a driven (reference) dimension: it measures the opening and \
                     doesn't move it"
                } else if driven {
                    "Added as a driven (reference) dimension: the sketch already holds this"
                } else if opening {
                    "Dimension added: it holds the opening, and typing into it moves or \
                     resizes it"
                } else {
                    "Dimension added"
                };
                self.set_status(text.into(), false, now);
            }
            Err(e) => self.set_status(format!("Can't add it: {e}"), true, now),
        }
    }

    /// The value editor of a temporary dimension: Enter moves what's picked to suit.
    pub(crate) fn temp_dim_editor(
        &mut self,
        ctx: &egui::Context,
        layouts: &[TempLayout],
        now: f64,
    ) {
        let Some((index, mut text, focus)) = self.drawing.temp_dims.edit.take() else {
            return;
        };
        let Some(at) = layouts
            .iter()
            .find(|l| l.index == index)
            .map(|l| l.dim.text_rect.center())
        else {
            return;
        };
        let (enter, escape, outside) =
            super::view::value_field(ctx, "temp_dim_edit", at, &mut text, focus, true, |_| {});
        if !focus && enter {
            let t = self.drawing.temp_dims.dims.get(index).copied();
            let result = match t {
                Some(t) => self.drawing.editor.type_temp_dim(&t, &text),
                None => Ok(()),
            };
            if let Err(e) = result {
                self.set_status(format!("Can't use {text}: {e}"), true, now);
            }
            return;
        }
        if focus || !(escape || outside) {
            self.drawing.temp_dims.edit = Some((index, text, false));
        }
    }
}
