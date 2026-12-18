//! A sheet's own annotations on the sheet canvas (#432): the Note and Dimension tools
//! working there, and picking, dragging, editing and deleting what they made.

use drift_core::{
    ArrowStyle, DVec2, LeaderEnd, NoteFrame, PlacedView, Sheet, SheetAnnotation, SheetAnnotationId,
    SheetId, TextAlign,
};
use drift_edit::sheet_annotations::{OnSheet, SheetPort, ToSheet, moved};
use eframe::egui::{self, PointerButton};

use crate::annotations::{AnnotationColors, AnnotationState, DimOwn};
use crate::app::note_ui::NoteTarget;
use crate::app::sheet_editor::SheetPick;
use crate::app::sheet_select::{AnnoMove, label_now};
use crate::overlay::ScreenMap;
use crate::sheet_notes::{self, SheetLayout};
use crate::*;

/// A sheet annotation being dragged: a note's text, or a dimension's label.
#[derive(Clone, Debug)]
pub(crate) struct AnnoDrag {
    pub sheet: SheetId,
    pub id: SheetAnnotationId,
    /// As it was when the drag began.
    pub was: SheetAnnotation,
    /// Where the drag began (screen).
    pub from: egui::Pos2,
    /// A dimension's label offset when the drag began (paper mm), placed or not.
    pub label: Option<DVec2>,
    /// When it is one of several things picked, everything that moves: the annotations
    /// (itself among them) and the views. Both empty: it moves alone.
    pub annos: Vec<AnnoMove>,
    pub views: Vec<(usize, PlacedView)>,
}

/// A dimension's label or a note's text of the model's, dragged in the activated view: what,
/// where the press was (screen), and where it was (a label's offset in paper mm, a note's
/// `at` in model mm).
#[derive(Clone, Debug)]
pub(crate) struct ActiveDrag {
    pub what: drift_core::AnnotationRef,
    pub from: egui::Pos2,
    pub was: DVec2,
}

impl DriftApp {
    /// Whether the tool in hand works on a sheet: the Note tool (Leader is the same tool),
    /// the Dimension tool and the Measure tool. Any other is the Select tool there.
    pub(crate) fn sheet_tool(&self) -> bool {
        matches!(
            self.tool.kind(),
            ToolKind::Note | ToolKind::Dimension | ToolKind::Measure
        )
    }

    /// The sheet shown as a map: world is paper mm.
    pub(crate) fn paper_map(&self, rect: egui::Rect) -> ScreenMap {
        ScreenMap {
            rect,
            camera: Camera {
                center: self.drawing.view.preview.center,
                scale: f64::from(self.drawing.view.preview.zoom),
            },
        }
    }

    /// The annotation picked on the sheet shown, if it is still there.
    pub(crate) fn picked_sheet_annotation(&self) -> Option<(SheetId, SheetAnnotationId)> {
        let sheet = self.current_sheet()?;
        let id = self
            .drawing
            .view
            .sheet_annotation
            .filter(|_| self.drawing.view.sheet_pick == SheetPick::Annotation)?;
        self.drawing
            .editor
            .doc
            .sheet_annotation(sheet, id)
            .map(|_| (sheet, id))
    }

    /// Pick an annotation of the sheet shown (or none: the paper).
    pub(crate) fn pick_sheet_annotation(&mut self, id: Option<SheetAnnotationId>) {
        self.drop_empty_sheet_note(id);
        self.drawing.view.anno_set = None;
        if self.drawing.view.sheet_annotation != id {
            self.drawing.view.sheet_leader = None;
            self.drawing.view.sheet_leader_aim = None;
        }
        self.drawing.view.sheet_annotation = id;
        self.drawing.view.sheet_note_typing = None;
        self.drawing.view.view_set = None;
        self.drawing.confirm_delete_set = false;
        self.drawing.view.sheet_pick = match id {
            Some(_) => SheetPick::Annotation,
            None => SheetPick::Paper,
        };
    }

    /// A note left without text or leaders shows nothing and can't be picked: when the pick
    /// moves off one, it goes (its own undo step).
    fn drop_empty_sheet_note(&mut self, next: Option<SheetAnnotationId>) {
        let Some((sheet, id)) = self
            .picked_sheet_annotation()
            .filter(|(_, id)| Some(*id) != next)
        else {
            return;
        };
        let empty = matches!(
            self.drawing.editor.doc.sheet_annotation(sheet, id),
            Some(SheetAnnotation::Note { text, leaders, .. })
                if text.trim().is_empty() && leaders.is_empty()
        );
        if !empty {
            return;
        }
        // (By the note the step made, not by the step's name alone: the last step may have
        // placed another note.)
        let placed_last = self.drawing.view.sheet_note_placed == Some(id);
        let ed = &mut self.drawing.editor;
        if placed_last && ed.history.undo_label() == Some("Sheet note") {
            // Just placed and never typed in: taken back in the step that placed it, so
            // no undo brings an empty note back.
            ed.doc.begin();
            ed.doc.remove_sheet_annotation(sheet, id);
            let tx = ed.doc.commit("Sheet note");
            ed.history.merge_into_last(tx);
            ed.sync();
        } else {
            ed.delete_sheet_annotation(sheet, id);
        }
    }

    /// Delete the picked sheet annotation: one undo step. Returns whether one was picked.
    pub(crate) fn delete_picked_sheet_annotation(&mut self) -> bool {
        let Some((sheet, id)) = self.picked_sheet_annotation() else {
            return false;
        };
        self.drawing.editor.delete_sheet_annotation(sheet, id);
        self.drawing.view.sheet_annotation = None;
        self.drawing.view.sheet_pick = SheetPick::Paper;
        true
    }

    // ----- The model's annotations, onto the sheet (#432 part 2) ----------------------------

    /// The picked view of the sheet shown, as a viewport a tool can go through.
    fn picked_port(&self) -> Option<(SheetId, SheetPort)> {
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        if self.drawing.view.sheet_pick != SheetPick::View || sheet.viewports.is_empty() {
            return None;
        }
        Some((id, SheetPort::of(sheet, self.current_view(sheet))?))
    }

    /// How many of the model's notes and dimensions the picked view shows: what **Move** and
    /// **Copy onto sheet** would bring.
    pub(crate) fn view_annotation_count(&self) -> usize {
        self.picked_port()
            .map_or(0, |(_, port)| self.view_bringable(port.view).len())
    }

    /// Whether `view` leaves the model's notes and dimensions off because it is at a scale
    /// other than the annotation scale, which they are laid out for (#426): both its switches off,
    /// at another scale.
    pub(crate) fn view_off_scale(&self, view: drift_core::ViewId) -> bool {
        let doc = &self.drawing.editor.doc;
        doc.view(view).is_some_and(|v| {
            !v.dimensions
                && !v.notes
                && !drift_core::sheets::same_scale(v.scale, doc.draft_style().scale)
        })
    }

