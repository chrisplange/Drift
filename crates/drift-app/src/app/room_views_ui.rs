//! Elevations of a room drawn from its plan (a prototype, off until ticked in Preferences →
//! Experimental): asked for in a room's Inspector or an elevation mark's menu, kept as the plan
//! has them after every edit, and a click on a window or a cabinet in one picks it in the plan.
//! The work is `drift_edit::room_views`.

use std::collections::BTreeSet;

use drift_core::openings::FamilyKind;
use drift_core::{AnnotationId, DVec2, EntityId, Kind, RoomId};
use drift_edit::room_views::{Missing, RoomReport, Thing};

use crate::*;

pub(crate) const SWITCH: &str = "Draw a room\u{2019}s elevations from its plan";

/// The heights asked for before a room's elevations can be drawn.
#[derive(Clone, Debug)]
pub(crate) struct RoomAsk {
    at: DVec2,
    mark: Option<AnnotationId>,
    /// Each with what is typed for it.
    rows: Vec<(Missing, String)>,
    error: Option<String>,
}

/// What a drawing keeps of its rooms' elevations while it is open.
#[derive(Default)]
pub(crate) struct RoomViews {
    pub ask: Option<RoomAsk>,
    /// The drawing's revision they were last looked at in.
    seen: Option<u64>,
    /// What was drawn on them that the last change of the plan may have left wrong.
    pub look_at: BTreeSet<EntityId>,
}

/// What is usual, for the field to start with: in inches, or in mm.
fn usual(m: &Missing, imperial: bool) -> &'static str {
    match (m, imperial) {
        (Missing::Walls, true) => "8'",
        (Missing::Walls, false) => "2400 mm",
        (Missing::Sill(_), true) => "36\"",
        (Missing::Sill(_), false) => "900 mm",
        (Missing::Opening(_), true) => "80\"",
        (Missing::Opening(_), false) => "2100 mm",
    }
}

impl DriftApp {
    /// Draw a room's elevations, or ask first for the heights the plan doesn't say.
    pub(crate) fn draw_room_views(&mut self, at: DVec2, mark: Option<AnnotationId>) {
        let missing = match self.drawing.editor.room_heights_missing(at) {
            Ok(missing) => missing,
            Err(why) => {
                self.status_error_next = Some(why);
                return;
            }
        };
        if !missing.is_empty() {
            let imperial = self.imperial();
            let rows = missing
                .into_iter()
                .map(|m| (m, usual(&m, imperial).to_owned()));
            self.drawing.room_views.ask = Some(RoomAsk {
                at,
                mark,
                rows: rows.collect(),
                error: None,
            });
            return;
        }
        self.abort_operation();
        match self.drawing.editor.make_room_views(at, mark) {
            Ok(report) => {
                let mut said =
                    "Drew the room\u{2019}s elevations, to the right of the plan".to_owned();
                for note in &report.notes {
                    said.push_str(&format!(". {note}"));
                }
                self.status_next = Some(said);
                self.drawing.room_views.seen = Some(self.drawing.editor.doc.revision());
            }
            Err(why) => self.status_error_next = Some(format!("No elevations were drawn: {why}")),
        }
    }

    /// A picked room's button.
    pub(crate) fn room_views_row(&mut self, ui: &mut egui::Ui, id: RoomId) {
        if !self.room_views {
            return;
        }
        let Some(at) = self.drawing.editor.doc.room(id).map(|r| r.at) else {
            return;
        };
        if ui
            .button("Draw elevations")
            .on_hover_text(
                "The room\u{2019}s four walls as the plan has them, with their doors, windows and \
                 cabinets. They follow the plan, and what you draw on them goes along",
            )
            .clicked()
        {
            self.draw_room_views(at, None);
        }
    }

    /// The same for a mark that stands in a room: whether it was drawn, or asked about.
    pub(crate) fn mark_in_room(&self, id: AnnotationId) -> Option<DVec2> {
        let ed = &self.drawing.editor;
        let drift_core::Annotation::Elevation { at, .. } = ed.doc.annotation(id)? else {
            return None;
        };
        let at = *at;
        (self.room_views && ed.room_heights_missing(at).is_ok()).then_some(at)
    }

