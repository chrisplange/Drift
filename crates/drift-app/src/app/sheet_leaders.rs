//! A sheet note's leaders on the sheet canvas: grips to re-attach and shape them, a "+" to add
//! one, and picking one to delete it. The grips are the model notes' ([`LeaderGrip`]).

use drift_core::{Anchor, DVec2, LeaderShape, PlacedView, Shape, Sheet, SheetAnnotation, TagHost};
use drift_core::{SheetAnnotationId, SheetId};
use drift_edit::sheet_leaders::{SheetSpot, stand_in_ports, with_leader, without_leader};
use eframe::egui::{self, PointerButton};

use crate::annotations::{AnnotationColors, AnnotationState};
use crate::app::note_ui::{LeaderGrip, note_layout_grips, paint_grips};
use crate::notes::{self, NoteLayout};
use crate::sheet_notes::{self, SheetLayout, SheetShape};
use crate::*;

/// A grip of a sheet note being dragged. Nothing is in the drawing until it is let go.
#[derive(Clone, Debug)]
pub(crate) struct SheetLeaderDrag {
    sheet: SheetId,
    id: SheetAnnotationId,
    grip: LeaderGrip,
}

/// After Add leader or Re-attach: the next click on the sheet says what the leader points at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SheetLeaderAim {
    sheet: SheetId,
    id: SheetAnnotationId,
    /// The leader re-attached; `None`: a new one.
    leader: Option<usize>,
}

/// A note as a grip dragged to a spot would leave it.
struct Regripped {
    note: SheetAnnotation,
    /// The sheet it is on, with an id on every viewport.
    sheet: Sheet,
    /// What its leader would point at.
    spot: Option<SheetSpot>,
}

fn note_layout(layouts: &[SheetLayout], id: SheetAnnotationId) -> Option<&NoteLayout> {
    match &layouts.iter().find(|l| l.id == id)?.shape {
        SheetShape::Note(n) => Some(n),
        SheetShape::Dimension(_) | SheetShape::Line(_) => None,
    }
}

/// The leader of note `id` at `pos`, off its text.
pub(crate) fn sheet_leader_at(
    layouts: &[SheetLayout],
    id: SheetAnnotationId,
    pos: egui::Pos2,
) -> Option<usize> {
    let n = note_layout(layouts, id)?;
    let on_text = n.text.as_ref().is_some_and(|t| t.rect.contains(pos));
    (!on_text).then(|| n.leader_at(pos)).flatten()
}

impl DriftApp {
    /// The note picked on the sheet shown, if it is the only thing picked.
    pub(crate) fn picked_sheet_note(&self) -> Option<(SheetId, SheetAnnotationId)> {
        let (sheet, id) = self.picked_sheet_annotation()?;
        let note = matches!(
            self.drawing.editor.doc.sheet_annotation(sheet, id),
            Some(SheetAnnotation::Note { .. })
        );
        (note && self.picked_sheet_annotations().len() == 1).then_some((sheet, id))
    }

    /// The picked note's picked leader.
    pub(crate) fn picked_sheet_leader(&self) -> Option<(SheetId, SheetAnnotationId, usize)> {
        let (sheet, id) = self.picked_sheet_note()?;
        let (of, k) = self.drawing.view.sheet_leader?;
        let SheetAnnotation::Note { leaders, .. } =
            self.drawing.editor.doc.sheet_annotation(sheet, id)?
        else {
            return None;
        };
        (of == id && k < leaders.len()).then_some((sheet, id, k))
    }

    /// Delete the picked leader, its note staying: one step. False if none is picked.
    pub(crate) fn delete_picked_sheet_leader(&mut self) -> bool {
        let Some((sheet, id, k)) = self.picked_sheet_leader() else {
            return false;
        };
        self.remove_sheet_leader(sheet, id, k);
        true
    }

    pub(crate) fn remove_sheet_leader(&mut self, sheet: SheetId, id: SheetAnnotationId, k: usize) {
        if self.say_locked(sheet, &[id].into()) {
            return;
        }
        self.drawing.view.sheet_leader = None;
        if let Some(a) = self.drawing.editor.doc.sheet_annotation(sheet, id) {
            let a = without_leader(a, k);
            let _ = self
                .drawing
                .editor
                .set_sheet_annotation(sheet, id, a, "Remove leader");
        }
    }