    /// What Move and Copy onto sheet bring from `view`: the model's notes and dimensions it
    /// shows, or, for a view that leaves them off at another scale ([`Self::view_off_scale`]),
    /// those it would show.
    fn view_bringable(&self, view: drift_core::ViewId) -> Vec<drift_core::AnnotationRef> {
        if self.view_off_scale(view) {
            self.drawing.editor.view_could_show(view)
        } else {
            self.drawing.editor.view_shows(view)
        }
    }

    /// Bring onto the sheet everything of the model's that the picked view shows (or, at
    /// another scale than the annotation scale, would show): each note and dimension becomes the
    /// sheet's own, where it is in the model. One undo step.
    pub(crate) fn bring_view_annotations(&mut self, how: ToSheet) {
        let Some((sheet, port)) = self.picked_port() else {
            return;
        };
        let items = self.view_bringable(port.view);
        self.bring_onto_sheet(sheet, port, &items, how);
    }

    /// Bring `items` of the model's onto `sheet` through `port`, and say what happened.
    pub(crate) fn bring_onto_sheet(
        &mut self,
        sheet: SheetId,
        port: SheetPort,
        items: &[drift_core::AnnotationRef],
        how: ToSheet,
    ) {
        if items.is_empty() {
            self.status_next =
                Some("This view shows no notes or dimensions of the model's".to_owned());
            return;
        }
        match self.drawing.editor.bring_to_sheet(sheet, port, items, how) {
            Ok(brought) => {
                // What arrived is picked, if it is one thing.
                if let [one] = brought.made[..] {
                    self.pick_sheet_annotation(Some(one));
                    self.show_panel(crate::dock::Panel::Inspector);
                }
                self.status_next = Some(brought.summary(how));
            }
            Err(e) => self.status_next = Some(format!("Not brought onto the sheet: {e}")),
        }
    }

    /// A right-click on the sheet at `pos`: the model's note or dimension under it in the
    /// view there, remembered for the menu.
    pub(crate) fn note_model_annotation_at(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        pos: egui::Pos2,
    ) {
        let map = self.paper_map(rect);
        let doc = &self.drawing.editor.doc;
        self.drawing.view.sheet_model_hit = sheet_notes::port_at(doc, sheet, map.to_world(pos))
            .and_then(|(index, view)| {
                let shown = self.drawing.editor.view_shows(view.id);
                let hit = sheet_notes::model_annotation_at(painter, doc, &map, &view, &shown, pos)?;
                Some((SheetPort::of(sheet, index)?, hit))
            });
    }

    /// A double-click at `pos` on the sheet, no view activated: on a sheet dimension that
    /// measures what a model dimension drives, that dimension's value, typed there; on a
    /// view, the view activated (#426, as Revit and SolidWorks do). Returns true if either.
    pub(crate) fn sheet_double_click(
        &mut self,
        rect: egui::Rect,
        sheet_id: SheetId,
        sheet: &Sheet,
        layouts: &[SheetLayout],
        pos: egui::Pos2,
    ) -> bool {
        if let Some(hit) = Self::sheet_annotation_at(layouts, pos) {
            let Some(SheetAnnotation::Dimension { measure, .. }) = sheet.annotations.get(&hit)
            else {
                // (A note's double-click is its text, typed: see the pick above.)
                return false;
            };
            match self.drawing.editor.doc.driving_dimension_measuring(measure) {
                Some(c) => self.open_dimension_edit_at(c, pos),
                None => {
                    self.status_next = Some(
                        "This sheet dimension only measures: the model has no dimension \
                         driving it, so change the geometry or add one there"
                            .to_owned(),
                    );
                }
            }
            return true;
        }
        let map = self.paper_map(rect);
        let Some((index, _)) =
            sheet_notes::port_at(&self.drawing.editor.doc, sheet, map.to_world(pos))
        else {
            return false;
        };
        let Some(port) = SheetPort::of(sheet, index) else {
            return false;
        };
        self.drawing.view.active_port = Some((sheet_id, port));
        self.drawing.view.sheet_view = index;
        true
    }

    /// The activated view of `sheet`, if one is and it is still there as it was.
    pub(crate) fn active_view(&self, sheet_id: SheetId, sheet: &Sheet) -> Option<SheetPort> {
        self.drawing
            .view
            .active_port
            .filter(|(s, port)| *s == sheet_id && port.index_on(sheet).is_some())
            .map(|(_, port)| port)
    }

    /// The activated view `port` of `sheet`, placed, and the map of the paper.
    fn active_placed(
        &self,
        rect: egui::Rect,
        sheet: &Sheet,
        port: SheetPort,
    ) -> Option<(PlacedView, crate::overlay::ScreenMap)> {
        let p = sheet.viewports.get(port.index)?;
        let v = self.drawing.editor.doc.view(p.view)?;
        Some((PlacedView::new(p.view, v, p), self.paper_map(rect)))
    }

    /// Pick the model's `r` in the activated view (or, `None`, nothing in it): the canvas's
    /// picked dimension or note, shown in the Inspector.
    pub(crate) fn pick_in_active_view(&mut self, r: Option<drift_core::AnnotationRef>) {
        use drift_core::AnnotationRef;
        self.drawing.editor.annotation_picks.clear();
        match r {
            Some(AnnotationRef::Dimension(c)) => {
                self.drawing.selected_constraint = Some(c);
                self.drawing.editor.selected_annotation = None;
                self.drawing.view.sheet_pick = SheetPick::Model;
            }
            Some(AnnotationRef::Annotation(n)) => {
                self.drawing.selected_constraint = None;
                self.drawing.editor.selected_annotation = Some(n);
                self.drawing.view.sheet_pick = SheetPick::Model;
            }
            None => {
                self.drawing.selected_constraint = None;
                self.drawing.editor.selected_annotation = None;
                self.drawing.view.sheet_pick = SheetPick::View;
            }
        }
        self.show_panel(crate::dock::Panel::Inspector);
    }

    /// Whether `pos` (screen) is inside the frame of the activated view `port` of `sheet`.
    pub(crate) fn in_active_frame(
        &self,
        rect: egui::Rect,
        sheet: &Sheet,
        port: SheetPort,
        pos: egui::Pos2,
    ) -> bool {
        self.active_placed(rect, sheet, port)
            .is_some_and(|(view, map)| {
                let b = view.frame.bounds();
                let at = map.to_world(pos);
                at.cmpge(b.min).all() && at.cmple(b.max).all()
            })
    }

