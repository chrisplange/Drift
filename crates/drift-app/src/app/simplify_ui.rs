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

/// How long each pass takes to land on the canvas when a file is shown being cleaned up
/// (seconds), and how much of that its originals take to fade.
const LANDING: f64 = 0.45;
const FADE: f64 = 0.3;
/// More changed curves than this land all at once: drawing them over the canvas every frame
/// would be slower than the fade is long.
const MOST_LANDING: usize = 3_000;
/// More curves than this, and what Repair would do isn't worked out beforehand: it takes
/// as long as the Simplify itself.
const MOST_TO_TRY: usize = 20_000;
/// Repair is offered for a file that just came in where it would take away this part of
/// its curves or more (and at least [`REPAIR_FEWEST`]): a drawing made of pieces.
const REPAIR_PART: f64 = 0.2;
const REPAIR_FEWEST: usize = 8;

/// The options Repair simplifies with: every pass, points on their own too.
fn repair_options(tolerance: f64) -> Options {
    drift_edit::simplify::repair_options(tolerance)
}

/// How many curves a plan takes away.
fn taken_away(plan: &Plan) -> usize {
    plan.changes.iter().map(|c| c.removed.len()).sum()
}

/// The most changed curves shown as they were (dashed) at once: with more in view than
/// this the canvas would slow under them, so they show once the view is closer.
pub(crate) const MOST_ORIGINALS: usize = 4_000;

/// The Simplify review panel's state.
pub(crate) struct Review {
    /// The curves it is of (none: the whole drawing).
    only: Option<BTreeSet<EntityId>>,
    /// They are what a file just brought in: simplified among themselves, the rest of the
    /// drawing not looked at.
    alone: bool,
    pub(crate) options: Options,
    /// The tolerance Simplify chose for these curves.
    default_tolerance: f64,
    /// The tolerance that mends them where they come faulty from another program
    /// ([`Editor::repair_tolerance`]): what **Repair** sets.
    repair_tolerance: f64,
    /// How many curves there were, and how many of them Repair would take away: said in
    /// the panel while it would do more than the Simplify in the drawing has. None where
    /// it wasn't worked out (a drawing too big to try twice).
    repair_gain: Option<(usize, usize)>,
    /// The curves of [`only`](Self::only) as the Simplify in the drawing left them: those
    /// still there and those it made. None with `only` none.
    result: Option<BTreeSet<EntityId>>,
    /// How many points on their own the Simplify in the drawing removed.
    pub(crate) strays: usize,
    /// The slider's value while it is dragged (the drawing follows when it is let go).
    sliding: f64,
    /// What the Simplify now in the drawing did.
    pub(crate) plan: Plan,
    /// Whether that made an undo step (nothing to do makes none).
    applied: bool,
    /// The history as that Simplify left it (see [`Mark`]).
    mark: Mark,
    /// The group or block that was open for editing: Simplify is of what is in it, so with
    /// another open (or none) the panel's switches would simplify something else.
    scope: Option<drift_core::GroupId>,
}

/// What the AI Assist button says of itself. (Not in a browser, which has no AI link.)
#[cfg(not(target_arch = "wasm32"))]
const ASSIST_HINT: &str = "Not what you wanted? Ask an AI assistant connected to Drift to look \
                           at this result and improve it. Drift keeps what was tried for it \
                           and puts words to start it with on the clipboard: paste them into \
                           the assistant's chat";

/// The Reduce to outline panel's state.
pub(crate) struct OutlineReview {
    /// The curves it is of (none: the whole drawing), as they were before it.
    only: Option<BTreeSet<EntityId>>,
    /// The part of the whole area below which a closed area is small, as the drawing now
    /// is reduced with.
    pub(crate) detail: f64,
    /// The slider's value while it is dragged (the drawing follows when it is let go).
    sliding: f64,
    /// What the Reduce to outline now in the drawing did.
    pub(crate) done: Option<drift_edit::outline::Outlined>,
    /// The curves of [`only`](Self::only) as it left them. None with `only` none.
    result: Option<BTreeSet<EntityId>>,
    /// Whether that made an undo step.
    applied: bool,
    /// The history as it left it (see [`Mark`]).
    mark: Mark,
    /// The group or block that was open for editing.
    scope: Option<drift_core::GroupId>,
}

