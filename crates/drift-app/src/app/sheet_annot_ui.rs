//! A sheet's own annotations on the sheet canvas (#432): the Note and Dimension tools
//! working there, and picking, dragging, editing and deleting what they made.

use crate::app::note_look::{TYPED_ANGLE, TYPED_SPACING};
use crate::app::placement_ui::{NamesView, Placement, reads_row};
use drift_core::{
    DVec2, LeaderEnd, PlacedView, Sheet, SheetAnnotation, SheetAnnotationId, SheetId,
};
use drift_edit::sheet_annotations::{Now, OnSheet, SheetPort, ToSheet, moved};
use eframe::egui::{self, PointerButton};

use crate::annotations::{AnnotationColors, AnnotationState, DimOwn};
use crate::app::drafting_ui::{StyleRows, style_rows, tolerance_rows};
use crate::app::note_ui::{LeaderRow, NoteTarget, leader_rows};
use crate::app::sheet_editor::SheetPick;
use crate::app::sheet_inspector::{leader_end_menu, sheet_note_rows};
use crate::app::sheet_select::{AnnoMove, now_of};
use crate::overlay::ScreenMap;
use crate::sheet_notes::{self, SheetLayout};
use crate::*;

/// The width of a leader's own end menu in its row of the Inspector.
const LEADER_END_WIDTH: f32 = 84.0;
/// How near the standing message at the foot of a sheet the pointer comes before the
/// message steps aside.
const TOAST_ASIDE: f32 = 12.0;

/// A sheet annotation being dragged: a note's text, or a dimension's label.
#[derive(Clone, Debug)]
pub(crate) struct AnnoDrag {
    pub sheet: SheetId,
    pub id: SheetAnnotationId,
    /// As it was when the drag began.
    pub was: SheetAnnotation,
    /// Where the drag began (screen).
    pub from: egui::Pos2,
    /// How it was on its sheet when the drag began: a dimension's label, the scale a cloud is
    /// seen at.
    pub now: Now,
    /// It is a cloud held by its tag, which moves alone.
    pub tag: bool,
    /// When it is one of several things picked, everything that moves: the annotations
    /// (itself among them) and the views. Both empty: it moves alone.
    pub annos: Vec<AnnoMove>,
    pub views: Vec<(usize, PlacedView)>,
    /// A linear dimension's label taken alone by its text (#780): its dimension line and
    /// its text's middle on screen when the drag began, and its text size.
    pub alone: Option<([egui::Pos2; 2], egui::Pos2, f32)>,
    /// A note's text on the paper when the drag began (mm): what lines up as it moves.
    pub text: Option<drift_core::Bounds>,
    /// Whether `annos` is its chain, taken along by a drag of its line (not what is
    /// picked).
    pub chain: bool,
}

/// A pen for what is drawn over the page as it is on it: lines with a weight of their own as wide
/// as the page has them at `zoom` (points to the mm).
pub(crate) fn page_pen(painter: &egui::Painter, zoom: f32) -> crate::annotations::LinesPen<'_> {
    crate::annotations::LinesPen {
        inner: painter,
        lines: crate::annotations::Lines::Page(zoom),
    }
}

/// Whether a note `a` has another value of its text's than it had (`was`).
fn set<T: PartialEq>(
    was: Option<&SheetAnnotation>,
    a: &SheetAnnotation,
    of: fn(&drift_core::NoteStyle) -> T,
) -> bool {
    match (was, a) {
        (
            Some(SheetAnnotation::Note { style: was, .. }),
            SheetAnnotation::Note { style: now, .. },
        ) => of(was) != of(now),
        _ => false,
    }
}

impl DriftApp {
    /// `by` (paper mm) for a chain dragged by one of its dimensions, snapped so that
    /// dimension's line comes level with a parallel dimension's that isn't of the chain;
    /// the guide is set to match.
    fn snap_chain_move(&mut self, drag: &AnnoDrag, by: DVec2, rect: egui::Rect) -> DVec2 {
        self.drawing.view.sheet_dim_guide = None;
        let doc = &self.drawing.editor.doc;
        let (Some(from), Some(sheet)) = (drag.now.label, doc.sheet(drag.sheet)) else {
            return by;
        };
        if !matches!(drag.was, SheetAnnotation::Dimension { .. }) {
            return by;
        }
        let moving: Vec<SheetAnnotationId> = drag.annos.iter().map(AnnoMove::id).collect();
        let paper = self.paper_map(rect);
        let (snapped, guide) = crate::app::dim_align::snap_sheet_label(
            doc,
            sheet,
            drag.id,
            &moving,
            from + drag.now.turn.undo(by),
            &paper,
        );
        self.drawing.view.sheet_dim_guide = guide;
        drag.now.turn.apply(snapped - from)
    }

    /// A row of the sheet's dimensions just finished by the Dimension tool, picked together
    /// so a drag of one moves them all (#782).
    pub(crate) fn pick_sheet_row(&mut self) {
        let Some((sheet, row)) = self.drawing.editor.out.sheet_row.take() else {
            return;
        };
        if self.current_sheet() == Some(sheet) {
            self.pick_sheet_annotations(row.into_iter().collect());
        }
    }

