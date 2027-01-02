//! What an assistant proposes (#1068): shown as a ghost over the drawing until the user
//! accepts or rejects it.
//!
//! The drawing isn't touched meanwhile: the calls are tried on a copy of it
//! ([`crate::agent::propose`]), which takes the drawing's place when they are accepted, as one
//! undo step. That is allowed only while the drawing is as it was when it was copied; after an
//! edit the preview is made again first. So what is accepted is what was shown.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use drift_core::{EntityId, InstanceId};
use serde_json::{Value, json};

use crate::agent::{
    ToolOutput,
    propose::{Tried, Trying, try_calls},
};
use crate::*;

/// The tool's name.
pub(crate) const TOOL: &str = "propose";

/// A change an assistant proposes to a drawing.
pub(crate) struct Proposal {
    /// A number of its own.
    pub(crate) serial: u64,
    /// Whose it is ([`crate::agent::link::Job::client`]).
    pub(crate) client: u64,
    /// What it is, in the assistant's words.
    pub(crate) note: String,
    calls: Value,
    root: Option<PathBuf>,
    /// What was picked when it was proposed.
    picks: (BTreeSet<EntityId>, BTreeSet<InstanceId>),
    /// The drawing's revision that [`tried`](Self::tried) is of.
    revision: u64,
    /// What it would do; or why it can't.
    pub(crate) tried: Result<Tried, String>,
}

/// What a proposal draws: no colour the canvas has for something else (the accent is what is
/// picked, blue what can still move), and solid where what goes is dashed.
fn new_color(dark: bool) -> egui::Color32 {
    match dark {
        true => egui::Color32::from_rgb(0x3d, 0xd6, 0x8c),
        false => egui::Color32::from_rgb(0x0f, 0x8a, 0x4f),
    }
}

fn answer(json: Value, is_error: bool) -> ToolOutput {
    ToolOutput {
        json,
        image: None,
        is_error,
    }
}

/// "2 curves, 1 dimension".
fn said(counts: &BTreeMap<&str, usize>) -> String {
    let each = counts.iter().map(|(kind, n)| match (*kind, *n) {
        (kind, 1) => format!("1 {kind}"),
        ("block copy", n) => format!("{n} block copies"),
        (kind, n) => format!("{n} {kind}s"),
    });
    each.collect::<Vec<_>>().join(", ")
}

/// What a proposal would do, a line for each of adds, changes and deletes.
fn summary(tried: &Tried) -> Vec<String> {
    let mut lines: Vec<String> = ["Adds", "Changes", "Deletes"]
        .iter()
        .zip(&tried.counts)
        .filter(|(_, c)| !c.is_empty())
        .map(|(verb, c)| format!("{verb} {}", said(c)))
        .collect();
    if tried.settings {
        lines.push("Changes settings of the drawing".into());
    }
    if lines.is_empty() {
        lines.push("Changes something in the drawing that isn't counted here".into());
    }
    for (name, there) in tried.files.iter().map(|f| f.said()) {
        let over = if there {
            ", in place of the file there"
        } else {
            ""
        };
        lines.push(format!("Writes {name}{over}"));
    }
    lines
}

/// Why nothing can be proposed for, or accepted into, a drawing as it is.
fn busy(ed: &drift_edit::editor::Editor) -> Option<&'static str> {
    if ed.block_edit.is_some() {
        return Some("a block is being edited in place: that is to be finished first");
    }
    (ed.doc.in_transaction()).then_some("an edit is under way in Drift")
}

impl DriftApp {
    fn try_proposal(
        &self,
        ctx: &egui::Context,
        calls: &Value,
        picks: &(BTreeSet<EntityId>, BTreeSet<InstanceId>),
        root: Option<PathBuf>,
        picture: bool,
    ) -> Result<Tried, String> {
        if let Some(why) = busy(&self.drawing.editor) {
            return Err(why.into());
        }
        let on = Trying {
            doc: &self.drawing.editor.doc,
            prefs: &self.drawing.editor.prefs,
            path: self.drawing.file.path.clone(),
            root,
            ctx: ctx.clone(),
            picks,
        };
        try_calls(on, calls, picture)
    }