/// The detail slider runs from a two-hundredth of the whole (most stays) to a fifth (only
/// the largest parts), evenly by ratio.
const DETAIL: std::ops::RangeInclusive<f64> = 0.005..=0.2;

/// Where on the slider (0 at the left, where least stays, to 1) `detail` is.
fn detail_place(detail: f64) -> f64 {
    let (least, most) = (DETAIL.start().ln(), DETAIL.end().ln());
    let detail = detail.clamp(*DETAIL.start(), *DETAIL.end());
    (most - detail.ln()) / (most - least)
}

/// The detail at `place` on the slider.
fn detail_at(place: f64) -> f64 {
    let (least, most) = (DETAIL.start().ln(), DETAIL.end().ln());
    (most - place.clamp(0.0, 1.0) * (most - least)).exp()
}

/// The detail as the panel says it: the smallest area that keeps its own outline.
fn detail_text(detail: f64) -> String {
    let percent = detail * 100.0;
    match percent < 1.0 {
        true => format!("areas over {percent:.1}%"),
        false => format!("areas over {percent:.0}%"),
    }
}

/// Where the undo history stands: how many steps have been recorded, and the names of the
/// step to undo and the step to redo. While it reads the same, nothing has been done to the
/// drawing, undone or redone. (Not how many steps can be undone: a full history forgets
/// its oldest step for each new one, and stays as long.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    recorded: u64,
    undo: Option<String>,
    redo: Option<String>,
}

/// What the panel calls each pass.
fn pass_label(pass: Pass) -> &'static str {
    match pass {
        Pass::Degenerate => "Curves with no length",
        Pass::Duplicates => "Curves drawn twice",
        Pass::Overlaps => "Overlapping curves",
        Pass::Join => "Pieces end to end",
        Pass::Arcs => "Arcs from segments",
        Pass::Curves => "Smooth curves from segments",
        Pass::Smooth => "Joints nearly smooth",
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
        Pass::Curves => &mut options.curves,
        Pass::Smooth => &mut options.smooth,
        Pass::Gaps => &mut options.gaps,
    }
}