    /// A sheet dimension whose label is dragged alone by its text to `pos` (#780): near its
    /// line (`line`, on screen) it goes on, slid along it; clear of it, it is off the line
    /// where it is dropped.
    fn label_alone(
        &self,
        drag: &AnnoDrag,
        line: [egui::Pos2; 2],
        text_at: egui::Pos2,
        band: f32,
        pos: egui::Pos2,
        rect: egui::Rect,
    ) -> SheetAnnotation {
        let zoom = f64::from(self.drawing.view.preview.zoom);
        let label = text_at + (pos - drag.from);
        let u = (line[1] - line[0]).normalized();
        let across = (label - line[0]).dot(u.rot90());
        let mut to = drag.was.clone();
        let SheetAnnotation::Dimension { spot, .. } = &mut to else {
            return to;
        };
        if across.abs() <= band {
            // On the line, slid along it as far as the pointer went along it.
            let d = u * (pos - drag.from).dot(u);
            let by = DVec2::new(f64::from(d.x), -f64::from(d.y)) / zoom;
            let mut on = moved(&drag.was, by, drag.now);
            if let SheetAnnotation::Dimension { spot, .. } = &mut on {
                *spot = None;
            }
            return on;
        }
        let paper = self.paper_map(rect);
        *spot = Some(drift_core::LabelSpot {
            at: crate::annotations::spot_of(&paper, line, label),
            leader: spot.is_none_or(|s| s.leader),
        });
        to
    }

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
                turn: Default::default(),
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
            .filter(|a| {
                let doc = &self.drawing.editor.doc;
                let on = doc.sheet(sheet);
                on.is_some_and(|s| crate::sheet_clouds::is_drawn(doc, s, a))
            })
            .map(|_| (sheet, id))
    }

    /// Pick an annotation of the sheet shown (or none: the paper).
    pub(crate) fn pick_sheet_annotation(&mut self, id: Option<SheetAnnotationId>) {
        self.drop_empty_sheet_note(id);
        if let Some(id) = id {
            self.remember_words(id);
        }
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
        // (A locked one stays, with the words it had.)
        if self.say_locked(sheet, &[id].into()) {
            let last = self.drawing.editor.history.undo_label();
            let typed = self.drawing.view.sheet_note_typing == Some(id)
                && last == Some("Edit sheet note text");
            self.give_words_back(sheet, id, typed);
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
        if self.say_locked(sheet, &[id].into()) {
            return true;
        }
        self.drawing.editor.delete_sheet_annotation(sheet, id);
        self.drawing.view.sheet_annotation = None;
        self.drawing.view.sheet_pick = SheetPick::Paper;
        true
    }

    // ----- The model's annotations, onto the sheet (#432 part 2) ----------------------------

    /// The picked view of the sheet shown, as a viewport a tool can go through.
    pub(crate) fn picked_port(&self) -> Option<(SheetId, SheetPort)> {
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
        self.picked_port_view()
            .map_or(0, |view| self.view_bringable(&view).len())
    }

    /// The picked view on the sheet, as it is placed there.
    fn picked_port_view(&self) -> Option<drift_core::PlacedView> {
        let (sheet, port) = self.picked_port()?;
        let doc = &self.drawing.editor.doc;
        let sheet = doc.sheet(sheet)?;
        let port = sheet.viewports.get(port.index_on(sheet)?)?;
        Some(drift_core::PlacedView::new(
            port.view,
            doc.view(port.view)?,
            port,
        ))
    }

    /// Whether `view` leaves the model's notes and dimensions off because it is at a scale
    /// other than the annotation scale, which they are laid out for (#426): both its switches off,
    /// at another scale.
    pub(crate) fn view_off_scale(&self, view: &drift_core::PlacedView) -> bool {
        let annotation = self.drawing.editor.doc.draft_style().scale;
        !view.dimensions && !view.notes && !drift_core::sheets::same_scale(view.scale, annotation)
    }

    /// What Move and Copy onto sheet bring from `view`: the model's notes and dimensions it
    /// shows, or, for a view that leaves them off at another scale ([`Self::view_off_scale`]),
    /// those it would show.
    fn view_bringable(&self, view: &drift_core::PlacedView) -> Vec<drift_core::AnnotationRef> {
        let could = self.view_off_scale(view);
        self.drawing.editor.placed_shows(view, could)
    }

    /// Bring onto the sheet everything of the model's that the picked view shows (or, at
    /// another scale than the annotation scale, would show): each note and dimension becomes the
    /// sheet's own, where it is in the model. One undo step.
    pub(crate) fn bring_view_annotations(&mut self, how: ToSheet) {
        let Some((sheet, port)) = self.picked_port() else {
            return;
        };
        let Some(view) = self.picked_port_view() else {
            return;
        };
        let items = self.view_bringable(&view);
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
                let shown = self.drawing.editor.placed_shows(&view, false);
                let hit = sheet_notes::model_annotation_at(painter, doc, &map, &view, &shown, pos)?;
                Some((SheetPort::of(sheet, index)?, hit))
            });
    }

    /// A double-click at `pos` on the sheet: on a sheet dimension that measures what a model
    /// dimension drives, or on a driving dimension of the model's seen through a view, that
    /// dimension's value, typed there (#426). Returns true if one opened, or a sheet
    /// dimension that only measures was double-clicked (and the status bar says so), or a
    /// note of the model's seen through a view was (nothing opens: its text is the model's).
    pub(crate) fn sheet_double_click(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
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
            let doc = &self.drawing.editor.doc;
            let chain = crate::app::dim_chain::sheet_chain_of(doc, sheet, layouts, hit);
            // (A radius shown as a diameter, or the other way, is still driven by the
            // model's dimension of that circle.)
            let other = match *measure {
                drift_core::Constraint::Radius { curve, value } => {
                    Some(drift_core::Constraint::Diameter { curve, value })
                }
                drift_core::Constraint::Diameter { curve, value } => {
                    Some(drift_core::Constraint::Radius { curve, value })
                }
                _ => None,
            };
            let driving = doc
                .driving_dimension_measuring(measure)
                .or_else(|| doc.driving_dimension_measuring(&other?));
            match driving {
                // (Its value only: the text round it is the sheet dimension's own, in the
                // Inspector, not the model's.)
                Some(c) => self.open_dimension_edit_at(c, pos, false),
                // One of a chain that drives nothing: the chain is picked.
                None if chain.len() > 1 => {
                    self.status_next = Some(format!(
                        "{} dimensions of the chain picked (they only measure: nothing in \
                         the model drives them)",
                        chain.len()
                    ));
                    self.pick_sheet_chain(hit, chain);
                }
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
        let doc = &self.drawing.editor.doc;
        let map = self.paper_map(rect);
        let hit = sheet_notes::port_at(doc, sheet, map.to_world(pos)).and_then(|(_, view)| {
            let shown = self.drawing.editor.placed_shows(&view, false);
            sheet_notes::model_annotation_at(painter, doc, &map, &view, &shown, pos)
        });
        match hit {
            Some(drift_core::AnnotationRef::Dimension(c)) => {
                self.open_dimension_edit_at(c, pos, true);
                true
            }
            Some(drift_core::AnnotationRef::Annotation(_)) => true,
            _ => false,
        }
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
            for (how, verb) in [(ToSheet::Move, "Move"), (ToSheet::Copy, "Bring")] {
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
        // A view that leaves the model's annotations off at another scale only brings copies:
        // a move would take them off the views that do show them (#426).
        let off_scale = self
            .picked_port_view()
            .is_some_and(|view| self.view_off_scale(&view));
        let ways: &[(ToSheet, &str)] = if off_scale {
            &[(ToSheet::Copy, "Bring")]
        } else {
            &[(ToSheet::Move, "Move"), (ToSheet::Copy, "Bring")]
        };
        for &(how, verb) in ways {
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
            || self.drawing.view.sheet_chain_aim.take().is_some()
            || self.cancel_sheet_leader()
            || self.cancel_detail()
            || self.cancel_table_edge()
            || self.cancel_title_drag()
            || self.cancel_paper_points()
        {
            return true;
        }
        if self.drawing.view.sheet_anno_drag.take().is_none() {
            return false;
        }
        // (What it had snapped to goes with it.)
        self.drawing.view.sheet_dim_guide = None;
        self.drawing.view.view_guides.clear();
        self.drawing.editor.doc.rollback();
        self.drawing.editor.sync();
        true
    }

    /// Whether annotation `id` of `sheet` lines up by its box as it is dragged, and others with
    /// it: a note, or a table.
    fn lines_up(&self, sheet: SheetId, id: SheetAnnotationId) -> bool {
        matches!(
            self.drawing.editor.doc.sheet_annotation(sheet, id),
            Some(SheetAnnotation::Note { .. } | SheetAnnotation::Table(_))
        )
    }

    /// The annotation of `layouts` under `pos`: the topmost (drawn last).
    pub(crate) fn sheet_annotation_at(
        layouts: &[SheetLayout],
        pos: egui::Pos2,
    ) -> Option<SheetAnnotationId> {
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
        let view = &self.drawing.view;
        if view.view_drag.is_some() || view.view_box.is_some() || view.title_drag.is_some() {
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
            // (An issued revision's cloud isn't moved, nor anything dragged by it.)
            if self.say_locked(id, &[hit].into()) {
                if !self.picked_sheet_annotations().contains(&hit) {
                    self.pick_sheet_annotation(Some(hit));
                    self.pick_whole_groups(None);
                }
                return true;
            }
            // One of a group takes the group along, picked or not.
            let item = drift_core::SheetItem::Annotation(hit);
            let sheet = self.drawing.editor.doc.sheet(id);
            if sheet.is_some_and(|s| s.group_of(item).is_some()) {
                if !self.picked_sheet_annotations().contains(&hit) {
                    self.pick_sheet_annotation(Some(hit));
                }
                self.pick_whole_groups(None);
            }
            let layout = layouts.iter().find(|l| l.id == hit);
            let doc = &self.drawing.editor.doc;
            let now = match doc.sheet(id) {
                Some(sheet) => now_of(doc, sheet, &was, layout),
                None => Now::default(),
            };
            // One of several things picked takes them all along.
            let picked = self.picked_sheet_annotations();
            let (mut annos, mut views) = (Vec::new(), Vec::new());
            if picked.contains(&hit)
                && let Some(sheet) = self.drawing.editor.doc.sheet(id)
            {
                views = self.picked_placed(sheet);
                views.retain(|(i, _)| !self.view_stays(sheet, *i));
                if picked.len() > 1 || !views.is_empty() {
                    let moving: Vec<usize> = views.iter().map(|(i, _)| *i).collect();
                    annos = self.annotations_to_move(sheet, layouts, &moving);
                }
            }
            if annos.is_empty() && views.is_empty() {
                self.pick_sheet_annotation(Some(hit));
            }
            // By its text, a linear dimension's label moves alone (#780); by its line, the
            // dimension moves.
            let alone = layouts
                .iter()
                .find(|l| l.id == hit)
                .and_then(|l| match &l.shape {
                    crate::sheet_notes::SheetShape::Dimension(d) => Some(d),
                    _ => None,
                })
                .filter(|d| {
                    d.text_rect
                        .expand(crate::annotations::TEXT_REACH)
                        .contains(from)
                })
                .and_then(|d| match &d.shape {
                    crate::annotations::DimShape::Linear { d: line, .. } => {
                        Some((*line, d.text_rect.center(), d.snap_band()))
                    }
                    _ => None,
                })
                .filter(|_| annos.is_empty() && views.is_empty());
            // By its tag, a cloud's tag moves alone.
            let tag = annos.is_empty()
                && views.is_empty()
                && matches!(layout.map(|l| &l.shape), Some(crate::sheet_notes::SheetShape::Line(l))
                    if crate::notes::in_polygon(&l.tag, from));
            let paper = self.paper_map(response.rect);
            let text = layouts
                .iter()
                .find(|l| l.id == hit && self.lines_up(id, l.id))
                .and_then(SheetLayout::pick_rect)
                .map(|r| paper_box(&paper, r));
            // By its line, a dimension of a chain takes the chain along (Alt: it alone).
            let mut chain_drag = false;
            if alone.is_none()
                && annos.is_empty()
                && views.is_empty()
                && !ui.input(|i| i.modifiers.alt)
                && let Some(sheet) = self.drawing.editor.doc.sheet(id)
            {
                let doc = &self.drawing.editor.doc;
                let chain = crate::app::dim_chain::sheet_chain_of(doc, sheet, layouts, hit);
                if chain.len() > 1 {
                    chain_drag = true;
                    annos = chain
                        .into_iter()
                        // (Not one that is locked, or that goes with a group.)
                        .filter(|c| {
                            let item = drift_core::SheetItem::Annotation(*c);
                            !self.annotation_stays(sheet, *c) && sheet.group_of(item).is_none()
                        })
                        .filter_map(|c| AnnoMove::of(doc, sheet, layouts, c))
                        .collect();
                }
            }
            self.drawing.view.sheet_anno_drag = Some(AnnoDrag {
                sheet: id,
                id: hit,
                was,
                from,
                now,
                tag,
                annos,
                views,
                alone,
                text,
                chain: chain_drag,
            });
            self.drawing.editor.doc.begin();
        }
        if let Some(drag) = self.drawing.view.sheet_anno_drag.clone() {
            if let Some(pos) = response.interact_pointer_pos() {
                let d = pos - drag.from;
                let by = DVec2::new(f64::from(d.x), -f64::from(d.y)) / zoom;
                if let Some((line, text_at, text)) = drag.alone {
                    let to = self.label_alone(&drag, line, text_at, text, pos, response.rect);
                    self.drawing.view.sheet_dim_guide = None;
                    let _ = self
                        .drawing
                        .editor
                        .doc
                        .set_sheet_annotation(drag.sheet, drag.id, to);
                } else if drag.annos.is_empty() && drag.views.is_empty() {
                    let mut to = match &drag.was {
                        SheetAnnotation::Cloud(c) if drag.tag => {
                            let mut c = c.clone();
                            c.tag = c.tag.map(|t| t + by);
                            SheetAnnotation::Cloud(c)
                        }
                        was => moved(was, by, drag.now),
                    };
                    // A dimension's label snaps level with another's (Ctrl: freely).
                    let free = ui.input(|i| i.modifiers.command);
                    self.drawing.view.sheet_dim_guide = None;
                    if let SheetAnnotation::Dimension { label: Some(l), .. } = &mut to
                        && !free
                        && let Some(sheet) = self.drawing.editor.doc.sheet(drag.sheet)
                    {
                        let paper = self.paper_map(response.rect);
                        let (snapped, guide) = crate::app::dim_align::snap_sheet_label(
                            &self.drawing.editor.doc,
                            sheet,
                            drag.id,
                            &[],
                            *l,
                            &paper,
                        );
                        *l = snapped;
                        self.drawing.view.sheet_dim_guide = guide;
                    }
                    // A note's text or a table lines up with the others, the views' frames and
                    // the drawing area, and evens the gaps between them (Ctrl: freely).
                    self.drawing.view.view_guides.clear();
                    if let Some(text) = drag.text
                        && !free
                        && let Some(sheet) = self.drawing.editor.doc.sheet(drag.sheet)
                    {
                        let paper = self.paper_map(response.rect);
                        let mut targets: Vec<drift_core::Bounds> = layouts
                            .iter()
                            .filter(|l| l.id != drag.id && self.lines_up(drag.sheet, l.id))
                            .filter_map(SheetLayout::pick_rect)
                            .map(|r| paper_box(&paper, r))
                            .collect();
                        let views = self.drawing.editor.doc.placed_views(sheet);
                        targets.extend(views.iter().map(|v| v.frame.bounds()));
                        let moving = drift_core::Bounds {
                            min: text.min + by,
                            max: text.max + by,
                        };
                        let (shift, guides) = crate::app::view_align::snap_box(
                            moving,
                            &targets,
                            drift_draft::sheet::drawing_area(sheet),
                            &self.sheet_guides(sheet),
                            6.0 / zoom,
                        );
                        to = moved(&drag.was, by + shift, drag.now);
                        self.drawing.view.view_guides = guides;
                    }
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
                    // A chain dragged by one of its dimensions snaps as that one would
                    // alone: level with another row's line (Ctrl: freely).
                    let by = if drag.chain && !free {
                        self.snap_chain_move(&drag, by, response.rect)
                    } else {
                        self.drawing.view.sheet_dim_guide = None;
                        by
                    };
                    self.place_moved(drag.sheet, &drag.annos, &drag.views, by);
                }
            }
            if !response.dragged_by(PointerButton::Primary) {
                self.drawing.view.sheet_anno_drag = None;
                self.drawing.view.sheet_dim_guide = None;
                self.drawing.view.view_guides.clear();
                let label = match drag.was {
                    _ if !drag.views.is_empty() => "Move on sheet",
                    _ if drag.chain => "Move dimension chain",
                    _ if drag.annos.len() > 1 => "Move sheet annotations",
                    SheetAnnotation::Note { .. } => "Move sheet note",
                    SheetAnnotation::Dimension { .. } => "Move sheet dimension",
                    SheetAnnotation::Line { .. } => "Move sheet line",
                    SheetAnnotation::Region { .. } => "Move sheet fill",
                    SheetAnnotation::Symbol { .. } => "Move sheet symbol",
                    SheetAnnotation::Table(_) => "Move sheet table",
                    SheetAnnotation::Cloud(_) if drag.tag => "Move revision tag",
                    SheetAnnotation::Cloud(_) => "Move revision cloud",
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
                        let before = self.sheet_picks();
                        self.toggle_sheet_annotation(hit);
                        self.pick_whole_groups(Some(&before));
                        return true;
                    }
                    // A right-click on one of several picked keeps them all.
                    if primary || !self.picked_sheet_annotations().contains(&hit) {
                        self.pick_sheet_annotation(Some(hit));
                        // (A double-click is on it alone: its text, typed.)
                        if !self.double_clicked(response) {
                            self.pick_whole_groups(None);
                        }
                    }
                    // On one of a note's leaders: that leader is picked too (Delete removes it).
                    self.drawing.view.sheet_leader =
                        crate::app::sheet_leaders::sheet_leader_at(layouts, hit, pos)
                            .map(|k| (hit, k));
                    self.show_panel(crate::dock::Panel::Inspector);
                    // A double-click on a note: its text, typed on the sheet.
                    // On a table: the cell, heading or title there.
                    if self.double_clicked(response) {
                        match self.drawing.editor.doc.sheet_annotation(id, hit) {
                            // (One that is only a keynote has no words of its own: another is
                            // chosen.)
                            Some(SheetAnnotation::Note {
                                text,
                                keynote: Some(_),
                                ..
                            }) if drift_core::keynotes::NoteShows::of(text).is_some() => {
                                let what = crate::app::keynotes_ui::PickFor::Note(id, hit);
                                self.open_keynote_picker(pos, what);
                            }
                            Some(SheetAnnotation::Note { .. }) => {
                                self.start_note_edit(NoteTarget::Sheet(id, hit), false, Some(pos));
                            }
                            Some(SheetAnnotation::Table(_)) => {
                                let at = self.paper_map(response.rect).to_world(pos);
                                self.type_in_table(id, hit, at);
                            }
                            _ => {}
                        }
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
        // (A drag begun off them all is a box's, though its first move is already over one.)
        if over.is_some() && !response.drag_started_by(PointerButton::Primary) {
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
            .filter(|_| self.tool.holds_viewport() && self.tool.kind() == ToolKind::Dimension);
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
            .filter(|_| self.tool.holds_viewport() && self.tool.kind() == ToolKind::Dimension)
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
            let view = port.as_ref().map(|(_, v)| v);
            let out = view.map(|v| ed.left_out(&v.hidden_layers, &v.hidden_things));
            pointer.snap = ed.sketch_snap(
                world,
                SnapOptions {
                    tolerance,
                    grid: None,
                    from: None,
                },
                |e| {
                    let gone = out.as_ref().is_some_and(|o| o.entity(&ed.doc, e));
                    gone || tool.snap_excludes(ed, e)
                },
            );
        }
        // Set for the tool's own handling only, so nothing made in the model is ever
        // mistaken for the sheet's.
        let on = OnSheet {
            sheet: id,
            viewport: port.as_ref().map(|(port, _)| *port),
            paper,
            keynote: self.keynote_in_hand(),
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
        self.pick_sheet_row();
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
        // (Behind their text is the paper, as on the page.)
        let colors = AnnotationColors {
            text_background: AnnotationColors::paper(self.paper_is_dark(painter.ctx()))
                .text_background,
            ..AnnotationColors::new(dark)
        };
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
                // The note being typed, which the page leaves to this while its fields
                // would read filled there: as it is written, in the paper's ink.
                if Some(l.id) == self.drawing.view.sheet_note_written {
                    let ink = AnnotationColors::paper(self.paper_is_dark(painter.ctx()));
                    l.paint(painter, AnnotationState::Normal, &ink);
                }
                continue;
            };
            // What it measures or points at, seen through its views.
            if let Some(a) = sheet.annotations.get(&l.id) {
                self.paint_tied_geometry(painter, rect, sheet, a, dark);
            }
            l.paint(
                &page_pen(painter, self.drawing.view.preview.zoom),
                state,
                &colors,
            );
        }
        // A dragged dimension snapped level with another: a guide between them.
        if let Some([a, b]) = self.drawing.view.sheet_dim_guide {
            let map = self.paper_map(rect);
            let (a, b) = (map.to_screen(a), map.to_screen(b));
            let along = (b - a).normalized() * 16.0;
            crate::overlay::dashed(
                painter,
                &[a - along, b + along],
                egui::Stroke::new(1.0, crate::overlay::OverlayColors::new(dark).snap),
                4.0,
                3.0,
            );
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
            for (c, offset) in self.tool.pending_dimensions(ed, Some(&pointer)) {
                let own = DimOwn {
                    style: doc.draft_style(),
                    note: Default::default(),
                    spot: None,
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
                    space.paint_dimension(
                        &page_pen(painter, self.drawing.view.preview.zoom),
                        &layout,
                        AnnotationState::Preview,
                        &colors,
                    );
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
            Some(v) if let Some(host) = self.host_name(sheet, l) => {
                format!("{host} in {}", v.title())
            }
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

    /// What to do next on the sheet shown, for the status bar: the step of whatever is in
    /// hand there, in the order the sheet gives them the pointer (a detail being drawn, a
    /// paper drawing tool, Note, Dimension or Measure, then a chain taking clicks), so the
    /// bar never names a step the next click is not for. `None` with nothing in hand, and
    /// off a sheet (in the model, and inside an entered view).
    pub(crate) fn sheet_step_hint(&self) -> Option<String> {
        if !self.drawing.view.sheet_preview {
            return None;
        }
        if let Some(step) = self.detail_step_hint().or_else(|| self.paper_draw_hint()) {
            return Some(step.to_owned());
        }
        if let Some(step) = self.sheet_tool_hint() {
            return Some(step);
        }
        let aim = self.drawing.view.sheet_chain_aim?;
        let step = if aim.remove {
            crate::app::dim_chain::REMOVE_HINT
        } else {
            crate::app::dim_chain::ADD_HINT
        };
        Some(step.to_owned())
    }

    /// What Note, Dimension or Measure in hand does on a sheet.
    fn sheet_tool_hint(&self) -> Option<String> {
        if !self.sheet_tool() {
            return None;
        }
        if let Some(keynote) = self.keynote_in_hand() {
            return Some(self.keynote_hint(keynote));
        }
        let busy = self.tool.is_busy();
        let text = match self.tool.kind() {
            ToolKind::Measure => format!("Measure · {} · Esc for Select", self.tool.hint()),
            ToolKind::Dimension
                if self.drawing.editor.prefs.dim_mode == drift_edit::editor::DimMode::Angle =>
            {
                let esc = if busy {
                    "Esc cancels"
                } else {
                    "Esc for Select"
                };
                format!("{} · {esc}", self.tool.hint())
            }
            ToolKind::Dimension if busy => {
                "Click where the dimension goes, or another point or line · Esc cancels".to_owned()
            }
            // A chain or baseline row going on.
            ToolKind::Dimension if self.tool.holds_viewport() => self.tool.hint(),
            ToolKind::Dimension => {
                "Sheet dimension: click a line, circle or arc inside a view, or two points · \
                 Esc for Select"
                    .to_owned()
            }
            _ if busy => "Click where the text goes · Shift+click more geometry for more \
                          leaders · Esc cancels"
                .to_owned(),
            _ => "Sheet note: click the paper, or geometry inside a view first for a leader \
                  (Alt+click: to that spot) · Esc for Select"
                .to_owned(),
        };
        Some(text)
    }

    /// The message at the foot of the sheet, as at the foot of the model: the status while
    /// it lasts, else, while a line is being drawn on the paper, that it is the sheet's and
    /// not the model's (which stays for as long as the tool is in hand, and steps aside
    /// while the pointer is where it would be, so the paper under it can be drawn on).
    pub(crate) fn paint_sheet_toast(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        rect: egui::Rect,
    ) {
        let toast_id = crate::overlay::toast_rect_id();
        let aside_id = toast_id.with("stepped_aside");
        ui.ctx().data_mut(|d| d.remove::<egui::Rect>(toast_id));
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.remove::<String>(crate::overlay::toast_text_id()));
        let aside: Option<egui::Rect> = ui.ctx().data_mut(|d| {
            let was = d.get_temp(aside_id);
            d.remove::<egui::Rect>(aside_id);
            was
        });
        let now = ui.input(|i| i.time);
        let status = self.status.as_ref().filter(|s| now < s.until);
        let (text, error, fade) = match status {
            Some(s) => {
                let left = s.until - now;
                // Sleep until the fade starts, then animate it.
                let wait = if left > 0.4 { left - 0.4 } else { 0.016 };
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(wait));
                (
                    s.text.as_str(),
                    s.error,
                    (left / 0.4).clamp(0.0, 1.0) as f32,
                )
            }
            None => match self.paper_draw_notice() {
                Some(text) => (text, false, 1.0),
                None => return,
            },
        };
        // The standing message is where the pointer is working: not painted until the
        // pointer has left the place it had (or would have).
        if status.is_none()
            && let Some(pointer) = ui.input(|i| i.pointer.latest_pos())
        {
            let place = aside.unwrap_or_else(|| {
                crate::overlay::toast_place(painter, rect, text).expand(TOAST_ASIDE)
            });
            if place.contains(pointer) {
                ui.ctx().data_mut(|d| d.insert_temp(aside_id, place));
                return;
            }
        }
        let shown = crate::overlay::toast(
            painter,
            rect,
            None,
            text,
            if status.is_none() {
                crate::overlay::ToastKind::Standing
            } else {
                crate::overlay::ToastKind::of(text, error)
            },
            ui.visuals().dark_mode,
            fade,
        );
        ui.ctx().data_mut(|d| d.insert_temp(toast_id, shown));
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(crate::overlay::toast_text_id(), text.to_owned()));
    }

    /// Write a changed annotation back: one undo step, or (typing) merged into the step the
    /// same annotation's typing began.
    pub(crate) fn update_sheet_annotation(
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
        let a = self.kept_in_place(sheet, id, a);
        let doc = &self.drawing.editor.doc;
        if doc.sheet_annotation(sheet, id) == Some(&a) {
            return;
        }
        let sizes = |a: &SheetAnnotation| match a {
            SheetAnnotation::Note { leaders, .. } => {
                leaders.iter().map(|l| l.leader.size).collect()
            }
            _ => Vec::new(),
        };
        let resized = doc
            .sheet_annotation(sheet, id)
            .is_some_and(|was| sizes(was) != sizes(&a));
        let was = doc.sheet_annotation(sheet, id);
        let shows = |a: &SheetAnnotation| match a {
            SheetAnnotation::Note { text, keynote, .. } => {
                keynote.and_then(|_| drift_core::keynotes::NoteShows::of(text))
            }
            _ => None,
        };
        let shown = was.and_then(shows);
        let label = match (&a, typing) {
            (now, false) if shows(now).is_some_and(|s| shown != Some(s)) => "Change keynote",
            // (A field of its own, so not one step with the text's typing.)
            (SheetAnnotation::Note { .. }, true) if set(was, &a, |s| s.angle) => TYPED_ANGLE,
            (SheetAnnotation::Note { .. }, true) if set(was, &a, |s| s.spacing) => TYPED_SPACING,
            (SheetAnnotation::Note { .. }, true) if resized => "Edit sheet leader end size",
            (SheetAnnotation::Note { .. }, true) => "Edit sheet note text",
            (SheetAnnotation::Note { .. }, false) => "Edit sheet note",
            (SheetAnnotation::Dimension { .. }, true) => "Edit sheet dimension text",
            (SheetAnnotation::Dimension { .. }, false) => "Edit sheet dimension",
            (SheetAnnotation::Line { .. }, _) => "Edit sheet line",
            (SheetAnnotation::Region { .. }, _) => "Edit sheet fill",
            (SheetAnnotation::Symbol { .. }, _) => "Edit sheet symbol",
            (SheetAnnotation::Table(_), _) => "Edit table",
            (SheetAnnotation::Cloud(_), _) => "Edit revision cloud",
        };
        // (One that reads a room now is on the one it points into.)
        let a = self.drawing.editor.seated_note(&a).unwrap_or(a);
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

    /// Insert field, under a sheet note's text box: a menu of the fields a note can name.
    /// The one chosen, if one was.
    /// `of` are those of what its leaders point at; `keynote`: it names one.
    fn insert_field_menu(
        ui: &mut egui::Ui,
        keynote: bool,
        of: &[(&'static str, &'static str)],
        custom: &[drift_core::CustomField],
    ) -> Option<String> {
        let mut chosen = None;
        ui.menu_button("Insert field", |ui| {
          theme::scroll(ui, egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.8), |ui| {
            let mut row = |ui: &mut egui::Ui, (token, what): (&'static str, &str)| {
                let name = format!("{{{token}}}");
                if ui
                    .add(egui::Button::new(what).shortcut_text(name))
                    .clicked()
                {
                    chosen = Some(token.to_owned());
                    ui.close();
                }
            };
            for field in drift_core::title_template::TOKENS {
                row(ui, field);
            }
            ui.separator();
            for field in sheet_notes::VIEW_TOKENS {
                row(ui, field);
            }
            if keynote {
                for field in drift_core::keynotes::TOKENS {
                    row(ui, field);
                }
            }
            if !of.is_empty() {
                ui.separator();
            }
            for field in of {
                row(ui, *field);
            }
            if let Some(own) = crate::app::title_block_editor::own_fields(ui, custom) {
                chosen = Some(own);
            }
          });
        })
        .response
        .on_hover_text(
            "A field of the sheet, the project, the view the note reads or the thing it \
             points at, written where the caret is (over what is selected). The note follows it: change the \
             sheet's number and the note reads the new one, here and in print",
        );
        chosen
    }

    /// Write field `token` into a note's `text` as its `{token}`, over the selection or at
    /// the caret, and give the Inspector's box for the note (`field`) the keyboard with the
    /// caret after it. `caret` is where the note's caret and the other end of its selection
    /// were last (in the box, or where it was typed on the sheet), in characters, with the
    /// spaces since trimmed off the note's end, which are put back up to the caret. With
    /// none (a note never typed in), the field goes at the end.
    pub(crate) fn insert_field(
        ctx: &egui::Context,
        field: egui::Id,
        text: &mut String,
        token: &str,
        caret: Option<((usize, usize), String)>,
    ) {
        let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
        let count = text.chars().count();
        let (from, to) = match caret {
            Some(((a, b), tail)) => {
                let (from, to) = (a.min(b), a.max(b));
                text.extend(tail.chars().take(to.saturating_sub(count)));
                (from, to)
            }
            None => (count, count),
        };
        let count = text.chars().count();
        let (from, to) = (from.min(count), to.min(count));
        let byte = |at: usize| text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
        let token = format!("{{{token}}}");
        text.replace_range(byte(from)..byte(to), &token);
        let after = egui::text::CCursor::new(from + token.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(after)));
        state.store(ctx, field);
        ctx.memory_mut(|m| m.request_focus(field));
    }

    /// Make scale bar `id` read the view of the sheet's viewport `index`: one undo step, in
    /// which the viewport gets an id if it has none (one of an older drawing).
    pub(crate) fn point_scale_bar(&mut self, sheet: SheetId, id: SheetAnnotationId, index: usize) {
        let ed = &mut self.drawing.editor;
        ed.doc.begin();
        let to = ed.doc.tie_viewport(sheet, index);
        let bar = ed.doc.sheet_annotation(sheet, id).cloned();
        if let (
            Some(to),
            Some(SheetAnnotation::Symbol {
                mut what,
                at,
                angle,
            }),
        ) = (to, bar)
            && let drift_core::PaperSymbol::ScaleBar { port, .. } = &mut what
        {
            *port = to;
            let bar = SheetAnnotation::Symbol { what, at, angle };
            if ed.doc.set_sheet_annotation(sheet, id, bar).is_ok() {
                ed.commit("Edit sheet symbol");
                return;
            }
        }
        ed.doc.rollback();
        ed.sync();
    }

    /// The Inspector for the picked sheet annotation: its text, how it is set, the drafting
    /// style it sets itself, and Delete.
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
        let styles = self.drawing.editor.doc.named_styles_shared();
        // Where each of a note's leaders goes, and what its row asked for.
        let goes: Vec<String> = match &a {
            SheetAnnotation::Note { leaders, .. } => {
                leaders.iter().map(|l| self.leader_goes(sheet, l)).collect()
            }
            SheetAnnotation::Dimension { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => Vec::new(),
        };
        let host_fields = self.host_fields(sheet, &a);
        let custom = self.drawing.editor.doc.project().custom.clone();
        let picked_leader = self.picked_sheet_leader().map(|(_, _, k)| k);
        let area = self
            .drawing
            .editor
            .doc
            .sheet(sheet)
            .map(drift_draft::sheet::drawing_area);
        let imperial = self.imperial();
        let mut aim: Option<Option<usize>> = None;
        let mut remove = None;
        // The viewport chosen for a scale bar to read.
        let mut bar_view = None;
        // A cloud is to be for a revision made for it.
        let mut said = None;
        let mut new_revision = false;
        // What the Drafting style rows asked for.
        let style_change;
        crate::app::panels::title(ui, None, a.type_name(), &format!("On {label}"));
        match &mut a {
            SheetAnnotation::Note {
                text,
                at,
                leaders,
                style,
                look,
                reads,
                keynote,
            } => {
                // (The caret is each note's own, for Insert field.)
                let field = crate::theme::field(
                    ui,
                    egui::TextEdit::multiline(text)
                        .id_salt(("sheet-note-text", id))
                        .hint_text("Type the note")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.drawing.view.focus_sheet_note) {
                    field.request_focus();
                }
                typing |= field.changed();
                // With the keyboard, its own caret and selection are where Insert field
                // writes (kept here: the box forgets its selection as the menu is pressed).
                if field.has_focus()
                    && let Some(r) = egui::TextEdit::load_state(ui.ctx(), field.id)
                        .and_then(|state| state.cursor.char_range())
                {
                    let ends = (r.primary.index.0, r.secondary.index.0);
                    self.drawing.view.sheet_note_caret = Some((id, ends, String::new()));
                }
                if let Some(token) =
                    Self::insert_field_menu(ui, keynote.is_some(), &host_fields, &custom)
                {
                    // The note typed on the sheet (still, or until this menu was pressed):
                    // the field goes where its caret is seen there, and that typing is done.
                    let typed = match self.take_sheet_note_caret(sheet, id) {
                        Some(cursor) => Some((cursor, String::new())),
                        None => self
                            .drawing
                            .view
                            .sheet_note_caret
                            .take()
                            .filter(|(n, ..)| *n == id)
                            .map(|(_, cursor, tail)| (cursor, tail)),
                    };
                    Self::insert_field(ui.ctx(), field.id, text, &token, typed);
                }
                self.note_keynote_rows(ui, (sheet, id), (text, style, *keynote));
                if let Some(at) = note_view_rows(ui, &self.drawing.editor.doc, text, reads) {
                    self.drawing.view.placement_chosen = Some((NamesView::Note(sheet, id), at));
                }
                ui.add_space(6.0);
                let unit = self.drawing.editor.doc.units().text_size_unit();
                if let SheetAnnotation::Note { text: was, .. } = &original
                    && was != text
                {
                    // (What is bold goes on being, as the words round it change.)
                    let caret = egui::TextEdit::load_state(ui.ctx(), field.id)
                        .and_then(|state| state.cursor.char_range())
                        .map(|r| r.primary.index.0);
                    let runs = &style.runs;
                    style.runs = drift_core::note_runs::followed_runs(runs, was, text, caret);
                }
                let all = [style.clone()];
                let font = self.note_font_row(ui, &all);
                if let Some(edit) = sheet_note_rows(ui, &all, &draft, unit).or(font) {
                    (edit.set)(style);
                    typing |= edit.typed.is_some();
                }
                // Where its text's middle is, typed: from the drawing area's lower left (as
                // a view's X and Y are its frame's middle).
                if let Some(area) = area {
                    let tip = "The middle of its text, from the lower left corner of the \
                               sheet's drawing area";
                    for (label, k) in [("X", 0), ("Y", 1)] {
                        theme::row(ui, label, |ui| {
                            let w = ui.available_width();
                            typing |= crate::app::sheets_ui::paper_place(
                                ui,
                                w,
                                &mut at[k],
                                area.min[k],
                                imperial,
                                tip,
                            );
                        });
                    }
                }
                theme::section(ui, "Leaders");
                // Every leader's end at once, with more than one to set.
                if leaders.len() > 1 {
                    let ends: Vec<LeaderEnd> = leaders.iter().map(|l| l.leader.end).collect();
                    theme::row(ui, "All leaders", |ui| {
                        if let Some(end) = leader_end_menu(ui, "sheet-note-end", None, &ends) {
                            for l in leaders.iter_mut() {
                                l.leader.end = end;
                            }
                        }
                    });
                }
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
                        // Its own end.
                        if let Some(l) = leaders.get_mut(k)
                            && let Some(end) = leader_end_menu(
                                ui,
                                ("sheet-leader-end", k),
                                Some(LEADER_END_WIDTH),
                                &[l.leader.end],
                            )
                        {
                            l.leader.end = end;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let name = format!("{}  {goes}", k + 1);
                            let on = picked_leader == Some(k);
                            let row = egui::Button::selectable(on, name).truncate();
                            if ui.add(row).clicked() {
                                self.drawing.view.sheet_leader = Some((id, k));
                                self.drawing.view.sheet_note_typing = None;
                            }
                        });
                    });
                }
                // For the picked leader, or all of them.
                let mut rows: Vec<LeaderRow<'_>> = leaders
                    .iter_mut()
                    .enumerate()
                    .filter(|(k, _)| picked_leader.is_none_or(|p| p == *k))
                    .map(|(_, l)| LeaderRow {
                        leader: &mut l.leader,
                        arrow_size: look.apply(&draft).arrow_size,
                        framed: style.frame != drift_core::NoteFrame::None,
                    })
                    .collect();
                typing |= leader_rows(ui, &mut rows);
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
                style_change = style_rows(
                    ui,
                    &StyleRows {
                        drawing: draft,
                        own: &[*look],
                        styles: styles.clone(),
                        for_notes: Some(true),
                        notes: &[Some(style.clone())],
                        of_style: false,
                        text_height: false,
                        arrows: false,
                        two_ends: false,
                        numbers: false,
                        lengths: false,
                        angles: false,
                        units: self.drawing.editor.doc.units(),
                        extension: false,
                        unit,
                    },
                );
                if let Some(edit) = &style_change.edit {
                    edit(look);
                }
            }
            SheetAnnotation::Dimension {
                measure,
                note,
                look,
                spot,
                ..
            } => {
                // A circle's or an arc's: its radius or its diameter.
                if let drift_core::Constraint::Radius { curve, value }
                | drift_core::Constraint::Diameter { curve, value } = *measure
                {
                    let radius = matches!(measure, drift_core::Constraint::Radius { .. });
                    // (A sheet dimension keeps no number of its own: it reads what it
                    // measures.)
                    theme::row(ui, "Shows", |ui| {
                        let options = [(true, "Radius"), (false, "Diameter")];
                        match theme::segmented(ui, radius, &options) {
                            Some(true) if !radius => {
                                *measure = drift_core::Constraint::Radius { curve, value };
                            }
                            Some(false) if radius => {
                                *measure = drift_core::Constraint::Diameter { curve, value };
                            }
                            _ => {}
                        }
                    });
                    ui.add_space(6.0);
                }
                // Its label dragged off its line (#780).
                if let Some(s) = spot {
                    crate::theme::checkbox(ui, &mut s.leader, "Leader")
                        .on_hover_text("A line from the moved label back to its dimension line");
                    if ui
                        .button("Reset Label Position")
                        .on_hover_text("Put the label back on its dimension line")
                        .clicked()
                    {
                        *spot = None;
                    }
                    ui.add_space(6.0);
                }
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
                for (name, field, hint) in [
                    ("Prefix", &mut note.prefix, "4×"),
                    ("Suffix", &mut note.suffix, "TYP"),
                    ("Over line", &mut note.above, "CLEAR OPENING"),
                    ("Under line", &mut note.below, "TO FACE OF STUD"),
                    ("Text", &mut note.text, "instead of the value"),
                ] {
                    theme::row(ui, name, |ui| {
                        typing |= crate::theme::row_field(
                            ui,
                            egui::TextEdit::singleline(field)
                                .hint_text(hint)
                                .desired_width(ui.available_width()),
                        )
                        .changed();
                    });
                }
                let units = self.drawing.editor.doc.units();
                let angle = measure.is_angle();
                // (Its sizes and fit are typed as its text is: one undo step for a run.)
                typing |= tolerance_rows(ui, &mut note.tolerance, false, angle, units).typed;
                style_change = style_rows(
                    ui,
                    &StyleRows {
                        drawing: draft,
                        own: &[*look],
                        styles: styles.clone(),
                        for_notes: Some(false),
                        notes: &[],
                        of_style: false,
                        text_height: true,
                        arrows: true,
                        two_ends: crate::app::drafting_ui::has_two_ends(measure),
                        numbers: true,
                        lengths: !angle,
                        angles: angle,
                        units,
                        extension: true,
                        unit: units.text_size_unit(),
                    },
                );
                if let Some(edit) = &style_change.edit {
                    edit(look);
                }
            }
            SheetAnnotation::Line { shape, pen, ends } => {
                let dark = ui.visuals().dark_mode;
                crate::app::sheet_draw::line_rows(ui, shape.is_open(), &mut [(pen, ends)], dark);
                style_change = crate::app::drafting_ui::StyleChange::NONE;
            }
            SheetAnnotation::Cloud(c) => {
                let doc = &self.drawing.editor.doc;
                new_revision = crate::app::cloud_ui::cloud_rows(ui, doc, &mut [c]);
                style_change = crate::app::drafting_ui::StyleChange::NONE;
            }
            SheetAnnotation::Table(t) => {
                let doc = &self.drawing.editor.doc;
                if let Some(s) = doc.sheet(sheet) {
                    let on = sheet_notes::SheetFields::at(doc, s, sheet)
                        .with_facts(self.drawing.view.facts.clone());
                    said = crate::app::sheet_table_ui::table_rows(ui, &on, t, area, imperial);
                }
                style_change = crate::app::drafting_ui::StyleChange::NONE;
            }
            SheetAnnotation::Symbol { what, angle, .. } => {
                let doc = &self.drawing.editor.doc;
                bar_view = symbol_rows(ui, doc, sheet, (what, angle), imperial);
                style_change = crate::app::drafting_ui::StyleChange::NONE;
            }
            SheetAnnotation::Region { fill, outline, .. } => {
                self.sync_patterns();
                crate::app::sheet_draw::region_rows(
                    ui,
                    &self.hatch_patterns,
                    draft.scale,
                    &mut [(fill, outline)],
                );
                style_change = crate::app::drafting_ui::StyleChange::NONE;
            }
        }
        theme::section(ui, "Arrange");
        let arrange = Self::arrange_buttons(ui, "this sheet");
        ui.add_space(16.0);
        let delete = theme::danger_button(ui, "Delete")
            .on_hover_text("Delete it from this sheet (Delete)")
            .clicked();
        if delete {
            self.delete_picked_whole();
        } else if a != original {
            if matches!(a, SheetAnnotation::Region { .. }) {
                self.update_drawn_on_sheet(sheet, vec![(id, a)], "Edit sheet fill");
            } else if matches!(a, SheetAnnotation::Symbol { .. }) {
                self.update_drawn_on_sheet(sheet, vec![(id, a)], "Edit sheet symbol");
            } else if matches!(a, SheetAnnotation::Cloud(_)) {
                self.update_drawn_on_sheet(sheet, vec![(id, a)], "Edit revision cloud");
            } else if matches!(a, SheetAnnotation::Table(_)) {
                self.update_drawn_on_sheet(sheet, vec![(id, a)], "Edit table");
            } else {
                self.update_sheet_annotation(sheet, id, a, typing);
            }
        }
        if delete {
            self.drawing.view.placement_chosen = None;
        }
        self.write_chosen_placement();
        if new_revision && !delete {
            self.new_cloud_revision(sheet, &[id]);
        }
        if let Some((keys, words)) = said.filter(|_| !delete) {
            self.say_in_legends(&keys, &words, &format!("legend {id} {keys:?}"));
        }
        if let Some(index) = bar_view.filter(|_| !delete) {
            self.point_scale_bar(sheet, id, index);
        }
        // (After its change is written, which would put back what this moves.)
        if let Some(how) = arrange.filter(|_| !delete) {
            self.arrange(ui.ctx(), how);
        }
        if let Some(k) = remove {
            self.remove_sheet_leader(sheet, id, k);
        }
        if let Some(leader) = aim {
            let now = ui.input(|i| i.time);
            self.aim_sheet_leader(sheet, id, leader, now);
        }
        if let Some(pick) = &style_change.pick {
            let picked = [drift_edit::match_props::Annotated::Sheet(sheet, id)];
            self.pick_named_style(ui.ctx(), &picked, pick);
        }
        if style_change.open_settings {
            self.open_drawing_settings(ui.ctx());
        }
        ui.add_space(10.0);
    }
}

