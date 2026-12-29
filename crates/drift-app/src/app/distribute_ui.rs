//! Distribute (#757): the picked objects spaced evenly, once, from the quick bar, the canvas
//! menu, the Object menu and the palette; and the window that takes a typed gap.

use std::collections::BTreeSet;

use crate::commands::{Command, Even};
use crate::*;
use drift_core::{EntityId, GroupId, InstanceId, TextId};
use drift_edit::distribute::{Axis, Distributed, Spacing};
use drift_edit::picks_at::PicksAt;

/// Whether the picks can be distributed, kept from frame to frame, and the window's state.
#[derive(Default)]
pub(crate) struct DistributeUi {
    offered: Option<(Picks, bool)>,
    /// Where many picks were when it was found.
    at: Option<PicksAt>,
    /// How many times that was found out (tests).
    pub(crate) made: usize,
    open: bool,
    /// The window's field takes the keyboard on the next frame.
    focus: bool,
    axis: Axis,
    /// The gap typed last, as typed.
    gap: String,
}

/// What an answer was found for.
#[derive(PartialEq)]
struct Picks {
    lineage: u64,
    revision: u64,
    open_group: Option<GroupId>,
    curves: BTreeSet<EntityId>,
    copies: BTreeSet<InstanceId>,
    texts: BTreeSet<TextId>,
}

impl Picks {
    fn of(ed: &Editor) -> Self {
        Self {
            lineage: ed.doc.lineage(),
            revision: ed.doc.revision(),
            open_group: ed.edit_group(),
            curves: ed.selection.clone(),
            copies: ed.selected_instances.clone(),
            texts: ed.selected_texts.clone(),
        }
    }

    /// Whether they are still what `ed` has picked. (Compared where they are, not copied.)
    fn are(&self, ed: &Editor) -> bool {
        self.lineage == ed.doc.lineage()
            && self.revision == ed.doc.revision()
            && self.open_group == ed.edit_group()
            && self.curves == ed.selection
            && self.copies == ed.selected_instances
            && self.texts == ed.selected_texts
    }
}

impl DistributeUi {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    /// Let go of where the picks were (the drawing waits in a tab behind).
    pub(crate) fn rest(&mut self) {
        self.at = None;
    }

    fn offered(&mut self, ed: &Editor) -> bool {
        // (Too few picks to be three objects: nothing to find out, or to keep.)
        if ed.selection.len() + ed.selected_instances.len() + ed.selected_texts.len() < 3 {
            return false;
        }
        match &self.offered {
            Some((picks, offered)) if picks.are(ed) => *offered,
            _ => {
                // (Many picks moved as one are as they were to each other, #253.)
                if let Some((picks, offered)) = &mut self.offered
                    && picks.open_group == ed.edit_group()
                    && self.at.as_ref().is_some_and(|at| at.moved(ed).is_some())
                {
                    picks.revision = ed.doc.revision();
                    return *offered;
                }
                self.made += 1;
                self.at = PicksAt::of(ed);
                let offered = ed.can_distribute();
                self.offered = Some((Picks::of(ed), offered));
                offered
            }
        }
    }
}

impl DriftApp {
    /// Whether three or more objects are picked on the model.
    pub(crate) fn can_distribute(&mut self) -> bool {
        !self.drawing.view.sheet_preview && self.drawing.distribute.offered(&self.drawing.editor)
    }

    /// Space the picked objects evenly between the outermost two.
    pub(crate) fn distribute_evenly(&mut self, axis: Axis, even: Even, now: f64) {
        let spacing = match even {
            Even::Centers => Spacing::Centers,
            Even::Gaps => Spacing::Gaps,
        };
        self.distribute(axis, spacing, now);
    }

    /// Space the picked objects, or say why not. True unless it was refused.
    fn distribute(&mut self, axis: Axis, spacing: Spacing, now: f64) -> bool {
        // (A move in hand is given up first: its transaction is still open.)
        self.abort_operation();
        // (As it is on the screen, in a view that is turned too.)
        let axis = axis.seen(self.drawing.view.camera.turn);
        match self.drawing.editor.distribute(axis, spacing) {
            Ok(Distributed::Moved) => true,
            Ok(Distributed::Already) => {
                self.set_status("Already even".into(), false, now);
                true
            }
            Err(refused) => {
                self.set_status(refused.why, true, now);
                false
            }
        }
    }

    /// The Distribute commands, in a menu.
    pub(crate) fn distribute_items(&mut self, ui: &mut egui::Ui) {
        let even = |axis, even| Some(Command::Distribute(axis, even));
        self.command_items(
            ui,
            &[
                even(Axis::Horizontal, Even::Centers),
                even(Axis::Vertical, Even::Centers),
                None,
                even(Axis::Horizontal, Even::Gaps),
                even(Axis::Vertical, Even::Gaps),
                None,
                Some(Command::DistributeGap),
            ],
        );
    }

    /// The quick bar's Distribute, `width` wide.
    pub(super) fn distribute_menu(&mut self, ui: &mut egui::Ui, width: f32) {
        let response = app::quick_bar::menu_chip(ui, "Distribute", "Distribute", width);
        egui::Popup::menu(&response).show(|ui| {
            ui.set_min_width(170.0);
            self.distribute_items(ui);
        });
        if !egui::Popup::is_any_open(ui.ctx()) {
            response.on_hover_ui(|ui| {
                let about = "Spaces the picked objects evenly, once. No relation is added.";
                theme::command_tip(ui, "Distribute", "", about);
            });
        }
    }

