//! Trace on a picked picture (#982): its strokes as curves over the picture, to look at and
//! set (Detail, Smoothness), then keep as a group or as a block. A trace is a starting
//! point: kept as a group it is picked, to clean up with the drawing's own tools.

use drift_core::{Emphasis, Shape, SketchItem, UnderlayId};
use drift_edit::trace::TraceOptions;

use crate::*;

/// How much of itself the picture shows while its trace is looked at.
const FADED: f32 = 0.35;

/// A trace being looked at: of which picture of which drawing, how, and what came of it.
pub(crate) struct Tracing {
    of: u64,
    pub(crate) id: UnderlayId,
    pub(crate) options: TraceOptions,
    pub(crate) shapes: Vec<Shape>,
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
}

impl DriftApp {
    /// Start tracing picture `id`: trace it as it is usually done, and show that.
    pub(crate) fn start_trace(&mut self, ctx: &egui::Context, id: UnderlayId) {
        let name = (self.drawing.editor.doc.underlay(id)).map_or(String::new(), |u| u.name.clone());
        self.trace = Some(Tracing {
            of: self.drawing.id,
            id,
            options: TraceOptions::default(),
            shapes: Vec::new(),
            name,
            hide: true,
            refused: None,
            waiting: None,
            started: 0,
        });
        self.retrace(ctx);
    }

    /// Trace again, after a setting changed: on a thread of its own, so the app isn't held
    /// up (in the browser, which has none to give, here and now). The window is drawn again
    /// when it is done.
    fn retrace(&mut self, ctx: &egui::Context) {
        let Some(trace) = &mut self.trace else { return };
        trace.waiting = None;
        trace.started += 1;
        let job = match self.drawing.editor.trace_job(trace.id, &trace.options) {
            Ok(job) => job,
            Err(why) => {
                trace.shapes.clear();
                trace.refused = Some(why);
                return;
            }
        };
        trace.refused = None;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            trace.shapes = job.run();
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

    /// Take a trace that has finished on its thread.
    fn take_traced(&mut self) {
        if let Some(trace) = &mut self.trace
            && let Some(waiting) = &trace.waiting
        {
            match waiting.try_recv() {
                Ok(shapes) => {
                    trace.shapes = shapes;
                    trace.waiting = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    trace.refused = Some("The picture couldn't be traced".into());
                    trace.waiting = None;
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
            trace.shapes = shapes;
        }
    }

    /// The trace being looked at, if it is of the drawing in front and its picture is still
    /// the one picked (else it is let go).
    fn current_trace(&mut self) -> Option<&mut Tracing> {
        self.take_traced();
        let here = self.trace.as_ref().is_some_and(|t| {
            t.of == self.drawing.id
                && self.drawing.editor.selected_underlay == Some(t.id)
                && self.drawing.editor.doc.underlay(t.id).is_some()
        });
        if !here {
            self.trace = None;
        }
        self.trace.as_mut()
    }

    /// The picture whose trace is being looked at: it is drawn faded.
    pub(crate) fn fade_traced(
        &mut self,
        mut pictures: Vec<(UnderlayId, drift_core::CanvasImage)>,
    ) -> Vec<(UnderlayId, drift_core::CanvasImage)> {
        if let Some(id) = self.current_trace().map(|t| t.id) {
            for (_, image) in pictures.iter_mut().filter(|(of, _)| *of == id) {
                image.opacity *= FADED;
            }
        }
        pictures
    }

    /// The trace being looked at, as it would be drawn.
    pub(crate) fn trace_preview(&mut self) -> Vec<SketchItem> {
        self.current_trace().map_or(Vec::new(), |t| {
            t.shapes
                .iter()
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
                self.start_trace(ui.ctx(), id);
            }
            return;
        }
        theme::section(ui, "Trace");
        let mut again = false;
        let mut done: Option<bool> = None;
        let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if let Some(trace) = self.current_trace() {
            // (Traced again when a slider is let go, not at every step of dragging it.)
            let mut slider =
                |ui: &mut egui::Ui, value: &mut f64, range, suffix: &str, tip: &str| {
                    let r = theme::value_slider(ui, value, range, suffix, false).on_hover_text(tip);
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
                    "How far a curve may lie from the stroke it stands for: more gives fewer, \
                     smoother curves",
                );
            });
            theme::row(ui, "Symmetry", |ui| {
                again |= theme::checkbox(ui, &mut trace.options.symmetry, "")
                    .on_hover_text(
                        "A part that nearly mirrors itself left to right is made to: one side \
                         is traced and mirrored",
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
            let said = match &trace.refused {
                Some(why) => why.clone(),
                None if trace.waiting.is_some() => "Tracing…".to_owned(),
                None if trace.shapes.is_empty() => "Nothing was found to trace.".to_owned(),
                None => format!(
                    "{} curves. A starting point: check it, then clean it up once kept.",
                    trace.shapes.len()
                ),
            };
            // (Room for two lines whatever it says, so that the buttons under it don't move
            // as a trace arrives: a click on Keep or Cancel just then would miss.)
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
            let any = !trace.shapes.is_empty() && trace.waiting.is_none();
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
                            "Make a block of the curves and place one copy where the picture is",
                        )
                        .clicked()
                    {
                        done = Some(true);
                    }
                });
                cancel |= ui.button("Cancel").clicked();
            });
        }
        if again {
            self.retrace(ui.ctx());
        }
        if let Some(block) = done {
            self.keep_trace(block, now);
        } else if cancel {
            self.trace = None;
        }
    }

    /// Keep the trace being looked at, as a group or (`block`) as a block, and say what was
    /// done. The picture is hidden with it if asked, in the same undo step.
    pub(crate) fn keep_trace(&mut self, block: bool, now: f64) {
        let Some(trace) = self.trace.take() else {
            return;
        };
        let ed = &mut self.drawing.editor;
        let kept = if block {
            ed.keep_trace_as_block(&trace.name, &trace.shapes).map(|_| {
                format!(
                    "Made the block {} of {} curves",
                    trace.name.trim(),
                    trace.shapes.len()
                )
            })
        } else {
            ed.keep_trace(&trace.name, &trace.shapes).map(|curves| {
                format!(
                    "Kept {} curves as a group: clean it up with Delete, Join, Simplify and Mirror",
                    curves.len()
                )
            })
        };
        match kept {
            Ok(said) => {
                if trace.hide {
                    let picked = (ed.selection.clone(), ed.selected_instances.clone());
                    ed.update_underlay(trace.id, "Hide picture", |u| u.visible = false);
                    ed.history.squash_last(2, "Trace picture");
                    (ed.selection, ed.selected_instances) = picked;
                }
                self.set_status(said, false, now);
            }
            Err(why) => {
                self.set_status(format!("The trace wasn't kept: {why}"), true, now);
                self.trace = Some(trace);
            }
        }
    }
}