/// The rows for the view a sheet's note reads: one named, or the one its leader points into.
/// Returns another placement of it chosen.
fn note_view_rows(
    ui: &mut egui::Ui,
    doc: &drift_core::Document,
    text: &mut String,
    reads: &mut Option<drift_core::ViewRef>,
) -> Option<Placement> {
    let was = *reads;
    theme::row(ui, "View", |ui| {
        let by_leader = "Where its leader points";
        let shown = reads.and_then(|r| doc.view(r.view));
        egui::ComboBox::from_id_salt("note_view")
            .icon(crate::theme::combo_icon)
            .selected_text(shown.map_or(by_leader, |v| v.title()))
            .width(ui.available_width())
            .height(420.0)
            .truncate()
            .show_ui(ui, |ui| {
                if ui.selectable_label(reads.is_none(), by_leader).clicked() {
                    *reads = None;
                }
                for (view, v) in doc.views() {
                    let on = reads.is_some_and(|r| r.view == view);
                    let row = ui.push_id(view, |ui| ui.selectable_label(on, v.title()));
                    if row.inner.clicked() && !on {
                        *reads = Some(drift_core::ViewRef { view, port: None });
                    }
                }
            })
            .response
            .on_hover_text("The view whose name, scale, number and sheet the note's fields read");
    });
    let named = (*reads)?;
    // (With nothing of the view in it, naming one would show nothing.)
    let has = |(token, _): (&str, &str)| {
        text.contains(&format!("{{{token}}}")) || text.contains(&format!("{{{token}|"))
    };
    if *reads != was && !sheet_notes::VIEW_TOKENS.into_iter().any(has) {
        if text.chars().last().is_some_and(|c| !c.is_whitespace()) {
            text.push(' ');
        }
        text.push_str("{view_number}/{view_sheet}");
    }
    reads_row(ui, doc, named.view, named.port, "First placed")
}

