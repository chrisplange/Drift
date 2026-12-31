//! Trace on a picked picture (#982): its strokes as curves over the picture, to look at and
//! set (Detail, Smoothness), then keep as a group or as a block. A trace is a starting
//! point: kept as a group it is picked, to clean up with the drawing's own tools.
//!
//! The trace being looked at is the editor's ([`drift_edit::trace::Tracing`]), so that an
//! assistant on the AI link sees and changes the same one (#983): asked from here (Ask the
//! assistant), it reviews Drift's trace or hands back line work of its own, and what comes
//! is this preview, said to be what it is, for the user to keep or not.

use drift_core::{Emphasis, Shape, SketchItem, UnderlayId};
use drift_edit::trace::{TraceOptions, TraceOrigin, TracePreview};

use crate::*;

/// How much of itself the picture shows while its trace is looked at.
const FADED: f32 = 0.35;

/// Where Trace… on a picture has it traced (Preferences → Experimental).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TraceWith {
    /// By Drift, on this computer.
    #[default]
    Here,
    /// By Drift and then an assistant on the AI link: the picture leaves the computer.
    Link,
    /// Asked each time.
    Ask,
}

impl TraceWith {
    pub(crate) const ALL: [Self; 3] = [Self::Here, Self::Link, Self::Ask];

    // (Named in Preferences, which the browser's Drift has no AI link page of.)
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Here => "On this computer",
            Self::Link => "Through the AI link",
            Self::Ask => "Ask each time",
        }
    }

    pub(crate) fn to_pref(self) -> &'static str {
        match self {
            Self::Here => "here",
            Self::Link => "link",
            Self::Ask => "ask",
        }
    }

    pub(crate) fn from_pref(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.to_pref() == text)
    }
}

/// The Trace panel of the picture whose trace is being looked at: how it is traced here and
/// what is to be done with it. (The trace itself is the editor's.)
pub(crate) struct Tracing {
    of: u64,
    pub(crate) id: UnderlayId,
    pub(crate) options: TraceOptions,
    /// What a block made of it is to be called.
    name: String,
    /// The picture is hidden once the trace is kept.
    hide: bool,
    /// Why it couldn't be traced, if it couldn't.
    refused: Option<String>,
    /// A trace under way on a thread of its own, to be taken when it is done (a newer one
    /// takes its place: what an older one finds is never looked at).
    waiting: Option<std::sync::mpsc::Receiver<Vec<Shape>>>,
    /// How many times it has been traced (for the tests: a frame that changes nothing
    /// mustn't trace again).
    pub(crate) started: u32,
    /// Not traced yet: where to have it traced is being asked (Ask each time).
    choosing: bool,
    /// Its trace was under way when its drawing left the front, and is to be started again
    /// now that it is back.
    resume: bool,
}

impl DriftApp {
    /// The panel for picture `id`, nothing traced yet.
    fn trace_panel(&self, id: UnderlayId) -> Tracing {
        let name = (self.drawing.editor.doc.underlay(id)).map_or(String::new(), |u| u.name.clone());
        Tracing {
            of: self.drawing.id,
            id,
            options: TraceOptions::default(),
            name,
            hide: true,
            refused: None,
            waiting: None,
            started: 0,
            choosing: false,
            resume: false,
        }
    }

    /// Start tracing picture `id`: trace it as it is usually done, and show that.
    pub(crate) fn start_trace(&mut self, ctx: &egui::Context, id: UnderlayId) {
        self.trace = Some(self.trace_panel(id));
        (self.drawing.editor).show_trace(id, Vec::new(), TraceOrigin::Traced);
        self.retrace(ctx);
    }