    /// The model's dimension or note picked in the activated view, if one is.
    pub(crate) fn active_view_pick(&self) -> Option<drift_core::AnnotationRef> {
        use drift_core::AnnotationRef;
        if self.drawing.view.sheet_pick != SheetPick::Model {
            return None;
        }
        self.drawing
            .editor
            .selected_annotation
            .map(AnnotationRef::Annotation)
            .or(self
                .drawing
                .selected_constraint
                .map(AnnotationRef::Dimension))
    }

    /// The pointer on a sheet with view `port` activated, as in Revit and SolidWorks: in it,
    /// the model's dimensions and notes are picked (shown in the Inspector), dragged (a
    /// dimension's label, a note's text) and double-clicked to type a dimension's value or a
    /// note's words; a double-click outside it ends the activation. Nothing else on the sheet
    /// is picked or moved meanwhile.
    pub(crate) fn active_view_input(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        port: SheetPort,
        ui: &egui::Ui,
    ) {
        use drift_core::AnnotationRef;
        let Some((view, map)) = self.active_placed(rect, sheet, port) else {
            return;
        };
        let zoom = f64::from(self.drawing.view.preview.zoom.max(1e-6));
        // A drag under way: the label or the text follows the pointer; let go of, it is one
        // undo step.
        if let Some(drag) = self.drawing.view.active_drag.clone() {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let d = p - drag.from;
                let by = DVec2::new(f64::from(d.x), -f64::from(d.y)) / zoom;
                let doc = &mut self.drawing.editor.doc;
                match drag.what {
                    AnnotationRef::Dimension(c) => {
                        let _ = doc.set_placement(c, drag.was + by);
                    }
                    AnnotationRef::Annotation(n) => {
                        if let Some(drift_core::Annotation::Note {
                            text,
                            leaders,
                            style,
                            ..
                        }) = doc.annotation(n).cloned()
                        {
                            let _ = doc.set_annotation(
                                n,
                                drift_core::Annotation::Note {
                                    text,
                                    at: drag.was + by * view.scale,
                                    leaders,
                                    style,
                                },
                            );
                        }
                    }
                }
            }
            if !response.dragged_by(PointerButton::Primary) {
                self.drawing.view.active_drag = None;
                let label = match drag.what {
                    AnnotationRef::Dimension(_) => "Move dimension label",
                    AnnotationRef::Annotation(_) => "Move note",
                };
                self.drawing.editor.commit(label);
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return;
        }
        let frame = view.frame.bounds();
        let inside = |p: egui::Pos2| {
            let at = map.to_world(p);
            at.cmpge(frame.min).all() && at.cmple(frame.max).all()
        };
        let doc = &self.drawing.editor.doc;
        let shown = self.drawing.editor.view_shows(view.id);
        let hit_at = |p: egui::Pos2| {
            inside(p)
                .then(|| sheet_notes::model_annotation_at(painter, doc, &map, &view, &shown, p))
                .flatten()
        };
        // A press on one starts dragging it (picked).
        if response.drag_started_by(PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && let Some(hit) = hit_at(from)
        {
            let was = match hit {
                AnnotationRef::Dimension(c) => {
                    let space = sheet_notes::port_space(&map, &view);
                    doc.placement(c).or_else(|| {
                        let world = doc.constraint(c).map(|k| space.default_offset(doc, k))?;
                        let per = space.label_world(DVec2::ONE).x;
                        (per > 0.0).then(|| world / per)
                    })
                }
                AnnotationRef::Annotation(n) => match doc.annotation(n) {
                    Some(drift_core::Annotation::Note { at, .. }) => Some(*at),
                    _ => None,
                },
            };
            if let Some(was) = was {
                self.pick_in_active_view(Some(hit));
                self.drawing.editor.doc.begin();
                self.drawing.view.active_drag = Some(ActiveDrag {
                    what: hit,
                    from,
                    was,
                });
            }
            return;
        }
        let Some(pos) = crate::release_pos(ui, PointerButton::Primary)
            .or_else(|| response.interact_pointer_pos())
        else {
            return;
        };
        if self.double_clicked(response) {
            if !inside(pos) {
                self.end_active_view();
                return;
            }
            match hit_at(pos) {
                Some(AnnotationRef::Dimension(c)) => self.open_dimension_edit_at(c, pos),
                Some(AnnotationRef::Annotation(n))
                    if matches!(
                        self.drawing.editor.doc.annotation(n),
                        Some(drift_core::Annotation::Note { .. })
                    ) =>
                {
                    self.pick_in_active_view(Some(AnnotationRef::Annotation(n)));
                    self.start_note_edit(NoteTarget::Model(n), false, Some(pos));
                }
                _ => {}
            }
            return;
        }
        if response.clicked_by(PointerButton::Primary) && inside(pos) {
            let hit = hit_at(pos);
            self.pick_in_active_view(hit);
        }
    }

    /// End the activated view: what was picked in it is let go of.
    pub(crate) fn end_active_view(&mut self) {
        if self.drawing.view.active_drag.take().is_some() {
            self.drawing.editor.doc.rollback();
            self.drawing.editor.sync();
        }
        if matches!(
            self.drawing.note_edit.as_ref().map(|e| e.target),
            Some(NoteTarget::Model(_))
        ) {
            self.finish_note_edit();
        }
        if self.drawing.view.sheet_pick == SheetPick::Model {
            self.pick_in_active_view(None);
        }
        self.drawing.view.active_port = None;
    }

    /// Delete the model's dimension or note picked in the activated view: one undo step.
    /// False if none is.
    pub(crate) fn delete_active_view_pick(&mut self) -> bool {
        use drift_core::AnnotationRef;
        let Some(r) = self.active_view_pick() else {
            return false;
        };
        let ed = &mut self.drawing.editor;
        ed.doc.begin();
        let label = match r {
            AnnotationRef::Dimension(c) => {
                ed.doc.remove_constraint(c);
                "Delete dimension"
            }
            AnnotationRef::Annotation(n) => {
                ed.doc.remove_annotation(n);
                "Delete note"
            }
        };
        ed.commit(label);
        self.pick_in_active_view(None);
        true
    }

    /// The sheet with a view activated: its frame outlined, what is picked in it marked, and
    /// what to do, at the top of the canvas.
    pub(crate) fn paint_active_view(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        port: SheetPort,
    ) {
        use drift_core::AnnotationRef;
        let Some((view, map)) = self.active_placed(rect, sheet, port) else {
            return;
        };
        let b = view.frame.bounds();
        let frame = egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max));
        let dark = painter.ctx().theme() == egui::Theme::Dark;
        let accent = theme::accent(dark);
        painter.rect_stroke(
            frame,
            0.0,
            egui::Stroke::new(2.0, accent),
            egui::StrokeKind::Outside,
        );
        // What is picked in it.
        let doc = &self.drawing.editor.doc;
        let space = sheet_notes::port_space(&map, &view);
        let picked = match self.active_view_pick() {
            Some(AnnotationRef::Dimension(c)) => doc
                .constraint(c)
                .and_then(|k| {
                    space.layout_dimension(painter, doc, Some(c), k, space.placement(doc, c))
                })
                .map(|d| d.text_rect),
            Some(AnnotationRef::Annotation(n)) => space
                .layout_annotations(painter, doc)
                .into_iter()
                .find(|l| l.id == n)
                .and_then(|l| l.text.map(|t| t.rect)),
            None => None,
        };
        if let Some(r) = picked {
            painter.rect_stroke(
                r.expand(3.0),
                2.0,
                egui::Stroke::new(1.5, accent),
                egui::StrokeKind::Outside,
            );
        }
        let text = if self.drawing.editor.view_shows(view.id).is_empty() {
            format!(
                "{} activated: it shows none of the model's dimensions and notes (its \
                 Dimensions and Notes are off, or there are none) · Esc or a click outside \
                 it to finish",
                view.title()
            )
        } else {
            format!(
                "{} activated: pick, drag or double-click its dimensions and notes · Esc or a \
                 click outside it to finish",
                view.title()
            )
        };
        let n = theme::neutrals(dark);
        let galley =
            painter.layout_no_wrap(text, egui::FontId::proportional(theme::size::BODY), n.text);
        let at = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 12.0);
        let back = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(12.0, 6.0));
        painter.rect_filled(back, theme::radius::MENU, n.raised);
        painter.rect_stroke(
            back,
            theme::radius::MENU,
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
        painter.galley(at, galley, n.text);
    }

    /// The sheet's right-click menu entries for the model's annotations: the one under the
    /// pointer, and the picked view's.
    pub(crate) fn bring_menu(&mut self, ui: &mut egui::Ui) {
        let mut act = None;
        if let Some((port, r)) = self.drawing.view.sheet_model_hit {
            let what = match r {
                drift_core::AnnotationRef::Dimension(_) => "dimension",
                drift_core::AnnotationRef::Annotation(_) => "note",
            };
            for (how, verb) in [(ToSheet::Move, "Move"), (ToSheet::Copy, "Copy")] {
                if ui
                    .button(format!("{verb} this {what} onto the sheet"))
                    .clicked()
                {
                    act = Some((Some((port, r)), how));
                }
            }
            ui.separator();
        }
        let count = self.view_annotation_count();
        for (how, verb) in [(ToSheet::Move, "Move"), (ToSheet::Copy, "Copy")] {
            if ui
                .add_enabled(
                    count > 0,
                    egui::Button::new(format!(
                        "{verb} the view's notes and dimensions onto the sheet ({count})"
                    )),
                )
                .clicked()
            {
                act = Some((None, how));
            }
        }
        ui.separator();
        let Some((one, how)) = act else {
            return;
        };
        ui.close();
        match one {
            Some((port, r)) => {
                if let Some(sheet) = self.current_sheet() {
                    self.bring_onto_sheet(sheet, port, &[r], how);
                }
            }
            None => self.bring_view_annotations(how),
        }
        self.drawing.view.sheet_model_hit = None;
    }

    /// Give up a drag of a sheet annotation in progress: it goes back to where it was, and
    /// no undo step is made. Copies held by the pointer are let go. Returns whether one was
    /// in progress.
    pub(crate) fn cancel_sheet_annotation_drag(&mut self) -> bool {
        if self.drawing.view.sheet_grab.take().is_some()
            || self.cancel_sheet_leader()
            || self.cancel_detail()
        {
            return true;
        }
        if self.drawing.view.sheet_anno_drag.take().is_none() {
            return false;
        }
        self.drawing.editor.doc.rollback();
        self.drawing.editor.sync();
        true
    }

    /// The annotation of `layouts` under `pos`: the topmost (drawn last).
    fn sheet_annotation_at(layouts: &[SheetLayout], pos: egui::Pos2) -> Option<SheetAnnotationId> {
        layouts.iter().rev().find(|l| l.hit(pos)).map(|l| l.id)
    }

    /// Picking and dragging the sheet's annotations with the Select tool. Returns true when
    /// the pointer is theirs this frame, so the views under it are left alone.
    pub(crate) fn sheet_annotation_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        id: SheetId,
        layouts: &[SheetLayout],
    ) -> bool {
        // A view being moved or a box being dragged goes on undisturbed.
        if self.drawing.view.view_drag.is_some() || self.drawing.view.view_box.is_some() {
            return false;
        }
        // While a note is typed, a click on the sheet is the typing's (it moves the caret,
        // or finishes).
        if self.typing_sheet_note()
            && (response.clicked() || response.drag_started() || response.dragged())
        {
            return true;
        }
        let zoom = f64::from(self.drawing.view.preview.zoom);
        if response.drag_started_by(PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && let Some(hit) = Self::sheet_annotation_at(layouts, from)
            && let Some(was) = self.drawing.editor.doc.sheet_annotation(id, hit).cloned()
        {
            let label = label_now(
                &self.drawing.editor.doc,
                &was,
                layouts.iter().find(|l| l.id == hit),
            );
            // One of several things picked takes them all along.
            let picked = self.picked_sheet_annotations();
            let (mut annos, mut views) = (Vec::new(), Vec::new());
            if picked.contains(&hit)
                && let Some(sheet) = self.drawing.editor.doc.sheet(id)
            {
                views = self.picked_placed(sheet);
                if picked.len() > 1 || !views.is_empty() {
                    let moving: Vec<usize> = views.iter().map(|(i, _)| *i).collect();
                    annos = self.annotations_to_move(sheet, layouts, &moving);
                }
            }
            if annos.is_empty() && views.is_empty() {
                self.pick_sheet_annotation(Some(hit));
            }
            self.drawing.view.sheet_anno_drag = Some(AnnoDrag {
                sheet: id,
                id: hit,
                was,
                from,
                label,
                annos,
                views,
            });
            self.drawing.editor.doc.begin();
        }
        if let Some(drag) = self.drawing.view.sheet_anno_drag.clone() {
            if let Some(pos) = response.interact_pointer_pos() {
                let d = pos - drag.from;
                let by = DVec2::new(f64::from(d.x), -f64::from(d.y)) / zoom;
                if drag.annos.is_empty() && drag.views.is_empty() {
                    let to = moved(&drag.was, by, drag.label);
                    // (Refused only if it isn't there any more: then it stays as it was.)
                    let _ = self
                        .drawing
                        .editor
                        .doc
                        .set_sheet_annotation(drag.sheet, drag.id, to);
                } else {
                    // Views stay inside the border (Ctrl: anywhere).
                    let free = ui.input(|i| i.modifiers.command);
                    let by = match self.drawing.editor.doc.sheet(drag.sheet) {
                        Some(sheet) if !free => Self::contained_move(sheet, &drag.views, by),
                        _ => by,
                    };
                    self.place_moved(drag.sheet, &drag.annos, &drag.views, by);
                }
            }
            if !response.dragged_by(PointerButton::Primary) {
                self.drawing.view.sheet_anno_drag = None;
                let label = match drag.was {
                    _ if !drag.views.is_empty() => "Move on sheet",
                    _ if drag.annos.len() > 1 => "Move sheet annotations",
                    SheetAnnotation::Note { .. } => "Move sheet note",
                    SheetAnnotation::Dimension { .. } => "Move sheet dimension",
                };
                self.drawing.editor.commit(label);
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return true;
        }
        let over = response
            .hover_pos()
            .and_then(|p| Self::sheet_annotation_at(layouts, p));
        self.drawing.view.sheet_anno_hover = over;
        let primary = response.clicked_by(PointerButton::Primary);
        let secondary = response.clicked_by(PointerButton::Secondary);
        if (primary || secondary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            match Self::sheet_annotation_at(layouts, pos) {
                Some(hit) => {
                    let mods = ui.input(|i| i.modifiers);
                    if primary && (mods.shift || mods.command) {
                        self.toggle_sheet_annotation(hit);
                        return true;
                    }
                    // A right-click on one of several picked keeps them all.
                    if primary || !self.picked_sheet_annotations().contains(&hit) {
                        self.pick_sheet_annotation(Some(hit));
                    }
                    // On one of a note's leaders: that leader is picked too (Delete removes it).
                    self.drawing.view.sheet_leader =
                        crate::app::sheet_leaders::sheet_leader_at(layouts, hit, pos)
                            .map(|k| (hit, k));
                    self.show_panel(crate::dock::Panel::Inspector);
                    // A double-click on a note: its text, typed on the sheet.
                    if self.double_clicked(response)
                        && matches!(
                            self.drawing.editor.doc.sheet_annotation(id, hit),
                            Some(SheetAnnotation::Note { .. })
                        )
                    {
                        self.start_note_edit(NoteTarget::Sheet(id, hit), false, Some(pos));
                    }
                    return true;
                }
                // Off every annotation: the pick goes to what the click is on (a view, or
                // the paper), which the views' own input decides.
                // (Shift or Ctrl/⌘ keeps it, and adds what the click is on.)
                None if primary && ui.input(|i| i.modifiers.shift || i.modifiers.command) => {}
                None if self.drawing.view.sheet_pick == SheetPick::Annotation => {
                    self.pick_sheet_annotation(None);
                }
                None => {}
            }
        }
        if over.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            return true;
        }
        false
    }

    /// The viewport the tool in hand sees the model through, for a pointer at `paper`: the
    /// one a Dimension tool's first pick was made in while it has one (its label may be
    /// placed outside the view's frame), else the one under the pointer.
    fn sheet_tool_viewport(
        &mut self,
        sheet: &Sheet,
        paper: DVec2,
    ) -> Option<(SheetPort, PlacedView)> {
        let held = self
            .drawing
            .view
            .sheet_tool_port
            .filter(|_| self.tool.is_busy() && self.tool.kind() == ToolKind::Dimension);
        // The viewport a pick was made through is gone, moved or shows another view (an
        // undo, the Inspector): the pick is let go rather than finished through another.
        if held.is_some_and(|port| port.index_on(sheet).is_none()) {
            self.tool_cancel();
            self.drawing.view.sheet_tool_port = None;
            self.status_next = Some("The view changed: pick again".to_owned());
        }
        let doc = &self.drawing.editor.doc;
        let placed = |i: usize| {
            let p = sheet.viewports.get(i)?;
            Some((
                SheetPort::of(sheet, i)?,
                PlacedView::new(p.view, doc.view(p.view)?, p),
            ))
        };
        let locked = self
            .drawing
            .view
            .sheet_tool_port
            .filter(|_| self.tool.is_busy() && self.tool.kind() == ToolKind::Dimension)
            .and_then(|port| placed(port.index_on(sheet)?));
        let found =
            locked.or_else(|| sheet_notes::port_at(doc, sheet, paper).and_then(|(i, _)| placed(i)));
        self.drawing.view.sheet_tool_port = found.as_ref().map(|(port, _)| *port);
        found
    }

    /// The Note or Dimension tool on the sheet: the pointer is mapped through the viewport
    /// under it and the tool picks in the model as it does there; what it makes is the
    /// sheet's.
    pub(crate) fn sheet_tool_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
    ) {
        let Some(pos) = response.hover_pos().or(response.interact_pointer_pos()) else {
            // (Off the canvas nothing is under the pointer.)
            self.drawing.editor.hovered = None;
            self.drawing.editor.hovered_midpoint = None;
            return;
        };
        // While a note is typed, a click on the sheet is the typing's (it moves the caret,
        // or finishes); it places nothing.
        if self.typing_sheet_note()
            && (response.clicked() || response.drag_started() || response.dragged())
        {
            return;
        }
        let map = self.paper_map(rect);
        let paper = map.to_world(pos);
        let port = self.sheet_tool_viewport(sheet, paper);
        // Through a view: the model point there, picked within the same few pixels as in
        // the model. Off every view the model position means nothing; the paper's stands in.
        let (world, tolerance) = match &port {
            Some((_, v)) => (v.to_world(paper), PICK_RADIUS * v.scale / map.camera.scale),
            None => (paper, PICK_RADIUS / map.camera.scale),
        };
        let mut pointer = Pointer::new(world, tolerance);
        pointer.relations = false;
        pointer.units = self.drawing.editor.doc.units();
        let (shift, command, alt) =
            ui.input(|i| (i.modifiers.shift, i.modifiers.command, i.modifiers.alt));
        (pointer.shift, pointer.command, pointer.alt) = (shift, command, alt);
        if port.is_some() && !alt && self.tool.wants_snap() {
            let ed = &self.drawing.editor;
            let tool = &self.tool;
            pointer.snap = ed.sketch_snap(
                world,
                SnapOptions {
                    tolerance,
                    grid: None,
                    from: None,
                },
                |e| tool.snap_excludes(ed, e),
            );
        }
        // Set for the tool's own handling only, so nothing made in the model is ever
        // mistaken for the sheet's.
        let on = OnSheet {
            sheet: id,
            viewport: port.as_ref().map(|(port, _)| *port),
            paper,
        };
        let mods = Modifiers {
            shift,
            command,
            alt,
        };
        let primary = response.clicked_by(PointerButton::Primary);
        let secondary = response.clicked_by(PointerButton::Secondary);
        self.drawing.editor.on_sheet = Some(on);
        self.tool_input(Input::Hover(pointer));
        if primary {
            // A note just placed and left empty goes before this click makes anything, so
            // it is taken back in its own step and not in the next note's.
            if self.picked_sheet_annotation().is_some() {
                self.pick_sheet_annotation(None);
            }
            self.tool_input(Input::Click(pointer, mods));
        } else if secondary {
            self.with_tool(|tool, ed| tool.secondary_click(ed));
        }
        self.drawing.editor.on_sheet = None;
        self.drawing.view.pointer = Some(pointer);
        self.drawing.editor.sync();
        // What it just made is picked; a note's text is typed on the sheet, straight away.
        if let Some(made) = self.drawing.editor.out.new_sheet_annotation.take() {
            self.pick_sheet_annotation(Some(made));
            self.show_panel(crate::dock::Panel::Inspector);
        }
        if let Some(note) = self.drawing.editor.out.pending_sheet_note_edit.take() {
            self.drawing.view.sheet_note_placed = Some(note);
            self.start_note_edit(NoteTarget::Sheet(id, note), true, None);
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    /// Over the sheet as drawn: the picked and hovered annotations in the pick colours, the
    /// note being typed with its caret, and what the tool in hand is about to make.
    pub(crate) fn paint_sheet_annotations(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        layouts: &[SheetLayout],
        dark: bool,
    ) {
        let colors = AnnotationColors::new(dark);
        let picked = self.picked_sheet_annotations();
        let hovered = self
            .drawing
            .view
            .sheet_anno_hover
            .filter(|_| !self.sheet_tool());
        for l in layouts {
            let state = if picked.contains(&l.id) {
                AnnotationState::Selected
            } else if Some(l.id) == hovered {
                AnnotationState::Hovered
            } else {
                continue;
            };
            // What it measures or points at, seen through its views.
            if let Some(a) = sheet.annotations.get(&l.id) {
                self.paint_tied_geometry(painter, rect, sheet, a, dark);
            }
            l.paint(painter, state, &colors);
        }
        self.paint_sheet_leaders(painter, rect, layouts, dark);
        self.paint_sheet_grab(painter, rect, dark);
        let ctx = painter.ctx().clone();
        self.sheet_note_editor(&ctx, painter, rect, layouts);
        // A driving dimension's value, opened on the sheet (#426).
        let now = ctx.input(|i| i.time);
        self.dimension_editor(&ctx, &[], now);
        if !self.sheet_tool() {
            return;
        }
        self.paint_paper_line(painter, &self.paper_map(rect), dark);
        let doc = &self.drawing.editor.doc;
        let map = self.paper_map(rect);
        let accent = theme::accent(dark);
        let port = self.drawing.view.sheet_tool_port.and_then(|port| {
            let p = sheet.viewports.get(port.index_on(sheet)?)?;
            Some(PlacedView::new(p.view, doc.view(p.view)?, p))
        });
        // The view the tool is picking in.
        if let Some(v) = &port {
            let b = v.frame.bounds();
            let frame = egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max));
            painter.rect_stroke(
                frame,
                0.0,
                egui::Stroke::new(1.0, accent.gamma_multiply(0.6)),
                egui::StrokeKind::Outside,
            );
        }
        let Some(pointer) = self.drawing.view.pointer else {
            return;
        };
        // What the tool has picked, and what is under the pointer: drawn over the view.
        if let Some(v) = &port {
            let through = sheet_notes::port_map(&map, v);
            let clip = view_clip(painter, &map, v);
            let ed = &self.drawing.editor;
            let lit = ed
                .highlight
                .iter()
                .copied()
                .chain(ed.hovered)
                .chain(ed.hovered_midpoint)
                .chain(pointer.snapped_point());
            for e in lit {
                paint_entity(&painter.with_clip_rect(clip), &through, doc, e, accent);
            }
            if let Some(shape) = self.tool.sheet_hover_shape() {
                self.paint_lit_shape(painter, &map, v, shape, dark);
            }
            // A dimension being placed, as it will sit.
            if let Some((c, offset)) = self.tool.pending_dimension(ed, Some(&pointer)) {
                let own = DimOwn {
                    style: doc.draft_style(),
                    note: Default::default(),
                };
                let n = if v.scale.is_finite() && v.scale > 0.0 {
                    v.scale
                } else {
                    1.0
                };
                if let Some((layout, space)) = sheet_notes::layout_sheet_dimension(
                    painter,
                    doc,
                    &map,
                    v,
                    &c,
                    Some(offset / n),
                    &own,
                ) {
                    space.paint_dimension(painter, &layout, AnnotationState::Preview, &colors);
                }
            }
        }
        // A note's leaders so far, from their tips to the pointer.
        let to = match &port {
            Some(v) => map.to_screen(v.to_paper(pointer.raw)),
            None => map.to_screen(pointer.raw),
        };
        for t in self.tool.sheet_targets() {
            let tip = t
                .viewport
                .and_then(|port| {
                    let p = sheet.viewports.get(port.index_on(sheet)?)?;
                    let v = PlacedView::new(p.view, doc.view(p.view)?, p);
                    Some(v.to_paper(doc.anchor_pos(&t.to)?))
                })
                .map(|p| map.to_screen(p));
            if let Some(tip) = tip {
                painter.line_segment([tip, to], egui::Stroke::new(1.0, accent));
                painter.circle_filled(tip, 3.0, accent);
            }
        }
    }

    /// What a sheet note's leader is tied to, in words.
    fn leader_goes(&self, sheet: SheetId, l: &drift_core::SheetLeader) -> String {
        let doc = &self.drawing.editor.doc;
        let view = l
            .port
            .and_then(|port| doc.port_view(doc.sheet(sheet)?, port));
        match view {
            None => "To the paper".to_owned(),
            Some(v) => match l.leader.to {
                drift_core::Anchor::Free(_) => format!("Spot in {}", v.title()),
                _ => format!("Tied in {}", v.title()),
            },
        }
    }

    /// The model geometry `a` is tied to, lit in the views it is tied through.
    fn paint_tied_geometry(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        a: &SheetAnnotation,
        dark: bool,
    ) {
        let doc = &self.drawing.editor.doc;
        let map = self.paper_map(rect);
        for (port, e) in tied_geometry(a) {
            if let Some(v) = doc.port_view(sheet, port) {
                let painter = painter.with_clip_rect(view_clip(painter, &map, &v));
                let through = sheet_notes::port_map(&map, &v);
                paint_entity(&painter, &through, doc, e, theme::accent(dark));
            }
        }
    }

    /// What the tool in hand does on the sheet, at the top of the canvas.
    pub(crate) fn paint_sheet_tool_hint(&self, painter: &egui::Painter, rect: egui::Rect) {
        if !self.sheet_tool() {
            return;
        }
        let busy = self.tool.is_busy();
        let hint;
        let text = match self.tool.kind() {
            ToolKind::Measure => {
                hint = format!("Measure · {} · Esc for Select", self.tool.hint());
                &hint
            }
            ToolKind::Dimension if busy => {
                "Click where the dimension goes, or another point or line · Esc cancels"
            }
            ToolKind::Dimension => {
                "Sheet dimension: click a line, circle or arc inside a view, or two points · \
                 Esc for Select"
            }
            _ if busy => {
                "Click where the text goes · Shift+click more geometry for more leaders · \
                 Esc cancels"
            }
            _ => {
                "Sheet note: click the paper, or geometry inside a view first for a leader \
                 (Alt+click: to that spot) · Esc for Select"
            }
        };
        Self::paint_sheet_hint(painter, rect, text);
    }

    /// What to do next, at the top of the sheet.
    pub(crate) fn paint_sheet_hint(painter: &egui::Painter, rect: egui::Rect, text: &str) {
        let dark = painter.ctx().theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        let galley = painter.layout_no_wrap(
            text.to_owned(),
            egui::FontId::proportional(theme::size::BODY),
            n.text,
        );
        // (Under the paper's own label at the canvas's top left.)
        let at = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 44.0);
        let back = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(12.0, 6.0));
        painter.rect_filled(back, theme::radius::MENU, n.raised);
        painter.rect_stroke(
            back,
            theme::radius::MENU,
            egui::Stroke::new(1.0, theme::accent(dark)),
            egui::StrokeKind::Inside,
        );
        painter.galley(at, galley, n.text);
    }

    /// Write a changed annotation back: one undo step, or (typing) merged into the step the
    /// same annotation's typing began.
    fn update_sheet_annotation(
        &mut self,
        sheet: SheetId,
        id: SheetAnnotationId,
        a: SheetAnnotation,
        typing: bool,
    ) {
        let doc = &self.drawing.editor.doc;
        if doc.sheet_annotation(sheet, id).is_none_or(|was| *was == a) {
            return;
        }
        let label = match (&a, typing) {
            (SheetAnnotation::Note { .. }, true) => "Edit sheet note text",
            (SheetAnnotation::Note { .. }, false) => "Edit sheet note",
            (SheetAnnotation::Dimension { .. }, true) => "Edit sheet dimension text",
            (SheetAnnotation::Dimension { .. }, false) => "Edit sheet dimension",
        };
        self.drawing.editor.doc.begin();
        if self
            .drawing
            .editor
            .doc
            .set_sheet_annotation(sheet, id, a)
            .is_err()
        {
            self.drawing.editor.doc.rollback();
            return;
        }
        let tx = self.drawing.editor.doc.commit(label);
        let same = self.drawing.view.sheet_note_typing == Some(id)
            && self.drawing.editor.history.undo_label() == Some(label);
        if typing && same {
            self.drawing.editor.history.merge_into_last(tx);
        } else {
            self.drawing.editor.history.push(tx);
        }
        self.drawing.view.sheet_note_typing = typing.then_some(id);
        self.drawing.editor.sync();
    }

    /// The Inspector for the picked sheet annotation: its text, how it is set, and Delete.
    pub(crate) fn sheet_annotation_inspector(&mut self, ui: &mut egui::Ui, label: &str) {
        let Some((sheet, id)) = self.picked_sheet_annotation() else {
            return;
        };
        let Some(original) = self.drawing.editor.doc.sheet_annotation(sheet, id).cloned() else {
            return;
        };
        let mut a = original.clone();
        let mut typing = false;
        let scale_text = |doc: &drift_core::Document, a: &SheetAnnotation| {
            let s = doc.sheet(sheet)?;
            let port = a.ports().first().copied()?;
            let v = doc.port_view(s, port)?;
            Some(format!(
                "{} · {}",
                v.title(),
                drift_core::sheets::scale_label(v.scale, !doc.units().length.is_metric())
            ))
        };
        let through = scale_text(&self.drawing.editor.doc, &a);
        let draft = self.drawing.editor.doc.draft_style();
        // Where each of a note's leaders goes, and what its row asked for.
        let goes: Vec<String> = match &a {
            SheetAnnotation::Note { leaders, .. } => {
                leaders.iter().map(|l| self.leader_goes(sheet, l)).collect()
            }
            SheetAnnotation::Dimension { .. } => Vec::new(),
        };
        let picked_leader = self.picked_sheet_leader().map(|(_, _, k)| k);
        let mut aim: Option<Option<usize>> = None;
        let mut remove = None;
        crate::app::panels::title(ui, None, a.type_name(), &format!("On {label}"));
        match &mut a {
            SheetAnnotation::Note {
                text,
                leaders,
                style,
                ..
            } => {
                let field = crate::theme::field(
                    ui,
                    egui::TextEdit::multiline(text)
                        .id_salt("sheet-note-text")
                        .hint_text("Type the note")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.drawing.view.focus_sheet_note) {
                    field.request_focus();
                }
                typing |= field.changed();
                ui.add_space(6.0);
                egui::Grid::new("sheet-note-style")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Text height");
                        let mut h = style.height.unwrap_or(draft.text_height);
                        let unit = self.drawing.editor.doc.units().text_size_unit();
                        if crate::theme::text_size(ui, 90.0, &mut h, unit, 0.5..=100.0, false)
                            .on_hover_text("The height of its capitals on the paper")
                            .changed()
                        {
                            style.height = Some(h);
                        }
                        ui.end_row();
                        ui.label("Align");
                        ui.horizontal(|ui| {
                            for al in TextAlign::ALL {
                                ui.selectable_value(&mut style.align, al, theme::us(al.label()));
                            }
                        });
                        ui.end_row();
                        ui.label("Frame");
                        egui::ComboBox::from_id_salt("sheet-note-frame")
                            .icon(crate::theme::combo_icon)
                            .selected_text(style.frame.label())
                            .show_ui(ui, |ui| {
                                for f in NoteFrame::ALL {
                                    ui.selectable_value(&mut style.frame, f, f.label());
                                }
                            });
                        ui.end_row();
                        ui.label("Style");
                        ui.horizontal(|ui| {
                            crate::theme::checkbox(ui, &mut style.bold, "Bold");
                            crate::theme::checkbox(ui, &mut style.italic, "Italic");
                        });
                        ui.end_row();
                        ui.label("Background");
                        crate::theme::checkbox(ui, &mut style.mask, "Fill background")
                            .on_hover_text(
                                "Opaque: paper behind the text, so it reads over lines and hatches",
                            );
                        ui.end_row();
                        if !leaders.is_empty() {
                            ui.label("Leader end");
                            let mut end = leaders[0].leader.end;
                            egui::ComboBox::from_id_salt("sheet-note-end")
                                .icon(crate::theme::combo_icon)
                                .selected_text(end.label())
                                .show_ui(ui, |ui| {
                                    for e in LeaderEnd::ALL {
                                        ui.selectable_value(&mut end, e, e.label());
                                    }
                                });
                            for l in leaders.iter_mut() {
                                l.leader.end = end;
                            }
                            ui.end_row();
                        }
                    });
                theme::section(ui, "Leaders");
                for (k, goes) in goes.iter().enumerate() {
                    let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                    let layout = egui::Layout::right_to_left(egui::Align::Center);
                    ui.allocate_ui_with_layout(row, layout, |ui| {
                        let tip = "Remove this leader (the text stays)";
                        if theme::delete_button(ui, "×", tip).clicked() {
                            remove = Some(k);
                        }
                        if ui
                            .button("Re-attach")
                            .on_hover_text("Then click what it points to, in any view")
                            .clicked()
                        {
                            aim = Some(Some(k));
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let name = format!("{}  {goes}", k + 1);
                            let on = picked_leader == Some(k);
                            let row = egui::Button::selectable(on, name).truncate();
                            if ui.add(row).clicked() {
                                self.drawing.view.sheet_leader = Some((id, k));
                            }
                        });
                    });
                }
                if ui
                    .button("Add leader")
                    .on_hover_text(
                        "Then click what it points to, in any view. Or drag from a + beside \
                         the note's text",
                    )
                    .clicked()
                {
                    aim = Some(None);
                }
                ui.label(
                    egui::RichText::new(
                        "On the sheet: drag a + beside the text to add one, a leader's square \
                         end to re-attach it (Alt: exactly there); click a leader and press \
                         Delete to remove it.",
                    )
                    .small()
                    .weak(),
                );
            }
            SheetAnnotation::Dimension { note, look, .. } => {
                if let Some(through) = &through {
                    ui.label(egui::RichText::new(format!("Measures through {through}")).weak());
                }
                ui.label(
                    egui::RichText::new(
                        "A reference dimension: it reads the model's true size and never \
                         holds it.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(6.0);
                egui::Grid::new("sheet-dim-text")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        for (name, field, hint) in [
                            ("Prefix", &mut note.prefix, "4×"),
                            ("Suffix", &mut note.suffix, "TYP"),
                            ("Below", &mut note.below, "TO FACE OF STUD"),
                            ("Text", &mut note.text, "instead of the value"),
                        ] {
                            ui.label(name);
                            typing |= crate::theme::field(
                                ui,
                                egui::TextEdit::singleline(field)
                                    .hint_text(hint)
                                    .desired_width(150.0),
                            )
                            .changed();
                            ui.end_row();
                        }
                        ui.label("Text height");
                        let mut h = look.text_height.unwrap_or(draft.text_height);
                        let unit = self.drawing.editor.doc.units().text_size_unit();
                        if crate::theme::text_size(ui, 90.0, &mut h, unit, 0.5..=100.0, false)
                            .changed()
                        {
                            look.text_height = Some(h);
                        }
                        ui.end_row();
                        ui.label("Arrows");
                        let mut arrow = look.arrow.unwrap_or(draft.arrow);
                        egui::ComboBox::from_id_salt("sheet-dim-arrow")
                            .icon(crate::theme::combo_icon)
                            .selected_text(arrow.label())
                            .show_ui(ui, |ui| {
                                for s in ArrowStyle::ALL {
                                    ui.selectable_value(&mut arrow, s, s.label());
                                }
                            });
                        if arrow != look.arrow.unwrap_or(draft.arrow) {
                            look.arrow = Some(arrow);
                        }
                        ui.end_row();
                    });
                if !look.is_empty()
                    && ui
                        .button("Follow the drawing's style")
                        .on_hover_text("Drop this dimension's own text height and arrows")
                        .clicked()
                {
                    *look = Default::default();
                }
            }
        }
        ui.add_space(16.0);
        let delete = theme::danger_button(ui, "Delete")
            .on_hover_text("Delete it from this sheet (Delete)")
            .clicked();
        if delete {
            self.delete_picked_sheet_annotation();
        } else if a != original {
            self.update_sheet_annotation(sheet, id, a, typing);
        }
        if let Some(k) = remove {
            self.remove_sheet_leader(sheet, id, k);
        }
        if let Some(leader) = aim {
            let now = ui.input(|i| i.time);
            self.aim_sheet_leader(sheet, id, leader, now);
        }
        ui.add_space(10.0);
    }
}

