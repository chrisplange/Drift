//! Rooms on the canvas: their labels, picking one, and what the Inspector says of it.

use crate::app::inspector::Skeleton;
use drift_core::{DVec2, RoomId};
use drift_edit::tools::ToolKind;
use eframe::egui;

use crate::DriftApp;
use crate::overlay::{self, OverlayColors, ScreenMap};
use crate::theme;

/// A room's label on the canvas.
pub(crate) struct RoomLabel {
    pub id: RoomId,
    /// Its name, and its area under it.
    lines: [std::sync::Arc<egui::Galley>; 2],
    pub rect: egui::Rect,
}

/// What is being typed into a room's field: the room, whether it is the number, and the text.
pub(crate) type RoomText = (RoomId, bool, String);

impl DriftApp {
    /// The rooms' labels where they are on the canvas. (They are to work by, and don't print:
    /// a sheet has tags.)
    pub(crate) fn room_labels(
        &mut self,
        painter: &egui::Painter,
        map: &ScreenMap,
        color: egui::Color32,
    ) -> Vec<RoomLabel> {
        let ed = &mut self.drawing.editor;
        if !self.show_dimensions || ed.block_edit.is_some() || ed.doc.rooms().len() == 0 {
            return Vec::new();
        }
        let shapes = ed.room_shapes();
        let picked = ed.selected_room;
        let mut out = Vec::new();
        for (id, room) in ed.doc.rooms() {
            let shape = shapes.get(&id);
            let area = shape.and_then(|s| s.area.as_ref());
            let wide = area.map(|a| {
                let b = a.region.bounds;
                map.camera.turn.sides(b.max - b.min) * map.camera.scale
            });
            let at = map.to_screen(room.at);
            if !map.rect.expand(200.0).contains(at) {
                continue;
            }
            let said = match shape {
                Some(s) if s.shares.is_some() => "Same area".to_owned(),
                _ => ed.doc.room_area_text(shape.and_then(|s| s.own())),
            };
            let title = match room.title() {
                t if t.is_empty() => "Room".to_owned(),
                t => t,
            };
            let lines = [(title, 13.0), (said, 11.0)].map(|(t, size)| {
                painter.layout_no_wrap(t, egui::FontId::proportional(size), color)
            });
            let size = egui::vec2(
                lines[0].size().x.max(lines[1].size().x),
                lines[0].size().y + lines[1].size().y,
            );
            // (Only in a room it fits in: over the walls it would be in their way.)
            let fits = |w: DVec2| w.x >= f64::from(size.x) && w.y >= f64::from(size.y);
            if picked != Some(id) && !wide.is_none_or(fits) {
                continue;
            }
            let rect = egui::Rect::from_center_size(at, size);
            out.push(RoomLabel { id, lines, rect });
        }
        out
    }

    /// The picked room's area lit, and the labels.
    pub(crate) fn paint_rooms(
        &mut self,
        painter: &egui::Painter,
        map: &ScreenMap,
        colors: &OverlayColors,
    ) {
        let theme = painter.ctx().theme();
        let color = painter.ctx().style_of(theme).visuals.weak_text_color();
        let labels = self.room_labels(painter, map, color);
        let picked = self.drawing.editor.selected_room;
        if let Some(id) = picked
            && self.show_dimensions
            && let Some(shape) = self.drawing.editor.room_shapes().get(&id)
            && let Some(area) = &shape.area
        {
            overlay::region_fill(
                painter,
                map,
                &area.region,
                colors.window.gamma_multiply(0.2),
            );
        }
        for l in &labels {
            let color = if picked == Some(l.id) {
                colors.window
            } else {
                color
            };
            let mut y = l.rect.top();
            for g in &l.lines {
                let x = l.rect.center().x - g.size().x / 2.0;
                painter.galley_with_override_text_color(egui::pos2(x, y), g.clone(), color);
                y += g.size().y;
            }
        }
    }

    /// Pick room `id`, alone.
    pub(crate) fn pick_room(&mut self, id: RoomId) {
        self.clear_model_picks();
        self.drawing.view.view_set = None;
        self.drawing.picked_view = None;
        self.drawing.editor.set_active(None);
        self.drawing.editor.selected_room = Some(id);
    }

    /// The picked room, while it is all that is picked: not a dimension or a view either, which
    /// the editor doesn't know of.
    pub(crate) fn picked_room(&self) -> Option<RoomId> {
        let d = &self.drawing;
        let other = d.selected_constraint.is_some()
            || d.selected_leader.is_some()
            || d.picked_view.is_some();
        // (On a sheet, what is picked is the sheet's.)
        let hidden = d.view.sheet_preview;
        d.editor.picked_room().filter(|_| !other && !hidden)
    }

