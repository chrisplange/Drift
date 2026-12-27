//! Simplify (#918) in the app: the command, the review panel that says what it did and lets
//! each pass and the tolerance be changed with the drawing following, and the original
//! geometry kept to show over the result.
//!
//! The panel never holds a preview: what is on the canvas is the drawing, simplified. A
//! change in the panel undoes that Simplify and makes another with the new settings, so
//! there is always one undo step (or none, where nothing was to be done), and **Use as drawn**
//! is that step undone.

use std::collections::BTreeSet;

use drift_core::EntityId;
use drift_edit::editor::Editor;
use drift_geom::simplify::{Options, Pass, Plan};

use crate::*;

/// The least and most the panel's tolerance goes to (mm): from below anything drawn to a
/// millimetre, past which Simplify changes what was meant.
const TOLERANCE: std::ops::RangeInclusive<f64> = 1e-6..=1.0;

/// The Simplify review panel's state.
pub(crate) struct Review {
    /// The curves it is of (none: the whole drawing).
    only: Option<BTreeSet<EntityId>>,
    pub(crate) options: Options,
    /// The tolerance Simplify chose for these curves.
    default_tolerance: f64,
    /// The slider's value while it is dragged (the drawing follows when it is let go).
    sliding: f64,
    /// What the Simplify now in the drawing did.
    pub(crate) plan: Plan,
    /// Whether that made an undo step (nothing to do makes none).
    applied: bool,
    /// The undo steps there were before it, and the last one's name: the drawing as the
    /// panel found it.
    base: (usize, Option<String>),
}

/// What the panel calls each pass.
fn pass_label(pass: Pass) -> &'static str {
    match pass {
        Pass::Degenerate => "Curves with no length",
        Pass::Duplicates => "Curves drawn twice",
        Pass::Overlaps => "Overlapping curves",
        Pass::Join => "Pieces end to end",
        Pass::Arcs => "Arcs from segments",
        Pass::Gaps => "Ends that miss",
    }
}

fn pass_on(options: &mut Options, pass: Pass) -> &mut bool {
    match pass {
        Pass::Degenerate => &mut options.degenerate,
        Pass::Duplicates => &mut options.duplicates,
        Pass::Overlaps => &mut options.overlaps,
        Pass::Join => &mut options.join,
        Pass::Arcs => &mut options.arcs,
        Pass::Gaps => &mut options.gaps,
    }
}

/// What a pass did, beside its name: how many curves it took away, or what it made of them.
fn pass_count(plan: &Plan, pass: Pass) -> String {
    let (made, removed) = (plan.made(pass), plan.removed(pass));
    match pass {
        _ if made == 0 => "none".into(),
        Pass::Arcs => format!("{made} from {}", removed + made),
        _ => removed.to_string(),
    }
}

impl DriftApp {
    /// A length with its unit; one too small for the drawing's decimals in millimetres, to
    /// its first figure ("0.0003 mm"), not as nothing.
    fn small_length(&self, mm: f64) -> String {
        let units = self.drawing.editor.doc.units();
        if mm > 0.0 && units.format_length(mm) == units.format_length(0.0) {
            let places = (-mm.log10().floor()).clamp(0.0, 12.0) as usize;
            format!("{mm:.places$} mm")
        } else {
            units.format_readout(mm)
        }
    }