/// What a pass did, beside its name: how many curves it took away, or what it made of them.
fn pass_count(plan: &Plan, pass: Pass) -> String {
    let (made, removed) = (plan.made(pass), plan.removed(pass));
    match pass {
        _ if made == 0 => "none".into(),
        Pass::Arcs | Pass::Curves => format!("{made} from {}", removed + made),
        Pass::Smooth => made.to_string(),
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

    /// Where the undo history stands now.
    pub(crate) fn history_mark(&self) -> Mark {
        let history = &self.drawing.editor.history;
        Mark {
            recorded: history.recorded(),
            undo: history.undo_label().map(str::to_owned),
            redo: history.redo_label().map(str::to_owned),
        }
    }

    /// Undo the Simplify the panel made, for good: it is not a step to redo (another takes
    /// its place, or the drawing is to be as drawn). Whatever tool was part-way through
    /// something on the simplified drawing is put down first.
    fn take_back_simplify(&mut self) {
        self.abort_operation();
        self.step_history(true);
        self.drawing.editor.history.forget_redo();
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
        self.simplify_these(only, false, now);
    }

    /// Reduce the picked curves, or everything if no curve is picked, to their outline
    /// ([`Editor::reduce_to_outline`]) and say what went. A Simplify under review is kept
    /// first: this goes by the closed areas it made.
    pub(crate) fn reduce_to_outline(&mut self, now: f64) {
        self.abort_operation();
        let ed = &self.drawing.editor;
        let picked: BTreeSet<EntityId> = ed
            .selection
            .iter()
            .copied()
            .filter(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
            .collect();
        let only = (!picked.is_empty()).then_some(picked);
        self.reduce_these_to_outline(only, now);
    }

    /// [`reduce_to_outline`](Self::reduce_to_outline), of the curves of `only` (all, if
    /// none): done with the usual detail, and its panel opened.
    fn reduce_these_to_outline(&mut self, only: Option<BTreeSet<EntityId>>, now: f64) {
        self.drawing.simplify_review = None;
        self.drawing.simplified_from = None;
        self.drawing.outline_review = Some(OutlineReview {
            only,
            detail: drift_edit::outline::DETAIL,
            sliding: drift_edit::outline::DETAIL,
            done: None,
            result: None,
            applied: false,
            mark: self.history_mark(),
            scope: self.drawing.editor.edit_group(),
        });
        self.reduce_again(drift_edit::outline::DETAIL, now);
    }

    /// Whether the drawing is still as the Reduce to outline panel left it.
    fn outline_holds(&self) -> bool {
        self.drawing.outline_review.as_ref().is_some_and(|r| {
            r.mark == self.history_mark() && r.scope == self.drawing.editor.edit_group()
        })
    }

    /// The Reduce to outline panel's state, while the drawing is as it left it.
    #[cfg(test)]
    pub(crate) fn outline_review(&self) -> Option<&OutlineReview> {
        let review = self.drawing.outline_review.as_ref();
        review.filter(|_| self.outline_holds())
    }

    /// Reduce to outline again with `detail`, in place of the one the panel made: that one
    /// is undone first, so the drawing is the original reduced once.
    pub(crate) fn reduce_again(&mut self, detail: f64, now: f64) {
        if !self.outline_holds() {
            self.drawing.outline_review = None;
            return;
        }
        let Some(mut review) = self.drawing.outline_review.take() else {
            return;
        };
        if review.applied {
            self.take_back_simplify();
            review.applied = false;
        } else {
            self.abort_operation();
        }
        review.detail = detail;
        review.sliding = detail;
        let ed = &mut self.drawing.editor;
        let curves_of = |ed: &Editor| -> BTreeSet<EntityId> {
            let all = ed.doc.iter().filter(|(_, e)| !e.kind.is_point());
            all.map(|(id, _)| id).collect()
        };
        let were = review.only.as_ref().map(|_| curves_of(ed));
        let done = ed.reduce_to_outline(review.only.as_ref(), detail);
        review.result = review.only.as_ref().zip(were).map(|(only, were)| {
            let now = curves_of(ed);
            let made = now.difference(&were);
            only.intersection(&now).chain(made).copied().collect()
        });
        let plural = |n: usize, one: &str, many: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {many}"),
        };
        match done {
            Ok(done) if done.removed + done.cut + done.closed == 0 => {
                review.done = Some(done);
                let text = "Nothing to reduce: every line here is between two large areas, \
                            or on the outline";
                self.set_status(text.into(), false, now);
            }
            Ok(done) => {
                review.applied = true;
                review.done = Some(done);
                let mut text = format!(
                    "Reduced to outline: {} removed",
                    plural(done.removed, "curve", "curves")
                );
                if done.cut > 0 {
                    text += &format!(", {} cut back", plural(done.cut, "curve", "curves"));
                }
                if done.closed > 0 {
                    text += &format!(", {} closed", plural(done.closed, "gap", "gaps"));
                }
                text += &format!(
                    "; {} made {}. Undo brings the detail back.",
                    plural(done.areas, "closed area", "closed areas"),
                    done.kept_areas
                );
                self.set_status(text, false, now);
            }
            Err(why) => {
                // (Nothing to go by: no panel.)
                self.set_status(format!("Reduce to outline: {why}"), true, now);
                return;
            }
        }
        review.mark = self.history_mark();
        self.drawing.outline_review = Some(review);
    }

    /// The Reduce to outline panel, at the canvas's top right while the drawing is as it
    /// left it: how much detail stays, what went, and Keep or Use as drawn.
    pub(crate) fn outline_review_window(&mut self, ctx: &egui::Context) {
        if self.drawing.outline_review.is_none() {
            return;
        }
        if !self.outline_holds() {
            self.drawing.outline_review = None;
            return;
        }
        let Some(review) = self.drawing.outline_review.as_ref() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let dark = ctx.global_style().visuals.dark_mode;
        let rect = self.drawing.view.canvas_rect;
        let (detail, done, applied) = (review.detail, review.done, review.applied);
        let mut sliding = review.sliding;
        let (mut keep, mut as_drawn, mut slid) = (false, false, false);
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut, unused_variables))]
        let mut assist = false;
        egui::Area::new(egui::Id::new("outline_review"))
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
                        keep = theme::dialog_title(ui, "Reduce to outline", true);
                        ui.horizontal(|ui| {
                            ui.label("Detail");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let reset = ui
                                        .add_enabled(
                                            sliding != drift_edit::outline::DETAIL,
                                            egui::Button::new("Reset").small(),
                                        )
                                        .on_hover_text("The usual: a fiftieth of the whole");
                                    if reset.clicked() {
                                        sliding = drift_edit::outline::DETAIL;
                                        slid = true;
                                    }
                                    theme::hint(ui, &detail_text(sliding));
                                },
                            );
                        });
                        ui.spacing_mut().slider_width = ui.available_width();
                        // (Drawn the way round it reads: to the right, more stays.)
                        let mut place = detail_place(sliding);
                        let slider = ui
                            .add(egui::Slider::new(&mut place, 0.0..=1.0).show_value(false))
                            .on_hover_text(
                                "How small a closed area may be and keep its own outline, as \
                                 a part of the whole. To the right more detail stays; to the \
                                 left, only the largest parts",
                            );
                        if slider.changed() {
                            sliding = detail_at(place);
                        }
                        // (The drawing follows when the slider is let go.)
                        slid |= slider.drag_stopped() || (slider.changed() && !slider.dragged());
                        ui.add_space(4.0);
                        match done {
                            Some(done) if applied => {
                                let curves = match done.removed + done.cut {
                                    1 => "1 curve removed or cut back".to_owned(),
                                    n => format!("{n} curves removed or cut back"),
                                };
                                theme::hint(ui, &format!("{curves}."));
                                match done.closed {
                                    0 => {}
                                    1 => {
                                        theme::hint(ui, "1 gap in the outline closed.");
                                    }
                                    n => {
                                        theme::hint(
                                            ui,
                                            &format!("{n} gaps in the outline closed."),
                                        );
                                    }
                                }
                                theme::hint(
                                    ui,
                                    &format!(
                                        "{} closed areas made {}.",
                                        done.areas, done.kept_areas
                                    ),
                                );
                            }
                            _ => {
                                theme::hint(ui, "Nothing to reduce with this much detail kept.");
                            }
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            assist = ui
                                .add(egui::Button::new("AI Assist").small())
                                .on_hover_text(ASSIST_HINT)
                                .clicked();
                        }
                        theme::dialog_buttons(ui, |ui| {
                            keep |= ui.button("Keep").clicked();
                            as_drawn = ui
                                .button("Use as drawn")
                                .on_hover_text("Undo the Reduce to outline and close")
                                .clicked();
                        });
                    });
            });
        if as_drawn {
            if let Some(review) = self.drawing.outline_review.take()
                && review.applied
            {
                self.take_back_simplify();
            }
            self.set_status("As drawn: nothing reduced".into(), false, now);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if assist {
            let Some(review) = self.drawing.outline_review.as_ref() else {
                return;
            };
            let tried = serde_json::json!({ "detail": review.detail });
            let did = match review.done.filter(|_| review.applied) {
                Some(d) => format!(
                    "{} curves removed, {} cut back, {} gaps closed; {} closed areas made {}",
                    d.removed, d.cut, d.closed, d.areas, d.kept_areas
                ),
                None => "nothing".to_owned(),
            };
            let curves = review.result.clone();
            self.ai_assist(ctx, "Reduce to outline", tried, &did, curves.as_ref(), now);
            return;
        }
        if keep {
            self.drawing.outline_review = None;
            return;
        }
        if let Some(review) = self.drawing.outline_review.as_mut() {
            review.sliding = sliding;
        }
        if slid && sliding != detail {
            self.reduce_again(sliding, now);
        }
    }

    /// Simplify what an import just brought in (`entities`), as a step of its own after the
    /// import's: Undo gives the file as drawn. Where something was wrong with it the passes
    /// land on the canvas one after the other and the review panel opens; a file with
    /// nothing wrong shows nothing, and its import's own message stays.
    pub(crate) fn simplify_imported(&mut self, entities: &[EntityId], now: f64) {
        let doc = &self.drawing.editor.doc;
        let curves: BTreeSet<EntityId> = entities
            .iter()
            .copied()
            .filter(|id| doc.get(*id).is_some_and(|e| !e.kind.is_point()))
            .collect();
        if curves.is_empty() {
            return;
        }
        let said = self.status.take();
        self.simplify_these(Some(curves), true, now);
        let applied = self
            .drawing
            .simplify_review
            .as_ref()
            .is_some_and(|r| r.applied);
        // Made of pieces a hair's breadth apart (another program's segmented curves and
        // near misses): more than Simplify mends on its own account. Repair is offered.
        let offer = self.drawing.simplify_review.as_ref().and_then(|r| {
            let (curves, gone) = r.repair_gain?;
            let much = gone >= REPAIR_FEWEST && gone as f64 >= REPAIR_PART * curves as f64;
            (much && gone > taken_away(&r.plan)).then_some((curves, gone))
        });
        if !applied {
            // Nothing wrong with it: no panel, and the import's message as it was.
            self.status = said;
            match offer {
                Some((curves, gone)) => {
                    if let Some(said) = self.status.as_mut() {
                        said.text = format!(
                            "{}. It is drawn in pieces: Repair (in the Simplify panel) would \
                             make {} of its {curves} curves",
                            said.text,
                            match curves - gone {
                                1 => "1 curve".to_owned(),
                                n => format!("{n} curves"),
                            }
                        );
                    }
                }
                None => self.drawing.simplify_review = None,
            }
            return;
        }
        let many: usize = self
            .drawing
            .simplified_from
            .as_ref()
            .map_or(0, |s| s.before.len());
        if let Some(from) = self.drawing.simplified_from.as_mut()
            && self.animate_solves
            && many <= MOST_LANDING
        {
            from.landing = true;
        }
        // The import's own message, then what was done to it. (Its report, if it has one,
        // counts the curves the file had: it says what became of them too.)
        if let (Some(mut said), Some(simplified)) = (said, self.status.take()) {
            if let Some(report) = self.drawing.import_report.as_mut() {
                report.notes.push(simplified.text.clone());
            }
            said.text = format!("{}. {}", said.text, simplified.text);
            said.until = simplified.until;
            self.status = Some(said);
        }
    }

    /// Whether a file is to be shown being cleaned up and the canvas hasn't shown it yet:
    /// its passes wait, all standing, until it does.
    pub(crate) fn simplify_landing_waits(&self) -> bool {
        self.simplified_from()
            .is_some_and(|s| s.landing && s.landing_from.get().is_none())
    }

    /// Which pass of a file being shown cleaned up is landing at `now`, and how far along it
    /// is (0 to 1): none once all have landed, or where nothing is landing.
    pub(crate) fn simplify_landing(&self, now: f64) -> Option<(usize, f64)> {
        let from = self.simplified_from().filter(|s| s.landing)?;
        let t = now - from.landing_from.get()?;
        let stage = (t / LANDING).floor();
        (t >= 0.0 && (stage as usize) < from.stages.len()).then(|| {
            (
                stage as usize,
                ((t - stage * LANDING) / FADE).clamp(0.0, 1.0),
            )
        })
    }

    /// Simplify the curves of `only` (all, if none), and open the review panel.
    fn simplify_these(&mut self, only: Option<BTreeSet<EntityId>>, alone: bool, now: f64) {
        let ed = &self.drawing.editor;
        let (curves, _) = ed.simplify_curves(only.as_ref());
        let within = |t: f64| t.clamp(*TOLERANCE.start(), *TOLERANCE.end());
        let tolerance = within(Editor::simplify_tolerance(&curves));
        let repair_tolerance = within(Editor::repair_tolerance(&curves));
        // What Repair would do, to offer it where it would do much.
        let subject = curves.iter().filter(|c| !c.held).count();
        let repair_gain = (subject <= MOST_TO_TRY).then(|| {
            let options = repair_options(repair_tolerance);
            let plan = match (&only, alone) {
                (Some(only), true) => ed.simplify_alone_plan(only, &options),
                (only, _) => ed.simplify_plan(only.as_ref(), &options),
            };
            (subject, taken_away(&plan))
        });
        self.drawing.simplify_review = Some(Review {
            only,
            alone,
            options: Options::new(tolerance),
            default_tolerance: tolerance,
            repair_tolerance,
            repair_gain,
            result: None,
            strays: 0,
            sliding: tolerance,
            plan: Plan::default(),
            applied: false,
            mark: self.history_mark(),
            scope: ed.edit_group(),
        });
        self.drawing.simplified_from = None;
        self.resimplify(Options::new(tolerance), now);
    }

    /// Whether the drawing is still as the review panel left it: nothing done, undone or
    /// redone since its Simplify, and the same group or block (or none) open for editing.
    fn review_holds(&self) -> bool {
        self.drawing.simplify_review.as_ref().is_some_and(|r| {
            r.mark == self.history_mark() && r.scope == self.drawing.editor.edit_group()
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
            self.take_back_simplify();
            review.applied = false;
        } else {
            self.abort_operation();
        }
        review.options = options;
        review.sliding = options.tolerance;
        let hidden = self
            .drawing
            .simplified_from
            .as_ref()
            .is_some_and(|s| s.hidden);
        self.drawing.simplified_from = None;
        let ed = &mut self.drawing.editor;
        let curves_of = |ed: &Editor| -> BTreeSet<EntityId> {
            let all = ed.doc.iter().filter(|(_, e)| !e.kind.is_point());
            all.map(|(id, _)| id).collect()
        };
        let were = review.only.as_ref().map(|_| curves_of(ed));
        let done = match (&review.only, review.alone) {
            (Some(only), true) => ed.simplify_alone(only, &options),
            (only, _) => ed.simplify(only.as_ref(), &options),
        };
        review.result = review.only.as_ref().zip(were).map(|(only, were)| {
            let now = curves_of(ed);
            let made = now.difference(&were);
            only.intersection(&now).chain(made).copied().collect()
        });
        match done {
            Ok(done) => {
                review.applied = !done.plan.is_empty() || done.strays > 0;
                review.strays = done.strays;
                let text = if review.applied {
                    let mut said = if done.plan.is_empty() {
                        "Simplified:".to_owned()
                    } else {
                        drift_edit::simplify::summary(&done.plan, |mm| self.small_length(mm))
                    };
                    match done.strays {
                        0 => {}
                        1 => said += " 1 point on its own removed.",
                        n => said += &format!(" {n} points on their own removed."),
                    }
                    self.drawing.simplified_from = Some(crate::SimplifiedFrom {
                        mark: self.history_mark(),
                        before: done.before,
                        hidden,
                        stages: done.stages,
                        landing: false,
                        landing_from: std::cell::Cell::new(None),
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
                review.strays = 0;
                self.set_status(why, true, now);
            }
        }
        review.mark = self.history_mark();
        self.drawing.simplify_review = Some(review);
    }

    /// Put the drawing back as it was before Simplify, and close the panel.
    pub(crate) fn simplify_use_as_drawn(&mut self, now: f64) {
        if self.review_holds()
            && let Some(review) = self.drawing.simplify_review.take()
            && review.applied
        {
            self.take_back_simplify();
        }
        self.drawing.simplify_review = None;
        self.drawing.simplified_from = None;
        self.set_status("As drawn: nothing simplified".into(), false, now);
    }

    /// What the last Simplify changed, as it was, if the drawing is still as Simplify left
    /// it.
    pub(crate) fn simplified_from(&self) -> Option<&crate::SimplifiedFrom> {
        let from = self.drawing.simplified_from.as_ref();
        from.filter(|s| s.mark == self.history_mark())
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
        let repair_tolerance = review.repair_tolerance;
        let strays = review.strays;
        let plan = review.plan.clone();
        // What Repair would still do, while it would do more than has been done.
        let repair_gain = review
            .repair_gain
            .filter(|(_, gone)| *gone > taken_away(&plan))
            .filter(|_| !(options.strays && sliding == repair_tolerance));
        // While a file is shown being cleaned up, the passes still to land say nothing yet.
        let landing = self.simplify_landing(now).and_then(|(stage, _)| {
            let from = self.simplified_from()?;
            Some(
                from.stages
                    .get(stage..)?
                    .iter()
                    .map(|(p, _)| *p)
                    .collect::<Vec<Pass>>(),
            )
        });
        if landing.is_some() {
            ctx.request_repaint();
        }
        // (Not shown yet: every pass still to come, and nothing turning.)
        let waits = self.simplify_landing_waits();
        let many = self.simplified_from().map_or(0, |s| s.before.len());
        let (moved, sag) = (plan.moved(), plan.sag());
        let moved_text = (moved > drift_core::tolerance::SAME).then(|| self.small_length(moved));
        let sag_text = (sag > drift_core::tolerance::SAME).then(|| self.small_length(sag));
        let tolerance_text = self.small_length(sliding);
        let original = self.simplified_from().map(|s| !s.hidden);
        let mut show_original = original.unwrap_or(false);
        let (mut keep, mut as_drawn, mut slid) = (false, false, false);
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut, unused_variables))]
        let (mut outline, mut assist) = (false, false);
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
                                    |ui| match &landing {
                                        _ if waits && plan.made(pass) > 0 => {
                                            theme::hint(ui, "…");
                                        }
                                        Some(to_land) if to_land.first() == Some(&pass) => {
                                            ui.spinner();
                                        }
                                        Some(to_land) if to_land.contains(&pass) => {
                                            theme::hint(ui, "…");
                                        }
                                        _ => {
                                            theme::hint(ui, &pass_count(&plan, pass));
                                        }
                                    },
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
                                            sliding != default_tolerance || options.strays,
                                            egui::Button::new("Reset").small(),
                                        )
                                        .on_hover_text(
                                            "Back to the tolerance chosen for these curves",
                                        );
                                    if reset.clicked() {
                                        sliding = default_tolerance;
                                        options.strays = false;
                                        options.stretch = 1.0;
                                        slid = true;
                                    }
                                    let repair = ui
                                        .add_enabled(
                                            !(options.strays && sliding == repair_tolerance),
                                            egui::Button::new("Repair").small(),
                                        )
                                        .on_hover_text(
                                            "For a drawing or block from another program: a \
                                             tolerance wide enough to make curves of its \
                                             short segments and close its gaps (a thousandth \
                                             of its size, at most 1 mm), every kind of fault, \
                                             and points on their own removed",
                                        );
                                    if repair.clicked() {
                                        sliding = repair_tolerance;
                                        options = repair_options(repair_tolerance);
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
                        if let Some((curves, gone)) = repair_gain {
                            theme::hint(
                                ui,
                                &format!(
                                    "Repair would make {} of these {curves}.",
                                    match curves - gone {
                                        1 => "1 curve".to_owned(),
                                        n => format!("{n} curves"),
                                    }
                                ),
                            );
                        }
                        match strays {
                            0 => {}
                            1 => {
                                theme::hint(ui, "1 point on its own removed.");
                            }
                            n => {
                                theme::hint(ui, &format!("{n} points on their own removed."));
                            }
                        }
                        match (&moved_text, &sag_text) {
                            (None, None) if plan.is_empty() && strays == 0 => {
                                theme::hint(ui, "Nothing to simplify with these settings.");
                            }
                            _ => {
                                if let Some(moved) = &moved_text {
                                    theme::hint(ui, &format!("Nothing moved more than {moved}."));
                                }
                                if let Some(sag) = &sag_text {
                                    theme::hint(
                                        ui,
                                        &format!("Curves stand up to {sag} off their segments."),
                                    );
                                }
                            }
                        }
                        ui.add_enabled_ui(original.is_some(), |ui| {
                            theme::checkbox(ui, &mut show_original, "Show original").on_hover_text(
                                "What was changed, as it was: dashed, a dot at each end",
                            );
                        });
                        if many > MOST_ORIGINALS {
                            theme::hint(
                                ui,
                                "So much changed that the original shows only where the \
                                 view is close enough to hold a few thousand of its curves.",
                            );
                        }
                        ui.horizontal(|ui| {
                            outline = ui
                                .add(egui::Button::new("Reduce to outline").small())
                                .on_hover_text(
                                    "Keep this, then leave only the silhouette and the lines \
                                     between the large parts: for a thing drawn in more \
                                     detail than a block wants. Its own undo step",
                                )
                                .clicked();
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                assist = ui
                                    .add(egui::Button::new("AI Assist").small())
                                    .on_hover_text(ASSIST_HINT)
                                    .clicked();
                            }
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
        #[cfg(not(target_arch = "wasm32"))]
        if assist {
            let Some(review) = self.drawing.simplify_review.as_ref() else {
                return;
            };
            let on: Vec<&str> = Pass::ALL
                .into_iter()
                .filter(|p| *pass_on(&mut review.options.clone(), *p))
                .map(pass_label)
                .collect();
            let tried = serde_json::json!({
                "tolerance_mm": review.options.tolerance,
                "passes": on,
                "points_on_their_own_removed": review.options.strays,
            });
            let did = match review.plan.is_empty() {
                true => "nothing".to_owned(),
                false => drift_edit::simplify::summary(&review.plan, |mm| self.small_length(mm)),
            };
            let curves = review.result.clone();
            self.ai_assist(ctx, "Simplify", tried, &did, curves.as_ref(), now);
            return;
        }
        if outline {
            // (Of what was simplified, as that left it.)
            let only = self.drawing.simplify_review.take().and_then(|r| r.result);
            self.reduce_these_to_outline(only, now);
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