    /// Trace… was pressed on picture `id`: traced here, through the AI link as well, or
    /// asked which, as the preference has it.
    fn trace_pressed(&mut self, ctx: &egui::Context, id: UnderlayId, now: f64) {
        match self.trace_with {
            TraceWith::Here => self.start_trace(ctx, id),
            TraceWith::Link => {
                self.start_trace(ctx, id);
                self.ask_assistant(ctx, id, now);
            }
            TraceWith::Ask => {
                let mut panel = self.trace_panel(id);
                panel.choosing = true;
                self.trace = Some(panel);
                (self.drawing.editor).show_trace(id, Vec::new(), TraceOrigin::Traced);
                // (Not traced yet: an assistant asked meanwhile is given a trace, not none.)
                if let Some(preview) = &mut self.drawing.editor.tracing.preview {
                    preview.tracing = true;
                }
            }
        }
    }

    /// Ask an assistant on the AI link to help trace picture `id`. This is the user's leave
    /// for this drawing's pictures to go to it (they leave the computer).
    ///
    /// An assistant only acts when the user speaks to it, so nothing is sent: every answer
    /// Drift gives it says the picture is waiting, and words to start it with are put on
    /// the clipboard for the user to paste into its chat.
    pub(crate) fn ask_assistant(&mut self, ctx: &egui::Context, id: UnderlayId, now: f64) {
        let tracing = &mut self.drawing.editor.tracing;
        tracing.shared = true;
        tracing.asked = Some(id);
        let picture =
            (self.drawing.editor.doc.underlay(id)).map_or(String::new(), |u| u.name.clone());
        let name = &self.drawing.file.name;
        ctx.copy_text(format!(
            "Trace from Drift: please help me trace the picture \"{picture}\" ({id}) in \
             \"{name}\". Drift is holding the request for you (its answers carry `pending`); \
             use trace_image: review Drift's trace and tidy it, or for a photo get the \
             picture and put line work back. I'll keep the result in Drift. What I want: "
        ));
        #[cfg(not(target_arch = "wasm32"))]
        let connected =
            (self.link.server.as_ref()).map_or(0, crate::agent::link::LinkServer::connected);
        #[cfg(target_arch = "wasm32")]
        let connected = 0;
        let text = if !self.ai_link {
            "No assistant can be asked: the AI link is off (Preferences → Experimental). It \
             is traced on this computer; the request is on the clipboard for when the link \
             is on."
        } else if connected == 0 {
            "No assistant is connected yet: it is traced on this computer meanwhile. The \
             request is on the clipboard: paste it into your assistant's chat."
        } else {
            "Asked: the request is on the clipboard. Paste it into your assistant's chat. \
             The picture goes to the assistant when it asks for it."
        };
        self.set_status(text.into(), false, now);
    }