    /// Open the window that takes a gap.
    pub(crate) fn open_distribute(&mut self) {
        self.abort_operation();
        let d = &mut self.drawing.distribute;
        d.open = true;
        d.focus = true;
    }

    pub(crate) fn distribute_window(&mut self, ctx: &egui::Context) {
        if !self.drawing.distribute.open {
            return;
        }
        let title = "Distribute";
        let dark = ctx.global_style().visuals.dark_mode;
        let can = self.can_distribute();
        let ed = &self.drawing.editor;
        let d = &mut self.drawing.distribute;
        let typed = !d.gap.trim().is_empty();
        let gap = ed.evaluate_text(&d.gap, drift_core::Kind::Length);
        let mut close = false;
        let mut go = false;
        theme::dialog(ctx, title)
            .id(egui::Id::new("distribute"))
            .show(ctx, |ui| {
                ui.set_width(260.0);
                close = theme::dialog_title(ui, title, true);
                let ways = [
                    (Axis::Horizontal, "Horizontal"),
                    (Axis::Vertical, "Vertical"),
                ];
                if let Some(axis) = theme::segmented(ui, d.axis, &ways) {
                    d.axis = axis;
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = ui.label("Gap");
                    let red = ui.visuals().error_fg_color;
                    let bad = gap.as_ref().err().filter(|_| typed);
                    let field = theme::field(
                        ui,
                        egui::TextEdit::singleline(&mut d.gap)
                            .desired_width(120.0)
                            .text_color_opt(bad.map(|_| red)),
                    )
                    .labelled_by(label.id);
                    if std::mem::take(&mut d.focus) {
                        field.request_focus();
                    }
                    go = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if let Some(e) = bad {
                        field.on_hover_text(e.to_string());
                    }
                });
                ui.add_space(4.0);
                let stays = match d.axis {
                    Axis::Horizontal => "The leftmost object stays.",
                    _ => "The topmost object stays.",
                };
                theme::hint(ui, &format!("{stays} A negative gap overlaps them."));
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    go |= ui
                        .add_enabled(
                            can && gap.is_ok(),
                            theme::primary_button("Distribute", dark),
                        )
                        .on_disabled_hover_text(if can {
                            "Type a gap"
                        } else {
                            commands::When::Distributable.reason()
                        })
                        .clicked();
                });
            });
        let axis = d.axis;
        if go {
            let now = ctx.input(|i| i.time);
            match gap {
                Ok(gap) if can => close = self.distribute(axis, Spacing::Gap(gap.value), now),
                Ok(_) => {
                    let why = commands::When::Distributable.reason();
                    self.set_status(why.into(), true, now);
                }
                Err(e) => self.set_status(format!("Can't use that gap: {e}"), true, now),
            }
            // (Refused or mistyped, it is there to change.)
            self.drawing.distribute.focus = !close;
        }
        if close {
            self.drawing.distribute.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{DVec2, Document};

    use super::*;

    /// Many picks moved together, everything or not, aren't asked about again: whether they
    /// combine, whether they space out, how many curves each layer has. Changed otherwise,
    /// they are.
    #[test]
    fn what_many_picks_offer_is_kept_as_they_move_together() {
        let mut ed = Editor::new(Document::new());
        ed.doc.begin();
        let squares: Vec<EntityId> = (0..200)
            .flat_map(|k| {
                let x = f64::from(k) * 30.0;
                let p = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]
                    .map(|(a, b)| ed.doc.add_point(DVec2::new(x + a, b)));
                [0, 1, 2, 3].map(|n| ed.doc.add_line(p[n], p[(n + 1) % 4]).unwrap())
            })
            .collect();
        assert!(ed.commit("Squares"));
        ed.settle_areas();
        ed.selection = squares[..400].iter().copied().collect();
        let mut combine = app::combine_ui::CombineMemo::default();
        let mut distribute = DistributeUi::default();
        let mut layers = layers_ui::LayerCounts::default();
        let mut ask = |ed: &mut Editor| {
            assert_eq!(combine.of(ed), ed.can_combine());
            assert_eq!(distribute.offered(ed), ed.can_distribute());
            layers.update(&ed.doc);
            let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
            assert_eq!(layers.total, curves);
            (combine.made, distribute.made)
        };
        assert_eq!(ask(&mut ed), (1, 1));
        let shift = |ed: &mut Editor, ids: &[EntityId]| {
            ed.doc.begin();
            for p in ed.doc.defining_points(ids.iter().copied()) {
                let to = ed.doc.point(p).unwrap() + DVec2::new(3.0, 40.0);
                ed.doc.set_point(p, to).unwrap();
            }
            assert!(ed.commit("Move"));
            ed.settle_areas();
        };
        shift(&mut ed, &squares);
        assert_eq!(ask(&mut ed), (1, 1), "everything moved");
        shift(&mut ed, &squares[..400]);
        assert_eq!(ask(&mut ed), (1, 1), "the picks moved");
        shift(&mut ed, &squares[..4]);
        assert_eq!(ask(&mut ed), (2, 2), "one of them moved");
        ed.doc.begin();
        ed.doc.delete([squares[0]]);
        assert!(ed.commit("Delete"));
        assert_eq!(ask(&mut ed), (3, 3), "one of them gone");
    }
}