    /// Asks for the heights the plan doesn't say.
    pub(crate) fn room_heights_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.drawing.room_views.ask.take() else {
            return;
        };
        let (mut draw, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::new("room_heights"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                theme::dialog_title(ui, "How high is it?", false);
                ui.label("The plan doesn\u{2019}t say these yet. The elevations need them.");
                ui.add_space(6.0);
                for (k, (what, text)) in ask.rows.iter_mut().enumerate() {
                    let label = self.missing_label(what);
                    theme::row(ui, &label, |ui| {
                        let field = egui::TextEdit::singleline(text)
                            .id_salt(("room_height", k))
                            .desired_width(ui.available_width());
                        if theme::field(ui, field).changed() {
                            ask.error = None;
                        }
                    });
                }
                if let Some(e) = &ask.error {
                    ui.colored_label(theme::error_color(ui.visuals().dark_mode), e);
                }
                draw |= ui.input(|i| i.key_pressed(egui::Key::Enter));
                theme::dialog_buttons(ui, |ui| {
                    cancel |= ui.button("Cancel").clicked();
                    let dark = ui.visuals().dark_mode;
                    draw |= ui
                        .add(theme::primary_button("Draw elevations", dark))
                        .clicked();
                });
            });
        if modal.should_close() || cancel {
            return;
        }
        if !draw {
            self.drawing.room_views.ask = Some(ask);
            return;
        }
        let ed = &mut self.drawing.editor;
        let read = |(what, text): &(Missing, String)| {
            let value = ed
                .evaluate_text(text, Kind::Length)
                .map_err(|e| e.to_string())?
                .value;
            let least = if matches!(what, Missing::Sill(_)) {
                0.0
            } else {
                1.0
            };
            if value >= least {
                Ok((*what, value))
            } else {
                Err("A height must be more than 0".to_owned())
            }
        };
        match ask.rows.iter().map(read).collect::<Result<Vec<_>, _>>() {
            Ok(said) if ed.say_room_heights(&said) => self.draw_room_views(ask.at, ask.mark),
            Ok(_) => {}
            Err(why) => {
                ask.error = Some(why);
                self.drawing.room_views.ask = Some(ask);
            }
        }
    }

    fn missing_label(&self, m: &Missing) -> String {
        let named = |o| {
            let opening = self.drawing.editor.doc.opening(o);
            let kind = opening.map_or(FamilyKind::Opening, |o| o.kind()).label();
            // (W01, as the plan has it: its kind only where it has no mark.)
            let mark = opening.and_then(|o| o.mark.clone());
            mark.filter(|m| !m.is_empty())
                .unwrap_or_else(|| kind.into())
        };
        match m {
            Missing::Walls => "Ceiling".into(),
            Missing::Sill(o) => format!("{} sill", named(*o)),
            Missing::Opening(o) => format!("{} height", named(*o)),
        }
    }

    /// Once a frame: draw them again if the plan changed, as part of the step that changed it.
    pub(crate) fn follow_rooms(&mut self) {
        let ed = &self.drawing.editor;
        let revision = ed.doc.revision();
        if self.drawing.room_views.seen == Some(revision)
            || !ed.has_room_views()
            || self.tool.is_busy()
            || ed.doc.in_transaction()
            || ed.block_edit.is_some()
        {
            return;
        }
        let report = self.drawing.editor.follow_room_views();
        self.drawing.room_views.seen = Some(self.drawing.editor.doc.revision());
        if let Some(report) = report {
            self.tell_rooms(report);
        }
    }

    fn tell_rooms(&mut self, report: RoomReport) {
        let mut said: Vec<String> = Vec::new();
        if report.put_back > 0 && report.lines == 0 {
            said.push(
                "That line is drawn from the plan, so it was put back: change the window, \
                 cabinet or wall it is of"
                    .into(),
            );
        }
        if report.to_look_at > 0 {
            said.push(format!(
                "Elevations updated. {} drawn on them may need a look",
                match report.to_look_at {
                    1 => "1 thing".to_owned(),
                    n => format!("{n} things"),
                }
            ));
        }
        said.extend(report.lost.iter().map(|l| format!("Lost: {l}")));
        said.extend(report.notes.iter().cloned());
        // (Until they have been looked at: the next edit doesn't put them right.)
        self.drawing.room_views.look_at.extend(report.look_at);
        if !said.is_empty() {
            self.status_next = Some(said.join(". "));
        }
    }

    /// In the status bar: what may be wrong on the elevations, to pick it.
    pub(crate) fn room_views_pill(&mut self, ui: &mut egui::Ui) {
        let doc = &self.drawing.editor.doc;
        let look = &mut self.drawing.room_views.look_at;
        look.retain(|id| doc.contains(*id));
        if look.is_empty() {
            return;
        }
        let color = ui.visuals().warn_fg_color;
        let text = egui::RichText::new("Elevations: have a look").color(color);
        if ui
            .button(text)
            .on_hover_text(
                "Pick what was drawn on them that the plan\u{2019}s change may have left wrong",
            )
            .clicked()
        {
            let look = std::mem::take(&mut self.drawing.room_views.look_at);
            self.drawing.editor.selection = look;
        }
    }

    /// A plain click on a window, a door or a cabinet in an elevation picks it in the plan, so
    /// what is changed is the thing itself.
    pub(crate) fn pick_through_elevation(&mut self) {
        let ed = &mut self.drawing.editor;
        // (At a line's middle, a click picks that.)
        let mut picked = ed.selection.iter().chain(&ed.selected_midpoints);
        let (Some(id), None) = (picked.next().copied(), picked.next()) else {
            return;
        };
        if let Some(thing @ (Thing::Opening(_) | Thing::Copy(_))) = ed.drawn_from(id) {
            ed.pick_thing(thing);
        }
    }

    /// Preferences → Experimental.
    pub(crate) fn room_views_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Room elevations");
        let small = |ui: &mut egui::Ui, text: &str| {
            ui.label(egui::RichText::new(text).small().weak());
        };
        small(ui, "A prototype: it may change, or go.");
        theme::checkbox(ui, &mut self.room_views, SWITCH);
        if self.room_views {
            small(
                ui,
                "Pick a room and choose Draw elevations in the Inspector, or right-click an \
                 elevation mark in one and choose Make view.",
            );
        }
    }
}