/// The Inspector's rows for a symbol: its size, its angle, and the view a scale bar reads.
/// Returns another viewport chosen for that (by its index: it may have no id yet).
fn symbol_rows(
    ui: &mut egui::Ui,
    doc: &drift_core::Document,
    sheet: SheetId,
    (what, angle): (&mut drift_core::PaperSymbol, &mut f64),
    imperial: bool,
) -> Option<usize> {
    use drift_core::PaperSymbol;
    if let PaperSymbol::Block { block, .. } = what
        && let Some(b) = doc.block(*block)
    {
        theme::row(ui, "Block", |ui| {
            ui.label(&b.name);
        });
    }
    let side = what_side(doc, what);
    let (name, tip, mut mm) = match *what {
        PaperSymbol::NorthArrow { size } => ("Size", "Its height on the paper", size),
        PaperSymbol::ScaleBar { length, .. } => (
            "Length",
            "The longest it may be on the paper: it ends at a round length",
            length,
        ),
        PaperSymbol::BreakLine { length } => ("Length", "Its length on the paper", length),
        PaperSymbol::Block { scale, .. } => ("Size", "Its larger side on the paper", scale * side),
    };
    theme::row(ui, name, |ui| {
        let w = ui.available_width();
        if crate::app::sheets_ui::paper_place(ui, w, &mut mm, 0.0, imperial, tip) && mm > 0.0 {
            match what {
                PaperSymbol::NorthArrow { size } => *size = mm,
                PaperSymbol::ScaleBar { length, .. } | PaperSymbol::BreakLine { length } => {
                    *length = mm;
                }
                PaperSymbol::Block { scale, .. } => *scale = mm / side,
            }
        }
    });
    theme::row(ui, "Angle", |ui| {
        crate::theme::drag(
            ui,
            egui::DragValue::new(angle)
                .speed(1.0)
                .max_decimals(3)
                .suffix("°"),
        )
        .on_hover_text("Turned anticlockwise");
    });
    let PaperSymbol::ScaleBar { port, .. } = what else {
        return None;
    };
    let s = doc.sheet(sheet)?;
    // (By number and title, as on the sheet.)
    let numbers = s.view_numbers();
    let views = s.viewports.iter().zip(numbers).enumerate();
    let views: Vec<(usize, bool, String)> = views
        .filter_map(|(i, (p, n))| {
            let v = drift_core::PlacedView::new(p.view, doc.view(p.view)?, p);
            Some((i, p.id == Some(*port), format!("{n} · {}", v.title())))
        })
        .collect();
    let shown = views.iter().find(|(_, on, _)| *on);
    let mut chosen = None;
    theme::row(ui, "View", |ui| {
        egui::ComboBox::from_id_salt("scale-bar-view")
            .icon(crate::theme::combo_icon)
            .selected_text(shown.map_or("", |(.., t)| t))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (i, on, title) in &views {
                    if ui.selectable_label(*on, title).clicked() && !on {
                        chosen = Some(*i);
                    }
                }
            })
            .response
            .on_hover_text("The view whose scale it shows");
    });
    chosen
}

/// The larger side of the block a symbol draws (1 for any other).
fn what_side(doc: &drift_core::Document, what: &drift_core::PaperSymbol) -> f64 {
    match what {
        drift_core::PaperSymbol::Block { block, .. } => {
            crate::sheet_symbols::block_side(doc, *block).unwrap_or(1.0)
        }
        _ => 1.0,
    }
}

/// A box on screen as it is on the paper (mm), through the sheet's map.
pub(crate) fn paper_box(paper: &ScreenMap, r: egui::Rect) -> drift_core::Bounds {
    let mut b = drift_core::Bounds::from_point(paper.to_world(r.min));
    b.include(paper.to_world(r.max));
    b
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
        SheetAnnotation::Line { .. }
        | SheetAnnotation::Region { .. }
        | SheetAnnotation::Symbol { .. }
        | SheetAnnotation::Table(_)
        | SheetAnnotation::Cloud(_) => Vec::new(),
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