    /// Simplify the picked curves, or everything if no curve is picked, say what was done
    /// and open the review panel. What changed is shown as it was, over the drawing.
    pub(crate) fn simplify(&mut self, now: f64) {
        self.abort_operation();
        let ed = &self.drawing.editor;
        let picked: BTreeSet<EntityId> = ed
            .selection
            .iter()
            .copied()
            .filter(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
            .collect();
        let only = (!picked.is_empty()).then_some(picked);
        let (curves, _) = ed.simplify_curves(only.as_ref());
        let tolerance =
            Editor::simplify_tolerance(&curves).clamp(*TOLERANCE.start(), *TOLERANCE.end());
        self.drawing.simplify_review = Some(Review {
            only,
            options: Options::new(tolerance),
            default_tolerance: tolerance,
            sliding: tolerance,
            plan: Plan::default(),
            applied: false,
            base: (
                ed.history.undo_depth(),
                ed.history.undo_label().map(str::to_owned),
            ),
        });
        self.drawing.simplified_from = None;
        self.resimplify(Options::new(tolerance), now);
    }

    /// Whether the drawing is still as the review panel left it: its Simplify is the last
    /// step, or, where that made none, nothing was done since.
    fn review_holds(&self) -> bool {
        let history = &self.drawing.editor.history;
        self.drawing.simplify_review.as_ref().is_some_and(|r| {
            if r.applied {
                history.undo_depth() == r.base.0 + 1 && history.undo_label() == Some("Simplify")
            } else {
                history.undo_depth() == r.base.0 && history.undo_label() == r.base.1.as_deref()
            }
        })
    }

    /// The review panel's state, while the drawing is as it left it.
    #[cfg(test)]
    pub(crate) fn simplify_review(&self) -> Option<&Review> {
        self.drawing
            .simplify_review
            .as_ref()
            .filter(|_| self.review_holds())
    }

    /// Simplify again with `options`, in place of the Simplify the review panel made: that
    /// one is undone first, so the drawing is the original simplified once, whatever was
    /// tried before.
    pub(crate) fn resimplify(&mut self, options: Options, now: f64) {
        if !self.review_holds() {
            self.drawing.simplify_review = None;
            return;
        }
        let Some(mut review) = self.drawing.simplify_review.take() else {
            return;
        };
        if review.applied {
            self.drawing.editor.undo();
            review.applied = false;
        }
        review.options = options;
        review.sliding = options.tolerance;
        let hidden = self
            .drawing
            .simplified_from
            .as_ref()
            .is_some_and(|s| s.hidden);
        self.drawing.simplified_from = None;
        match self.drawing.editor.simplify(review.only.as_ref(), &options) {
            Ok(done) => {
                review.applied = !done.plan.is_empty();
                let text = if review.applied {
                    let said =
                        drift_edit::simplify::summary(&done.plan, |mm| self.small_length(mm));
                    self.drawing.simplified_from = Some(crate::SimplifiedFrom {
                        depth: self.drawing.editor.history.undo_depth(),
                        before: done.before,
                        hidden,
                    });
                    format!("{said} The original shows dashed until the next change.")
                } else if review.only.is_some() {
                    "Nothing to simplify in what is picked".into()
                } else {
                    "Nothing to simplify".into()
                };
                review.plan = done.plan;
                self.set_status(text, false, now);
            }
            Err(why) => {
                review.plan = Plan::default();
                self.set_status(why, true, now);
            }
        }
        self.drawing.simplify_review = Some(review);
    }

    /// Put the drawing back as it was before Simplify, and close the panel.
    pub(crate) fn simplify_use_as_drawn(&mut self, now: f64) {
        if self.review_holds()
            && let Some(review) = self.drawing.simplify_review.take()
            && review.applied
        {
            self.drawing.editor.undo();
        }
        self.drawing.simplify_review = None;
        self.drawing.simplified_from = None;
        self.set_status("As drawn: nothing simplified".into(), false, now);
    }

    /// What the last Simplify changed, as it was, if the drawing is still as Simplify left
    /// it.
    pub(crate) fn simplified_from(&self) -> Option<&crate::SimplifiedFrom> {
        let history = &self.drawing.editor.history;
        let from = self.drawing.simplified_from.as_ref();
        from.filter(|s| s.depth == history.undo_depth() && history.undo_label() == Some("Simplify"))
    }

    /// Show or hide the original geometry of the last Simplify.
    pub(crate) fn toggle_simplify_original(&mut self, now: f64) {
        if self.simplified_from().is_none() {
            let why = "Nothing to show: the drawing has changed since it was simplified";
            self.set_status(why.into(), false, now);
            return;
        }
        if let Some(s) = self.drawing.simplified_from.as_mut() {
            s.hidden = !s.hidden;
            let text = if s.hidden {
                "Original geometry hidden"
            } else {
                "Original geometry shown, dashed"
            };
            self.set_status(text.into(), false, now);
        }
    }

    /// The review panel, at the canvas's top right while the drawing is as Simplify left
    /// it: a switch and a count for each pass, the tolerance, how far anything moved, and
    /// Keep or Use as drawn. Any change makes the drawing follow.
    pub(crate) fn simplify_review_window(&mut self, ctx: &egui::Context) {
        if self.drawing.simplify_review.is_none() {
            return;
        }
        // (Something else was done to the drawing: the panel has nothing more to say.)
        if !self.review_holds() {
            self.drawing.simplify_review = None;
            return;
        }
        let Some(review) = self.drawing.simplify_review.as_ref() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let dark = ctx.global_style().visuals.dark_mode;
        let rect = self.drawing.view.canvas_rect;
        let mut options = review.options;
        let mut sliding = review.sliding;
        let default_tolerance = review.default_tolerance;
        let plan = review.plan.clone();
        let (moved, sag) = (plan.moved(), plan.sag());
        let moved_text = (moved > drift_core::tolerance::SAME).then(|| self.small_length(moved));
        let sag_text = (sag > drift_core::tolerance::SAME).then(|| self.small_length(sag));
        let tolerance_text = self.small_length(sliding);
        let original = self.simplified_from().map(|s| !s.hidden);
        let mut show_original = original.unwrap_or(false);
        let (mut keep, mut as_drawn, mut slid) = (false, false, false);
        egui::Area::new(egui::Id::new("simplify_review"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(rect.right_top() + egui::vec2(-12.0, 12.0))
            .constrain_to(rect)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::neutrals(dark).raised)
                    .stroke(egui::Stroke::new(1.0, theme::neutrals(dark).border))
                    .corner_radius(theme::radius::MENU)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(250.0);
                        keep = theme::dialog_title(ui, "Simplify", true);
                        for pass in Pass::ALL {
                            ui.horizontal(|ui| {
                                theme::checkbox(ui, pass_on(&mut options, pass), pass_label(pass));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| theme::hint(ui, &pass_count(&plan, pass)),
                                );
                            });
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Tolerance");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let reset = ui
                                        .add_enabled(
                                            sliding != default_tolerance,
                                            egui::Button::new("Reset").small(),
                                        )
                                        .on_hover_text(
                                            "Back to the tolerance chosen for these curves",
                                        );
                                    if reset.clicked() {
                                        sliding = default_tolerance;
                                        slid = true;
                                    }
                                    theme::hint(ui, &tolerance_text);
                                },
                            );
                        });
                        ui.spacing_mut().slider_width = ui.available_width();
                        let slider = ui
                            .add(
                                egui::Slider::new(&mut sliding, TOLERANCE)
                                    .logarithmic(true)
                                    .show_value(false),
                            )
                            .on_hover_text(
                                "How far apart is the same place. Nothing but a recognised \
                                 arc moves farther than this",
                            );
                        // (The drawing follows when the slider is let go, not at every step
                        // of a drag: each step simplifies the whole drawing again.)
                        slid |= slider.drag_stopped() || (slider.changed() && !slider.dragged());
                        ui.add_space(4.0);
                        match (&moved_text, &sag_text) {
                            (None, None) if plan.is_empty() => {
                                theme::hint(ui, "Nothing to simplify with these settings.");
                            }
                            _ => {
                                if let Some(moved) = &moved_text {
                                    theme::hint(ui, &format!("Nothing moved more than {moved}."));
                                }
                                if let Some(sag) = &sag_text {
                                    theme::hint(
                                        ui,
                                        &format!("Arcs stand up to {sag} off their segments."),
                                    );
                                }
                            }
                        }
                        ui.add_enabled_ui(original.is_some(), |ui| {
                            theme::checkbox(ui, &mut show_original, "Show original");
                        });
                        theme::dialog_buttons(ui, |ui| {
                            keep |= ui.button("Keep").clicked();
                            as_drawn = ui
                                .button("Use as drawn")
                                .on_hover_text("Undo the Simplify and close")
                                .clicked();
                        });
                    });
            });
        if as_drawn {
            self.simplify_use_as_drawn(now);
            return;
        }
        if keep {
            self.drawing.simplify_review = None;
            return;
        }
        if let (Some(was), Some(s)) = (original, self.drawing.simplified_from.as_mut())
            && was != show_original
        {
            s.hidden = !show_original;
        }
        let Some(review) = self.drawing.simplify_review.as_mut() else {
            return;
        };
        review.sliding = sliding;
        let mut changed = options != review.options;
        if slid && sliding != review.options.tolerance {
            options.tolerance = sliding;
            changed = true;
        }
        if changed {
            self.resimplify(options, now);
        }
    }
}