/// The model geometry `a` is tied to, and the viewport each is seen through.
pub(crate) fn tied_geometry(
    a: &SheetAnnotation,
) -> Vec<(drift_core::PortId, drift_core::EntityId)> {
    match a {
        SheetAnnotation::Note { leaders, .. } => leaders
            .iter()
            .filter_map(|l| Some((l.port?, l.leader.to.entity()?)))
            .collect(),
        SheetAnnotation::Dimension { port, measure, .. } => {
            measure.entities().map(|e| (*port, e)).collect()
        }
    }
}

/// A view's frame on screen, as far as `painter` draws.
pub(crate) fn view_clip(painter: &egui::Painter, map: &ScreenMap, v: &PlacedView) -> egui::Rect {
    let b = v.frame.bounds();
    egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max))
        .intersect(painter.clip_rect())
}

/// A model entity drawn through a view's map on the sheet, to show what a tool picked or is
/// over there.
fn paint_entity(
    painter: &egui::Painter,
    map: &ScreenMap,
    doc: &drift_core::Document,
    e: drift_core::EntityId,
    color: egui::Color32,
) {
    if let Some(shape) = doc.shape(e) {
        paint_shape(painter, map, shape, color);
    }
}

/// [`paint_entity`], by its shape.
pub(crate) fn paint_shape(
    painter: &egui::Painter,
    map: &ScreenMap,
    shape: Shape,
    color: egui::Color32,
) {
    let stroke = egui::Stroke::new(2.0, color);
    let s = |p: DVec2| map.to_screen(p);
    match shape {
        Shape::Point(p) => {
            painter.circle_filled(s(p), 4.0, color);
        }
        Shape::Line { a, b } => {
            painter.line_segment([s(a), s(b)], stroke);
        }
        shape => {
            // Any curve, as a run of short lines (within half a point of it on screen).
            let points: Vec<egui::Pos2> = shape
                .flatten(0.5 / map.camera.scale)
                .into_iter()
                .map(s)
                .collect();
            if points.len() > 1 {
                painter.add(egui::Shape::line(points, stroke));
            }
        }
    }
}