    /// A click on a room's label picks the room, and one more on it goes past, to what is under
    /// it; one elsewhere lets it go. What is lit under the pointer comes first. True if it was
    /// used.
    pub(crate) fn room_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
        pos: Option<egui::Pos2>,
    ) -> bool {
        // (Once anything else is picked it is let go for good, never to come back unseen.)
        if self.drawing.editor.selected_room.is_some() && self.picked_room().is_none() {
            self.drawing.editor.selected_room = None;
        }
        let idle = self.tool.kind() == ToolKind::Select && !self.tool.is_busy();
        let Some(pos) = pos.filter(|_| idle) else {
            return false;
        };
        let labels = self.room_labels(ui.painter(), map, egui::Color32::GRAY);
        let on = labels.iter().find(|l| l.rect.expand(2.0).contains(pos));
        let plain = ui.input(|i| !i.modifiers.any());
        let clicked = response.clicked_by(egui::PointerButton::Primary);
        let twice = response.double_clicked_by(egui::PointerButton::Primary);
        let ed = &self.drawing.editor;
        // (Not a fill: a hatched floor is under all of it.)
        let lit = ed.hovered.is_some()
            || ed.hovered_text.is_some()
            || ed.hovered_instance.is_some()
            || ed.hovered_seg.is_some();
        let picked = ed.selected_room;
        let on = on.map(|l| l.id).filter(|id| {
            let again = clicked && !twice && picked == Some(*id);
            plain && !lit && !again
        });
        match on {
            Some(id) if clicked || twice => {
                self.pick_room(id);
                self.drawing.room_naming = twice;
                true
            }
            Some(_) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                false
            }
            None => {
                if clicked {
                    self.drawing.editor.selected_room = None;
                }
                false
            }
        }
    }

    /// One of a room's texts: what is typed is kept as it is typed, in one undo step.
    fn room_text_row(&mut self, ui: &mut egui::Ui, id: RoomId, number: bool) {
        let Some(room) = self.drawing.editor.doc.room(id).cloned() else {
            return;
        };
        let now = if number { &room.number } else { &room.name };
        // (The drawing keeps it trimmed: a space just typed is still there.)
        let mut text = match &self.drawing.room_text {
            Some((of, n, t)) if (*of, *n) == (id, number) && t.trim() == now => t.clone(),
            _ => now.clone(),
        };
        let (label, most) = if number {
            ("Number", drift_core::rooms::NUMBER)
        } else {
            ("Name", drift_core::rooms::NAME)
        };
        theme::row(ui, label, |ui| {
            let field = egui::TextEdit::singleline(&mut text)
                .id_salt(("room", label))
                .char_limit(most)
                .desired_width(ui.available_width());
            let r = theme::field(ui, field);
            if !number && std::mem::take(&mut self.drawing.room_naming) {
                r.request_focus();
                let mut state = egui::TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
                let all = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(text.chars().count()),
                );
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), r.id);
            }
            if !r.changed() {
                return;
            }
            self.drawing.room_text = Some((id, number, text.clone()));
            // (A space at the end changes nothing yet.)
            if text.trim() == now {
                return;
            }
            let mut to = room.clone();
            let (field, label) = if number {
                (&mut to.number, "Room number")
            } else {
                (&mut to.name, "Room name")
            };
            *field = text;
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.set_room(id, to);
            self.commit_typing(label, Some(&format!("{id} {label}")));
        });
    }

    /// The Inspector for a picked room. False if none is.
    pub(crate) fn room_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
        let Some(id) = self.picked_room() else {
            return false;
        };
        let Some(room) = self.drawing.editor.doc.room(id).cloned() else {
            return false;
        };
        let shapes = self.drawing.editor.room_shapes();
        let shape = shapes.get(&id);
        // (Its number and name over what it is: the section under is the room's too.)
        sk.title(ui, Some(ToolKind::Room), &room.title(), "Room");
        if theme::fold_header(ui, "inspector_room", "Room", true) {
            self.room_text_row(ui, id, true);
            self.room_text_row(ui, id, false);
            let doc = &self.drawing.editor.doc;
            let area = doc.room_area_text(shape.and_then(|s| s.own()));
            theme::row(ui, "Area", |ui| {
                ui.label(area);
            });
            match shape {
                Some(s) if s.area.is_none() => {
                    ui.weak("Nothing closes round its point.");
                }
                Some(s) => {
                    if let Some(first) = s.shares.and_then(|r| doc.room(r)) {
                        ui.weak(format!("{} has this area.", first.title()));
                    }
                }
                None => {}
            }
            let mut lines = room.lines;
            if theme::checkbox(ui, &mut lines, "Drawn lines bound it")
                .on_hover_text("Walls always do. For an open plan divided by lines.")
                .changed()
            {
                let to = drift_core::Room { lines, ..room };
                self.drawing.editor.change_room(id, to, "Room bounds");
            }
        }
        self.room_views_row(ui, id);
        let picking = self.drawing.editor.repick_room == Some(id);
        if ui
            .add(egui::Button::new("Re-pick area").selected(picking))
            .on_hover_text("Click inside the area it is to have")
            .clicked()
        {
            if self.tool.kind() != ToolKind::Room {
                self.switch_tool(ToolKind::Room);
            }
            self.drawing.editor.repick_room = Some(id);
            self.drawing.editor.selected_room = Some(id);
        }
        true
    }
}