    /// Trace again, after a setting changed: on a thread of its own, so the app isn't held
    /// up (in the browser, which has none to give, here and now). The window is drawn again
    /// when it is done.
    fn retrace(&mut self, ctx: &egui::Context) {
        let Some(trace) = &mut self.trace else { return };
        trace.waiting = None;
        trace.choosing = false;
        trace.resume = false;
        trace.started += 1;
        let ed = &mut self.drawing.editor;
        // (Until it comes, what was there stays, as Drift's own from here on.)
        if let Some(preview) = &mut ed.tracing.preview {
            preview.origin = TraceOrigin::Traced;
            preview.tracing = true;
        }
        let job = match ed.trace_job(trace.id, &trace.options) {
            Ok(job) => job,
            Err(why) => {
                ed.tracing.set_shapes(Vec::new());
                if let Some(preview) = &mut ed.tracing.preview {
                    preview.tracing = false;
                }
                trace.refused = Some(why);
                return;
            }
        };
        trace.refused = None;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            ed.tracing.set_shapes(job.run());
            if let Some(preview) = &mut ed.tracing.preview {
                preview.tracing = false;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (done, waiting) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // (Nobody waiting any more: a newer trace took its place.)
                let _ = done.send(job.run());
                ctx.request_repaint();
            });
            trace.waiting = Some(waiting);
        }
    }

    /// A trace that came from its thread: the preview, unless an assistant's has taken its
    /// place meanwhile.
    fn traced(&mut self, shapes: Vec<Shape>) {
        let tracing = &mut self.drawing.editor.tracing;
        if let (Some(trace), Some(preview)) = (&self.trace, &mut tracing.preview)
            && trace.of == self.drawing.id
            && preview.picture == trace.id
            && preview.origin == TraceOrigin::Traced
        {
            preview.tracing = false;
            tracing.set_shapes(shapes);
        }
    }

    /// Take a trace that has finished on its thread.
    fn take_traced(&mut self) {
        let Some(trace) = &mut self.trace else { return };
        let Some(waiting) = &trace.waiting else {
            return;
        };
        match waiting.try_recv() {
            Ok(shapes) => {
                trace.waiting = None;
                self.traced(shapes);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                trace.refused = Some("The picture couldn't be traced".into());
                trace.waiting = None;
                if let Some(preview) = &mut self.drawing.editor.tracing.preview {
                    preview.tracing = false;
                }
            }
        }
    }

    /// Wait for the trace under way, if one is (tests: a frame doesn't).
    #[cfg(test)]
    pub(crate) fn wait_for_trace(&mut self) {
        if let Some(trace) = &mut self.trace
            && let Some(waiting) = trace.waiting.take()
            && let Ok(shapes) = waiting.recv()
        {
            self.traced(shapes);
        }
    }

    /// The trace being looked at in the drawing in front, with its panel, while its picture
    /// is still the one picked (else it is let go). One an assistant put there through the
    /// link gets its panel here.
    fn current_trace(&mut self) -> Option<(&mut Tracing, &TracePreview)> {
        self.take_traced();
        // (Another drawing came to the front: its own trace, if it has one, is looked at.)
        if self.trace.as_ref().is_some_and(|t| t.of != self.drawing.id) {
            self.trace = None;
        }
        let ed = &self.drawing.editor;
        let shown = ed.tracing.preview.as_ref().map(|p| p.picture);
        let here =
            shown.filter(|id| ed.selected_underlay == Some(*id) && ed.doc.underlay(*id).is_some());
        let Some(id) = here else {
            self.trace = None;
            self.drawing.editor.tracing.preview = None;
            return None;
        };
        if self.trace.as_ref().is_none_or(|t| t.id != id) {
            let mut panel = self.trace_panel(id);
            // (Its drawing left the front while it was being traced, and whoever waited for
            // the trace went with it: traced again, when its panel is next drawn.)
            panel.resume = (self.drawing.editor.tracing.preview.as_ref())
                .is_some_and(|p| p.tracing && p.origin == TraceOrigin::Traced);
            self.trace = Some(panel);
        }
        let preview = self.drawing.editor.tracing.preview.as_ref()?;
        let trace = self.trace.as_mut()?;
        // (An assistant's came while Drift's own was under way: that one isn't waited for.)
        if preview.origin != TraceOrigin::Traced {
            trace.waiting = None;
            trace.choosing = false;
            trace.resume = false;
        }
        Some((trace, preview))
    }

    /// Let go of the trace being looked at.
    fn drop_trace(&mut self) {
        self.trace = None;
        let tracing = &mut self.drawing.editor.tracing;
        if let Some(preview) = tracing.preview.take() {
            tracing.answered(preview.picture);
        }
    }

    /// The picture whose trace is being looked at: it is drawn faded.
    pub(crate) fn fade_traced(
        &mut self,
        mut pictures: Vec<(UnderlayId, drift_core::CanvasImage)>,
    ) -> Vec<(UnderlayId, drift_core::CanvasImage)> {
        if let Some(id) = self.current_trace().map(|(t, _)| t.id) {
            for (_, image) in pictures.iter_mut().filter(|(of, _)| *of == id) {
                image.opacity *= FADED;
            }
        }
        pictures
    }

    /// The trace being looked at, as it would be drawn.
    pub(crate) fn trace_preview(&mut self) -> Vec<SketchItem> {
        self.current_trace().map_or(Vec::new(), |(_, preview)| {
            (preview.shapes.iter())
                .map(|s| SketchItem::new(*s).with_emphasis(Emphasis::Preview))
                .collect()
        })
    }

    /// The Trace part of a picked picture's Inspector: the button that starts it, or its
    /// settings and what to do with it.
    pub(crate) fn trace_section(&mut self, ui: &mut egui::Ui, id: UnderlayId) {
        let now = ui.input(|i| i.time);
        if self.current_trace().is_none() {
            ui.add_space(4.0);
            if ui
                .button("Trace…")
                .on_hover_text(
                    "Draw the picture's lines as curves over it, to check and then keep: best \
                     for a clean line drawing. A trace is a starting point to clean up, not a \
                     finished drawing",
                )
                .clicked()
            {
                self.trace_pressed(ui.ctx(), id, now);
            }
            return;
        }
        if self.trace.as_ref().is_some_and(|t| t.resume) {
            self.retrace(ui.ctx());
        }
        theme::section(ui, "Trace");
        let asked = self.drawing.editor.tracing.asked == Some(id);
        let mut again = false;
        let mut ask = false;
        let mut done: Option<bool> = None;
        let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let ask_tip = "Ask an assistant connected through the AI link to help: it tidies \
                       Drift's trace (lettering and dimension lines out, broken edges joined) \
                       or, for a photo, draws the lines itself. The picture leaves this \
                       computer. What comes back is shown here for you to keep or not";
        if let Some((trace, preview)) = self.current_trace() {
            if trace.choosing {
                theme::hint(
                    ui,
                    "Trace it on this computer, or with an assistant's help?",
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    again |= ui
                        .button("On this computer")
                        .on_hover_text("Drift traces it here: nothing leaves this computer")
                        .clicked();
                    ask |= ui
                        .button("Ask the assistant")
                        .on_hover_text(ask_tip)
                        .clicked();
                    cancel |= ui.button("Cancel").clicked();
                });
            } else {
                // (Traced again when a slider is let go, not at every step of dragging it.)
                let mut slider =
                    |ui: &mut egui::Ui, value: &mut f64, range, suffix: &str, tip: &str| {
                        let r =
                            theme::value_slider(ui, value, range, suffix, false).on_hover_text(tip);
                        again |= r.drag_stopped() || (r.changed() && !r.dragged());
                    };
                theme::row(ui, "Detail", |ui| {
                    slider(
                        ui,
                        &mut trace.options.detail,
                        2.0..=40.0,
                        " px",
                        "Strokes shorter than this many of the picture's pixels are left out",
                    );
                });
                theme::row(ui, "Smoothness", |ui| {
                    slider(
                        ui,
                        &mut trace.options.smoothness,
                        0.5..=5.0,
                        " px",
                        "How far a curve may lie from the stroke it stands for: more gives \
                         fewer, smoother curves",
                    );
                });
                theme::row(ui, "Symmetry", |ui| {
                    again |= theme::checkbox(ui, &mut trace.options.symmetry, "")
                        .on_hover_text(
                            "A part that nearly mirrors itself left to right is made to: one \
                             side is traced and mirrored",
                        )
                        .changed();
                });
                theme::row(ui, "Lettering", |ui| {
                    let mut keep = !trace.options.ignore_text;
                    if theme::checkbox(ui, &mut keep, "")
                        .on_hover_text("Trace lettering too (a dimension's figures, a caption)")
                        .changed()
                    {
                        trace.options.ignore_text = !keep;
                        again = true;
                    }
                });
                let n = preview.shapes.len();
                let said = match (&trace.refused, preview.origin) {
                    (Some(why), _) => why.clone(),
                    (None, _) if trace.waiting.is_some() || preview.tracing => {
                        "Tracing…".to_owned()
                    }
                    (None, _) if n == 0 => "Nothing was found to trace.".to_owned(),
                    (None, TraceOrigin::Redraw) => format!(
                        "{n} curves, redrawn by the assistant: not a trace. Proportions are \
                         approximate; compare with the picture."
                    ),
                    (None, TraceOrigin::Lines) => format!(
                        "{n} curves, traced from the assistant's line drawing of it. Compare \
                         with the picture."
                    ),
                    (None, TraceOrigin::Reviewed) => {
                        format!("{n} curves: Drift's trace, tidied by the assistant. Check it.")
                    }
                    (None, TraceOrigin::Traced) if asked => format!(
                        "{n} curves, traced here. Waiting for the assistant: paste the \
                         request into its chat."
                    ),
                    (None, TraceOrigin::Traced) => format!(
                        "{n} curves. A starting point: check it, then clean it up once kept."
                    ),
                };
                // (Room for two lines whatever it says, so that the buttons under it don't
                // move as a trace arrives: a click on Keep or Cancel just then would miss.)
                let room = 2.0 * ui.text_style_height(&egui::TextStyle::Small) + 4.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), room),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_height(room);
                        theme::hint(ui, &said);
                    },
                );
                theme::row(ui, "Hide picture", |ui| {
                    theme::checkbox(ui, &mut trace.hide, "").on_hover_text(
                        "Hide the picture once the trace is kept (it stays in the Layers panel)",
                    );
                });
                theme::row(ui, "Block name", |ui| {
                    theme::row_field(ui, egui::TextEdit::singleline(&mut trace.name));
                });
                let any = n > 0 && trace.waiting.is_none() && !preview.tracing;
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(any, |ui| {
                        if ui
                            .button("Keep")
                            .on_hover_text(
                                "Add the curves to the drawing as a group, picked, to clean up \
                                 (Delete, Join, Simplify, Mirror). One undo step",
                            )
                            .clicked()
                        {
                            done = Some(false);
                        }
                        if ui
                            .button("Make block")
                            .on_hover_text(
                                "Make a block of the curves and place one copy where the \
                                 picture is",
                            )
                            .clicked()
                        {
                            done = Some(true);
                        }
                    });
                    cancel |= ui.button("Cancel").clicked();
                });
                ui.add_space(2.0);
                ask |= ui
                    .button("Ask the assistant")
                    .on_hover_text(ask_tip)
                    .clicked();
            }
        }
        if again {
            self.retrace(ui.ctx());
        }
        if ask {
            if self.trace.as_ref().is_some_and(|t| t.choosing) {
                self.retrace(ui.ctx());
            }
            self.ask_assistant(ui.ctx(), id, now);
        }
        if let Some(block) = done {
            self.keep_trace(block, now);
        } else if cancel {
            self.drop_trace();
        }
    }

    /// Keep the trace being looked at, as a group or (`block`) as a block, and say what was
    /// done. The picture is hidden with it if asked, in the same undo step.
    pub(crate) fn keep_trace(&mut self, block: bool, now: f64) {
        let Some((trace, preview)) = self.current_trace() else {
            return;
        };
        let (id, hide, name) = (trace.id, trace.hide, trace.name.clone());
        let shapes = preview.shapes.clone();
        let ed = &mut self.drawing.editor;
        let kept = if block {
            ed.keep_trace_as_block(&name, &shapes)
                .map(|_| format!("Made the block {} of {} curves", name.trim(), shapes.len()))
        } else {
            ed.keep_trace(&name, &shapes).map(|curves| {
                format!(
                    "Kept {} curves as a group: clean it up with Delete, Join, Simplify and Mirror",
                    curves.len()
                )
            })
        };
        match kept {
            Ok(said) => {
                if hide {
                    let picked = (ed.selection.clone(), ed.selected_instances.clone());
                    ed.update_underlay(id, "Hide picture", |u| u.visible = false);
                    ed.history.squash_last(2, "Trace picture");
                    (ed.selection, ed.selected_instances) = picked;
                }
                self.drop_trace();
                self.set_status(said, false, now);
            }
            Err(why) => self.set_status(format!("The trace wasn't kept: {why}"), true, now),
        }
    }
}