    /// Add a leader to note `id` (or re-attach its leader `k`): the next click says where.
    pub(crate) fn aim_sheet_leader(
        &mut self,
        sheet: SheetId,
        id: SheetAnnotationId,
        leader: Option<usize>,
        now: f64,
    ) {
        if self.say_locked(sheet, &[id].into()) {
            return;
        }
        self.ensure_select_tool();
        self.drawing.view.sheet_leader_aim = Some(SheetLeaderAim { sheet, id, leader });
        let what = match leader {
            None => "the new leader points to",
            Some(_) => "the leader points to",
        };
        self.set_status(
            format!("Click what {what}, in any view · Alt: exactly there · Esc to stop"),
            false,
            now,
        );
    }

    /// Let go of a leader being dragged or aimed. Returns whether one was.
    pub(crate) fn cancel_sheet_leader(&mut self) -> bool {
        let drag = self.drawing.view.sheet_leader_drag.take().is_some();
        let aim = self.drawing.view.sheet_leader_aim.take().is_some();
        drag || aim
    }

    /// How near its tip a leader takes geometry (paper mm, at the sheet's zoom).
    pub(crate) fn sheet_reach(&self) -> f64 {
        PICK_RADIUS / f64::from(self.drawing.view.preview.zoom)
    }

    fn sheet_note_grips(&self, layouts: &[SheetLayout]) -> Vec<(egui::Pos2, LeaderGrip)> {
        if self.typing_sheet_note() || self.sheet_tool() || self.drawing.view.sheet_grab.is_some() {
            return Vec::new();
        }
        self.picked_sheet_note()
            .and_then(|(_, id)| note_layout(layouts, id))
            .map(note_layout_grips)
            .unwrap_or_default()
    }

    /// Note `id` with `grip` at `pos`.
    fn regripped(
        &self,
        rect: egui::Rect,
        layouts: &[SheetLayout],
        (sheet, id): (SheetId, SheetAnnotationId),
        grip: LeaderGrip,
        pos: egui::Pos2,
        alt: bool,
    ) -> Option<Regripped> {
        let ed = &self.drawing.editor;
        let was = ed.doc.sheet_annotation(sheet, id)?;
        let s = stand_in_ports(ed.doc.sheet(sheet)?);
        let map = self.paper_map(rect);
        let paper = map.to_world(pos);
        let aimed = |k: Option<usize>| {
            let mut spot = ed.sheet_spot(&s, paper, self.sheet_reach(), !alt);
            if let (Some(_), Anchor::Free(p), None) = (spot.viewport, spot.to, spot.shape)
                && let SheetAnnotation::Note { text, leaders, .. } = was
            {
                let on = k.and_then(|k| leaders.get(k)?.host);
                let on = matches!(on, Some(TagHost::Room(_)));
                let room = ed.room_for_leader(p, text, on).map(TagHost::Room);
                // (A fill in a room that a note reads the name of doesn't have one.)
                let named = |t: &str| t == "room" || t == "room_number";
                if spot.host.is_none() || drift_core::title_template::tokens(text).any(named) {
                    spot.host = room.or(spot.host);
                }
            }
            Regripped {
                note: with_leader(was, k, &spot, &s),
                sheet: s.clone(),
                spot: Some(spot),
            }
        };
        let k = match grip {
            LeaderGrip::New(_) => return Some(aimed(None)),
            LeaderGrip::Tip(k) => return Some(aimed(Some(k))),
            LeaderGrip::Bend(k) | LeaderGrip::Shoulder(k) | LeaderGrip::Curve(k) => k,
        };
        let path = note_layout(layouts, id)?.leaders.get(k)?;
        let mut note = was.clone();
        let SheetAnnotation::Note { leaders, .. } = &mut note else {
            return None;
        };
        let l = leaders.get_mut(k)?;
        match grip {
            LeaderGrip::Bend(_) => {
                let tip: DVec2 = ed.doc.sheet_leader_tip(&s, l)?;
                l.leader.shape = LeaderShape::Bent(paper - tip);
            }
            LeaderGrip::Shoulder(_) => {
                // Out from where it meets the text; very short turns the shoulder off.
                let reach = f64::from((pos.x - path.landing.x).abs()) / map.camera.scale;
                l.leader.shoulder = reach >= 0.5;
                if l.leader.shoulder {
                    l.leader.shoulder_len = reach.min(100.0);
                }
            }
            _ => {
                let (_, chord) = path.curve?;
                l.leader.shape = LeaderShape::Curved(notes::bow_through(pos, chord));
            }
        }
        Some(Regripped {
            note,
            sheet: s,
            spot: None,
        })
    }

    fn put_regripped(
        &mut self,
        (sheet, id): (SheetId, SheetAnnotationId),
        r: Regripped,
        label: &str,
        now: f64,
    ) {
        if self.say_locked(sheet, &[id].into()) {
            return;
        }
        if let Err(e) = self
            .drawing
            .editor
            .set_sheet_annotation_tied(sheet, &r.sheet, id, r.note, label)
        {
            self.set_status(format!("Leader not changed: {e}"), true, now);
        }
    }