    /// The answer to [`TOOL`]: the calls are tried, and shown to the user if they work.
    pub(crate) fn propose(
        &mut self,
        ctx: &egui::Context,
        client: u64,
        args: &Value,
        root: Option<PathBuf>,
    ) -> ToolOutput {
        let error = |e: String| answer(json!({ "error": e }), true);
        let held = self.drawing.proposal.as_ref().map(|p| p.client);
        // (One whose assistant has gone is nobody's to wait for.)
        let waiting = |c: u64| (self.link.server.as_ref()).is_some_and(|s| s.is_connected(c));
        if held.is_some_and(|c| c != client && waiting(c)) {
            return error(
                "another assistant's proposal is waiting for the user's answer: nothing was \
                 proposed"
                    .into(),
            );
        }
        let Some(calls) = args["calls"].as_array() else {
            return error("`calls` (a list of {tool, args}) is required".into());
        };
        if calls.is_empty() {
            let was = self.drawing.proposal.take();
            if let Some(p) = &was {
                self.link.answered(p.serial);
            }
            return answer(json!({ "withdrawn": was.is_some() }), false);
        }
        let Some(note) = (args["note"].as_str().map(str::trim)).filter(|n| !n.is_empty()) else {
            return error("`note` is required: what the change is, in a few words".into());
        };
        // (As before any call: the fills of the user's last edit follow it.)
        self.drawing.editor.settle_areas();
        let ed = &self.drawing.editor;
        let picks = (ed.selection.clone(), ed.selected_instances.clone());
        let picture = args["render"].as_bool().unwrap_or(false);
        let calls = args["calls"].clone();
        let mut tried = match self.try_proposal(ctx, &calls, &picks, root.clone(), picture) {
            Ok(tried) => tried,
            Err(e) => return error(format!("{e} (nothing was proposed)")),
        };
        let out = ToolOutput {
            json: json!({
                "proposal": "shown to the user over the drawing, with Accept and Reject; nothing \
                             is changed yet. Tell them what it is and wait: your first call after \
                             they answer says which (`proposal_answer`)",
                "would": summary(&tried),
                "results_if_accepted": tried.results,
            }),
            image: tried.picture.take(),
            is_error: false,
        };
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let note: String = note.chars().take(200).collect();
        if let Some(p) = self.drawing.proposal.take() {
            self.link.answered(p.serial);
        }
        (self.link).await_answer(client, serial, &note, &self.drawing.file.name);
        self.drawing.proposal = Some(Proposal {
            serial,
            client,
            note,
            calls,
            root,
            picks,
            revision: self.drawing.editor.doc.revision(),
            tried: Ok(tried),
        });
        ctx.request_repaint();
        out
    }

    /// Whether the proposal's preview is of the drawing as it is.
    fn proposal_is_current(&self) -> bool {
        (self.drawing.proposal.as_ref())
            .is_some_and(|p| p.revision == self.drawing.editor.doc.revision())
    }

    /// Make the preview again, for the drawing as it is now.
    pub(crate) fn update_proposal(&mut self, ctx: &egui::Context) {
        self.abort_operation();
        let Some(mut p) = self.drawing.proposal.take() else {
            return;
        };
        self.drawing.editor.settle_areas();
        p.tried = (self.try_proposal(ctx, &p.calls, &p.picks, p.root.clone(), false))
            .map_err(|e| format!("It doesn't fit the drawing: {e}"));
        p.revision = self.drawing.editor.doc.revision();
        self.drawing.proposal = Some(p);
    }

