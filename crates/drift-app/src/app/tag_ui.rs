//! Tags on a sheet: Tag all, and what a note's leaders point at in words and fields.

use drift_core::{DVec2, SheetAnnotation, SheetId, SheetLeader, TagHost};
use drift_edit::sheet_annotations::SheetPort;
use drift_edit::tags::TagKind;
use drift_render::Camera;
use eframe::egui;

use crate::DriftApp;
use crate::overlay::ScreenMap;
use crate::sheet_notes::{SheetFields, SheetShape, layout_sheet_annotation};

impl DriftApp {
    /// Tag all, in a view's right-click menu: what there is of each kind without a tag.
    pub(crate) fn tag_all_menu(&mut self, ui: &mut egui::Ui) {
        let Some((sheet, port)) = self.picked_port() else {
            return;
        };
        let mut chosen = None;
        ui.menu_button("Tag all", |ui| {
            let ed = &mut self.drawing.editor;
            let views = ed.doc.sheet(sheet).map(|s| ed.doc.placed_views(s));
            let Some(view) = views.and_then(|v| v.into_iter().nth(port.index)) else {
                return;
            };
            for kind in TagKind::ALL {
                let n = ed.untagged_in(sheet, &view, kind).len();
                let row = egui::Button::new(format!("{} ({n})", kind.label()));
                if ui.add_enabled(n > 0, row).clicked() {
                    chosen = Some(kind);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("A tag for each that this view shows and that has none on this sheet");
        if let Some(kind) = chosen {
            let now = ui.input(|i| i.time);
            self.tag_all_in(ui.ctx(), sheet, port, kind, now);
        }
    }

    /// To lay a sheet's texts out at the size they print, so that how far the sheet is zoomed changes
    /// nothing: its world is paper mm.
    fn paper_painter(&self, ctx: &egui::Context) -> (egui::Painter, ScreenMap) {
        let rect = self.drawing.view.canvas_rect;
        let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), rect);
        let map = ScreenMap {
            rect: egui::Rect::from_center_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)),
            camera: Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: f64::from(crate::annotations::PT_PER_MM),
            },
        };
        (painter, map)
    }

    /// Where the texts of `sheet` (sheet `id`) are on the paper (mm), each with its frame.
    pub(crate) fn sheet_texts(
        &self,
        ctx: &egui::Context,
        id: SheetId,
        sheet: &drift_core::Sheet,
    ) -> Vec<(drift_core::SheetAnnotationId, drift_core::Bounds)> {
        let (painter, map) = self.paper_painter(ctx);
        let on = SheetFields::at(&self.drawing.editor.doc, sheet, id)
            .with_facts(self.drawing.view.facts.clone());
        crate::sheet_notes::layout_sheet_annotations_typing(&painter, &on, &map, None)
            .iter()
            .filter(|l| !matches!(l.shape, SheetShape::Line(_)))
            .filter_map(|l| Some((l.id, text_box(l)?)))
            .map(|(id, r)| {
                let (a, b) = (map.to_world(r.min), map.to_world(r.max));
                let b = drift_core::Bounds {
                    min: a.min(b),
                    max: a.max(b),
                };
                (id, b)
            })
            .collect()
    }

    /// Tag all of `kind` in the picked view.
    pub(crate) fn tag_all(&mut self, ctx: &egui::Context, kind: TagKind, now: f64) {
        match self.picked_port() {
            Some((sheet, port)) => self.tag_all_in(ctx, sheet, port, kind, now),
            None => self.set_status("Pick a view on a sheet first".into(), true, now),
        }
    }

    fn tag_all_in(
        &mut self,
        ctx: &egui::Context,
        sheet: SheetId,
        port: SheetPort,
        kind: TagKind,
        now: f64,
    ) {
        let Some(s) = self.drawing.editor.doc.sheet(sheet).cloned() else {
            return;
        };
        if self.drawing.editor.block_edit.is_some() {
            self.set_status("Finish editing the block first".into(), true, now);
            return;
        }
        let (painter, map) = self.paper_painter(ctx);
        let scale = map.camera.scale;
        let taken = self.sheet_texts(ctx, sheet, &s);
        let taken = taken.into_iter().map(|(_, b)| b).collect();
        let ed = &mut self.drawing.editor;
        // The areas of all there are, for the tags to be as big as what they will say.
        let shapes = ed.fill_shapes();
        let fills = shapes
            .iter()
            .map(|(f, s)| (TagHost::Fill(*f), s.region.area));
        let rooms = ed.room_shapes();
        let rooms = rooms
            .iter()
            .filter_map(|(r, s)| Some((TagHost::Room(*r), s.own()?)));
        let areas = std::rc::Rc::new(fills.chain(rooms).collect());
        let areas = std::rc::Rc::new(drift_edit::legends::SheetFacts::of_areas(areas));
        let size = |doc: &drift_core::Document, s: &drift_core::Sheet, a: &SheetAnnotation| {
            let on = SheetFields::at(doc, s, sheet).with_facts(std::rc::Rc::clone(&areas));
            let id = drift_core::SheetAnnotationId(0);
            let l = layout_sheet_annotation(&painter, &on, &map, id, a);
            let r = l
                .as_ref()
                .and_then(text_box)
                .map_or(egui::Vec2::ZERO, |r| r.size());
            DVec2::new(f64::from(r.x), f64::from(r.y)) / scale
        };
        let unmarked = ed.doc.unmarked_openings();
        let area = drift_draft::sheet::drawing_area(&s);
        match ed.tag_all(sheet, port, kind, taken, area, &size) {
            Ok(made) if made.is_empty() => {
                let what = kind.count(0);
                let what = what.trim_start_matches("0 ");
                self.set_status(format!("No {what} here without a tag"), false, now);
            }
            Ok(made) => {
                self.set_status(format!("Tagged {}", kind.count(made.len())), false, now);
                self.pick_sheet_annotations(made.into_iter().collect());
            }
            Err(e) => self.set_status(format!("Tag all: {e}"), true, now),
        }
        if self.drawing.editor.doc.unmarked_openings() < unmarked {
            // (A block being edited is drawn on sheets from a copy, which hasn't got them.)
            self.drawing.finished_preview = None;
        }
    }

    /// The fields a note can read from what its leaders point at, with what each is.
    pub(crate) fn host_fields(
        &self,
        sheet: SheetId,
        a: &SheetAnnotation,
    ) -> Vec<(&'static str, &'static str)> {
        let doc = &self.drawing.editor.doc;
        let (SheetAnnotation::Note { leaders, .. }, Some(s)) = (a, doc.sheet(sheet)) else {
            return Vec::new();
        };
        let on = SheetFields::at(doc, s, sheet);
        // (A leader at a bare spot in a room is put on it once the note reads it.)
        let spots = leaders
            .iter()
            .filter(|l| l.port.is_some() && l.host.is_none());
        let in_room = spots
            .filter_map(|l| match l.leader.to {
                drift_core::Anchor::Free(p) => self.drawing.editor.room_round(p),
                _ => None,
            })
            .next()
            .is_some();
        let has = |(key, _): &(&str, &str)| {
            on.host_reads(key, leaders).is_some()
                || in_room && matches!(*key, "room" | "room_number" | "area")
        };
        drift_core::tags::TOKENS.into_iter().filter(has).collect()
    }

    /// What a leader points at, in words: "Door D01", "Chair".
    pub(crate) fn host_name(&self, sheet: SheetId, l: &SheetLeader) -> Option<String> {
        let doc = &self.drawing.editor.doc;
        let host = SheetFields::at(doc, doc.sheet(sheet)?, sheet).host(l)?;
        Some(match host {
            TagHost::Opening(o) => {
                let o = doc.opening(o)?;
                let mark = o.mark.as_deref().unwrap_or_default();
                format!("{} {mark}", o.kind().label()).trim_end().to_owned()
            }
            TagHost::Wall(_) => "Wall".to_owned(),
            TagHost::Copy(i) => doc.block(doc.instance(i)?.block)?.name.clone(),
            TagHost::Fill(_) => "Fill".to_owned(),
            TagHost::Room(r) => format!("Room {}", doc.room(r)?.title())
                .trim_end()
                .to_owned(),
        })
    }
}

/// The box round a note's text and its frame, or a dimension's text.
fn text_box(l: &crate::sheet_notes::SheetLayout) -> Option<egui::Rect> {
    let text = l.text_rect()?;
    Some(match &l.shape {
        SheetShape::Note(n) if n.outline.is_empty() && n.frame != drift_core::NoteFrame::None => {
            text.expand(crate::notes::FRAME_ROOM)
        }
        SheetShape::Note(n) => text.union(egui::Rect::from_points(&n.outline)),
        _ => text,
    })
}