    /// The picked note's grips, and the click after Add leader or Re-attach. True when the
    /// pointer is theirs this frame.
    pub(crate) fn sheet_leader_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        sheet: SheetId,
        layouts: &[SheetLayout],
    ) -> bool {
        let view = &mut self.drawing.view;
        if view.view_drag.is_some()
            || view.view_box.is_some()
            || view.sheet_anno_drag.is_some()
            || view.title_drag.is_some()
        {
            return false;
        }
        // (Both are of the sheet they began on, and a note that is still there.)
        let gone = |s: SheetId, id| {
            s != sheet || self.drawing.editor.doc.sheet_annotation(s, id).is_none()
        };
        if view.sheet_leader_aim.is_some_and(|a| gone(a.sheet, a.id)) {
            view.sheet_leader_aim = None;
        }
        if view
            .sheet_leader_drag
            .as_ref()
            .is_some_and(|d| gone(d.sheet, d.id))
        {
            view.sheet_leader_drag = None;
        }
        let (alt, now) = ui.input(|i| (i.modifiers.alt, i.time));
        if let Some(aim) = self.drawing.view.sheet_leader_aim {
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if response.clicked_by(PointerButton::Secondary) {
                self.drawing.view.sheet_leader_aim = None;
            } else if response.clicked_by(PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
            {
                self.drawing.view.sheet_leader_aim = None;
                let grip = aim.leader.map_or(LeaderGrip::New(pos), LeaderGrip::Tip);
                let label = match aim.leader {
                    Some(_) => "Re-attach leader",
                    None => "Add leader",
                };
                let at = (sheet, aim.id);
                if let Some(r) = self.regripped(rect, layouts, at, grip, pos, alt) {
                    self.put_regripped(at, r, label, now);
                }
            }
            return true;
        }
        // (A locked note's leaders stay as they are too.)
        let doc = &self.drawing.editor.doc;
        let stays = self.picked_sheet_note().is_some_and(|(s, n)| {
            let sheet = doc.sheet(s);
            sheet.is_some_and(|s| self.annotation_stays(s, n))
        });
        let grips = if stays {
            Vec::new()
        } else {
            self.sheet_note_grips(layouts)
        };
        let grip_at = |p: egui::Pos2| {
            grips
                .iter()
                .filter(|(g, _)| g.distance(p) <= 7.0)
                .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
                .map(|(_, grip)| *grip)
        };
        if self.drawing.view.sheet_leader_drag.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(grip) = grip_at(origin)
            && let Some((_, id)) = self.picked_sheet_note()
        {
            self.drawing.view.sheet_leader_drag = Some(SheetLeaderDrag { sheet, id, grip });
        }
        if let Some(drag) = self.drawing.view.sheet_leader_drag.clone() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if response.dragged_by(PointerButton::Primary) {
                return true;
            }
            self.drawing.view.sheet_leader_drag = None;
            let at = (sheet, drag.id);
            if response.drag_stopped_by(PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
                && let Some(r) = self.regripped(rect, layouts, at, drag.grip, pos, alt)
            {
                let label = match drag.grip {
                    LeaderGrip::New(_) => "Add leader",
                    LeaderGrip::Tip(_) => "Re-attach leader",
                    LeaderGrip::Bend(_) => "Bend leader",
                    LeaderGrip::Shoulder(_) => "Shoulder length",
                    LeaderGrip::Curve(_) => "Curve leader",
                };
                self.put_regripped(at, r, label, now);
            }
            return true;
        }
        let Some(grip) = response.hover_pos().and_then(grip_at) else {
            return false;
        };
        if response.clicked_by(PointerButton::Primary)
            && let Some((_, id)) = self.picked_sheet_note()
        {
            match grip {
                // A click on "+" (not a drag from it): the next click says where.
                LeaderGrip::New(_) => self.aim_sheet_leader(sheet, id, None, now),
                LeaderGrip::Tip(k)
                | LeaderGrip::Bend(k)
                | LeaderGrip::Shoulder(k)
                | LeaderGrip::Curve(k) => {
                    self.drawing.view.sheet_leader = Some((id, k));
                    self.drawing.view.sheet_note_typing = None;
                }
            }
        } else if response.clicked_by(PointerButton::Secondary) {
            // (Its note's menu.)
            return false;
        }
        ui.ctx().set_cursor_icon(match grip {
            LeaderGrip::New(_) => egui::CursorIcon::Crosshair,
            _ => egui::CursorIcon::Grab,
        });
        true
    }

    /// The picked leader, the picked note's grips, and a leader being dragged or aimed with
    /// what it would point at lit.
    pub(crate) fn paint_sheet_leaders(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        layouts: &[SheetLayout],
        dark: bool,
    ) {
        let colors = AnnotationColors::new(dark);
        if let Some((_, id, k)) = self.picked_sheet_leader()
            && let Some(l) = layouts.iter().find(|l| l.id == id)
            && let Some(leader) = note_layout(layouts, id).and_then(|n| n.leaders.get(k))
        {
            let stroke = egui::Stroke::new(2.5, colors.selected);
            let style = l.space.style(&l.style);
            notes::paint_leader(painter, leader, stroke, colors.selected, &style);
        }
        paint_grips(painter, &self.sheet_note_grips(layouts), dark);
        let v = &self.drawing.view;
        let held = match (&v.sheet_leader_drag, v.sheet_leader_aim) {
            (Some(d), _) => Some((d.sheet, d.id, Some(d.grip))),
            (None, Some(a)) => Some((a.sheet, a.id, a.leader.map(LeaderGrip::Tip))),
            (None, None) => None,
        };
        let (pos, alt) = painter
            .ctx()
            .input(|i| (i.pointer.latest_pos(), i.modifiers.alt));
        let (Some((sheet, id, grip)), Some(pos)) = (held, pos.filter(|p| rect.contains(*p))) else {
            return;
        };
        let grip = grip.unwrap_or(LeaderGrip::New(pos));
        let Some(r) = self.regripped(rect, layouts, (sheet, id), grip, pos, alt) else {
            return;
        };
        let doc = &self.drawing.editor.doc;
        let map = self.paper_map(rect);
        if let Some(SheetSpot {
            viewport: Some(i),
            shape: Some(shape),
            ..
        }) = r.spot
            && let Some(p) = r.sheet.viewports.get(i)
            && let Some(view) = doc.view(p.view)
        {
            let view = PlacedView::new(p.view, view, p);
            self.paint_lit_shape(painter, &map, &view, shape, dark);
        }
        let on = sheet_notes::SheetFields::at(doc, &r.sheet, sheet)
            .with_areas(self.drawing.view.tag_areas.clone());
        if let Some(l) = sheet_notes::layout_sheet_annotation(painter, &on, &map, id, &r.note) {
            l.paint(painter, AnnotationState::Preview, &colors);
        }
    }

    /// A model shape lit in a view on the sheet.
    pub(crate) fn paint_lit_shape(
        &self,
        painter: &egui::Painter,
        map: &crate::overlay::ScreenMap,
        view: &PlacedView,
        shape: Shape,
        dark: bool,
    ) {
        let clip = crate::app::sheet_annot_ui::view_clip(painter, map, view);
        let through = sheet_notes::port_map(map, view);
        crate::app::sheet_annot_ui::paint_shape(
            &painter.with_clip_rect(clip),
            &through,
            shape,
            theme::accent(dark),
        );
    }

    /// The right-click menu of the picked note.
    pub(crate) fn sheet_note_menu(&mut self, ui: &mut egui::Ui) {
        let Some((sheet, id)) = self.picked_sheet_note() else {
            return;
        };
        let now = ui.input(|i| i.time);
        let count = match self.drawing.editor.doc.sheet_annotation(sheet, id) {
            Some(SheetAnnotation::Note { leaders, .. }) => leaders.len(),
            _ => 0,
        };
        // The leader right-clicked, or the only one.
        let one = self
            .picked_sheet_leader()
            .map(|(_, _, k)| k)
            .or((count == 1).then_some(0));
        if ui.button("Add leader").clicked() {
            self.aim_sheet_leader(sheet, id, None, now);
            ui.close();
        }
        if let Some(k) = one {
            if ui.button("Re-attach leader").clicked() {
                self.aim_sheet_leader(sheet, id, Some(k), now);
                ui.close();
            }
            if ui.button("Remove leader").clicked() {
                self.remove_sheet_leader(sheet, id, k);
                ui.close();
            }
        }
        if count > 1 && ui.button("Remove all leaders").clicked() {
            if !self.say_locked(sheet, &[id].into())
                && let Some(a) = self.drawing.editor.doc.sheet_annotation(sheet, id).cloned()
            {
                let mut a = a;
                if let SheetAnnotation::Note { leaders, .. } = &mut a {
                    leaders.clear();
                }
                let _ = self
                    .drawing
                    .editor
                    .set_sheet_annotation(sheet, id, a, "Remove leaders");
            }
            self.drawing.view.sheet_leader = None;
            ui.close();
        }
        ui.separator();
        if ui.button("Delete note").clicked() {
            self.delete_picked_whole();
            ui.close();
        }
    }
}