    /// Make the proposed change, as one undo step: the copy it was tried on takes the drawing's
    /// place. One that isn't of the drawing as it is now is brought up to date instead.
    pub(crate) fn accept_proposal(&mut self, ctx: &egui::Context, now: f64) {
        self.abort_operation();
        if !self.proposal_is_current() || busy(&self.drawing.editor).is_some() {
            self.update_proposal(ctx);
            return;
        }
        let Some(mut p) = self.drawing.proposal.take_if(|p| p.tried.is_ok()) else {
            return;
        };
        // (What can fail goes first.)
        let Ok(tried) = &p.tried else { return };
        if let Some(e) = tried.files.iter().find_map(|f| f.write().err()) {
            p.tried = Err(format!(
                "Nothing was changed: a file couldn't be written ({e})"
            ));
            self.drawing.proposal = Some(p);
            return;
        }
        let Ok(tried) = p.tried else { return };
        self.catch_up_assistant(p.client);
        let ed = &mut self.drawing.editor;
        let layer = ed.doc.current_layer();
        let was: BTreeSet<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
        ed.doc = tried.doc;
        // (Which layer is current can change without an edit: it stays what the user has it.)
        if !tried.step.sets_current_layer() && ed.doc.layer(layer).is_some() {
            let _ = ed.doc.set_current_layer_unrecorded(layer);
        }
        let mut step = tried.step;
        step.label = format!("Assistant: {}", p.note);
        ed.history.push(step);
        // What it made is picked, so it shows; or else what the user has picked stays so.
        let made: BTreeSet<EntityId> = (ed.doc.iter())
            .filter(|(id, e)| !was.contains(id) && !e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        let any = !made.is_empty();
        if any {
            ed.selection = made;
        }
        ed.sync();
        if any {
            self.link.picked = Some((self.drawing.id, self.picks()));
        }
        self.settle_assistant(p.client);
        self.link.answered(p.serial);
        self.tell_answer(
            p.client,
            json!({ "answer": "accepted", "note": p.note, "results": tried.results }),
        );
        self.set_status(format!("Accepted: {} · Ctrl+Z to undo", p.note), false, now);
        ctx.request_repaint();
    }

    pub(crate) fn reject_proposal(&mut self, now: f64) {
        let Some(p) = self.drawing.proposal.take() else {
            return;
        };
        self.link.answered(p.serial);
        self.set_status(format!("Rejected: {}", p.note), false, now);
        self.tell_answer(p.client, json!({ "answer": "rejected", "note": p.note }));
    }

    /// The proposal over the model: what it would draw in green, and what would go
    /// dashed in red. Fainter once the drawing has changed under it.
    pub(crate) fn paint_proposal(&self, painter: &egui::Painter, map: &ScreenMap) {
        let Some(Ok(tried)) = self.drawing.proposal.as_ref().map(|p| p.tried.as_ref()) else {
            return;
        };
        let dark = painter.ctx().global_style().visuals.dark_mode;
        let strength = if self.proposal_is_current() {
            1.0
        } else {
            0.35
        };
        let (a, b) = (map.to_world(map.rect.min), map.to_world(map.rect.max));
        let (c, d) = (
            map.to_world(map.rect.left_bottom()),
            map.to_world(map.rect.right_top()),
        );
        let seen = drift_core::Bounds {
            min: a.min(b).min(c).min(d),
            max: a.max(b).max(c).max(d),
        };
        let green = new_color(dark).gamma_multiply(strength);
        for shape in tried.new.iter().filter(|s| s.bounds().intersects(&seen)) {
            parameters::paint_shape(painter, map, shape, egui::Stroke::new(2.0, green));
        }
        let red = theme::error_color(dark).gamma_multiply(strength);
        let tol = drift_core::tolerance::FLATTEN_PX / map.camera.scale;
        for shape in tried.gone.iter().filter(|s| s.bounds().intersects(&seen)) {
            let path: Vec<_> = (shape.flatten(tol).into_iter())
                .map(|p| map.to_screen(p))
                .collect();
            overlay::dashed(painter, &path, egui::Stroke::new(2.0, red), 5.0, 4.0);
        }
    }

    /// The panel at the top middle of the canvas that asks about the proposal.
    pub(crate) fn proposal_window(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.drawing.proposal else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let dark = ctx.global_style().visuals.dark_mode;
        let rect = self.drawing.view.canvas_rect;
        let current = self.proposal_is_current();
        let on_sheet = self.drawing.view.sheet_preview;
        let (mut yes, mut no, mut again) = (false, false, false);
        egui::Area::new(egui::Id::new("proposal"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(rect.center_top() + egui::vec2(0.0, 12.0))
            .constrain_to(rect)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::neutrals(dark).raised)
                    .stroke(egui::Stroke::new(1.0, theme::neutrals(dark).border))
                    .corner_radius(theme::radius::MENU)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        theme::dialog_title(ui, "The assistant proposes", false);
                        ui.label(&p.note);
                        match &p.tried {
                            Ok(tried) => {
                                for line in summary(tried) {
                                    theme::hint(ui, &line);
                                }
                                if tried.unseen {
                                    theme::hint(
                                        ui,
                                        "Not all of it shows on the canvas: only curves, block \
                                         copies and texts are drawn there.",
                                    );
                                }
                            }
                            Err(e) => {
                                ui.label(egui::RichText::new(e).color(theme::error_color(dark)));
                            }
                        }
                        if !current {
                            theme::hint(
                                ui,
                                "The drawing has changed since. Update the preview to see what \
                                 it would do now.",
                            );
                        } else if on_sheet {
                            theme::hint(ui, "It shows on the model, not on sheets.");
                        }
                        theme::dialog_buttons(ui, |ui| {
                            if !current || p.tried.is_err() {
                                again = ui.button("Update preview").clicked();
                            } else if p.tried.is_ok() {
                                yes = ui
                                    .button("Accept")
                                    .on_hover_text("Make this change, as one undo step")
                                    .clicked();
                            }
                            no = ui
                                .button("Reject")
                                .on_hover_text("Leave the drawing as it is, and tell the assistant")
                                .clicked();
                        });
                    });
            });
        if yes {
            self.accept_proposal(ctx, now);
        } else if no {
            self.reject_proposal(now);
        } else if again {
            self.update_proposal(ctx);
        }
    }
}
