//! "Why won't this move?" (#513): a drag of held geometry that goes nowhere, or the canvas
//! menu's item on a point or curve, lights up the relations, dimensions and fixes holding it,
//! and names the one whose removal would let it move that way. Removing it is one click and
//! one undo step; nothing is removed on its own. Esc, the next edit, or a click elsewhere
//! ends it.

use drift_core::{Constraint, ConstraintId, DVec2, EntityId};
use drift_solver::Hold;

use eframe::egui;

use crate::overlay::ScreenMap;
use crate::{DriftApp, theme};

/// How many of the holders are lit and named: the nearest few, and a count of the rest.
pub(crate) const SHOWN: usize = 5;

/// What was asked about, and the answer.
pub(crate) struct WhyHeld {
    /// The point or curves asked about.
    pub(crate) ids: Vec<EntityId>,
    /// The way it was tried (none: asked from the menu, so every way).
    pub(crate) direction: Option<DVec2>,
    pub(crate) hold: Hold,
    /// The drawing's revision when asked: any edit ends it.
    pub(crate) revision: u64,
}

impl WhyHeld {
    /// The holders lit and named: the nearest few.
    pub(crate) fn lit(&self) -> &[ConstraintId] {
        match &self.hold {
            Hold::Held(h) => &h.holders[..h.holders.len().min(SHOWN)],
            _ => &[],
        }
    }
}

impl DriftApp {
    /// Work out what holds the geometry `ids` (its defining points `points`) for a move
    /// along `direction` (none: every way), and show it. A move that went nowhere though
    /// nothing holds it that way (a drag stopped for another reason) shows nothing.
    pub(crate) fn explain_hold(
        &mut self,
        ids: Vec<EntityId>,
        points: Vec<EntityId>,
        direction: Option<DVec2>,
    ) {
        let ed = &self.drawing.editor;
        let hold = drift_solver::why_held(&ed.doc, ed.lowering().as_deref(), &points, direction);
        if direction.is_some() && hold == Hold::Free {
            return;
        }
        self.drawing.why_held = Some(WhyHeld {
            ids,
            direction,
            hold,
            revision: ed.doc.revision(),
        });
    }

    /// The relations and dimensions "Why won't this move?" lights up now.
    pub(crate) fn why_lit(&self) -> &[ConstraintId] {
        self.drawing.why_held.as_ref().map_or(&[], WhyHeld::lit)
    }

    /// Asked from the canvas menu: what holds the one picked point or curve, every way.
    pub(crate) fn why_picked(&mut self) {
        let ed = &self.drawing.editor;
        let Some(&id) = ed.selection.iter().next() else {
            return;
        };
        let points: Vec<EntityId> = ed.doc.defining_points([id]).into_iter().collect();
        self.explain_hold(vec![id], points, None);
    }

    /// Whether the canvas menu offers "Why won't this move?": one point or curve picked.
    pub(crate) fn can_ask_why(&self) -> bool {
        let ed = &self.drawing.editor;
        ed.selection.len() == 1
            && ed.selected_instances.is_empty()
            && ed.selection.iter().all(|id| ed.doc.get(*id).is_some())
    }

    /// Before the frame's input: a move that went nowhere is explained, and an edit ends an
    /// explanation.
    pub(crate) fn update_why_held(&mut self) {
        if let Some(stuck) = self.drawing.editor.out.stuck.take() {
            self.explain_hold(stuck.ids, stuck.points, Some(stuck.direction));
        }
        let revision = self.drawing.editor.doc.revision();
        if self
            .drawing
            .why_held
            .as_ref()
            .is_some_and(|w| w.revision != revision)
        {
            self.drawing.why_held = None;
        }
    }

    /// A readable name for a holder: its kind, and a dimension's value.
    pub(crate) fn holder_name(&self, id: ConstraintId) -> String {
        let ed = &self.drawing.editor;
        let Some(c) = ed.doc.constraint(id) else {
            return id.to_string();
        };
        let name = crate::constraint_label(&ed.doc, c);
        match c.value().and_then(|_| ed.dimension_edit_text(id)) {
            Some(value) => format!("{name} {value}"),
            None => name.to_owned(),
        }
    }

    /// The card that says what holds it, beside what was asked about.
    pub(crate) fn why_held_card(&mut self, ctx: &egui::Context, map: &ScreenMap) {
        let Some(why) = &self.drawing.why_held else {
            return;
        };
        let ed = &self.drawing.editor;
        // Beside what was asked about, a little below and right of it.
        let at = ed
            .doc
            .defining_points(why.ids.iter().copied())
            .into_iter()
            .filter_map(|p| ed.doc.point(p).ok())
            .reduce(|a, b| a.max(b))
            .map_or(map.rect.center(), |p| map.to_screen(p))
            + egui::vec2(18.0, 18.0);
        let way = if why.direction.is_some() {
            " that way"
        } else {
            ""
        };
        let own_points = ed.doc.defining_points(why.ids.iter().copied());
        let mut lines: Vec<String> = Vec::new();
        let mut release: Option<ConstraintId> = None;
        let title = match &why.hold {
            Hold::TooLarge => {
                lines
                    .push("This part of the sketch is too large to work out what holds it.".into());
                "Too large to explain".to_owned()
            }
            Hold::Free => {
                lines.push("Nothing holds it every way: drag it.".into());
                "It can move".to_owned()
            }
            Hold::Generated => {
                lines.push(
                    "It's made from other geometry (a wall or an offset): change what it's made \
                     from to move it."
                        .into(),
                );
                "It follows what it's made from".to_owned()
            }
            Hold::Held(h) => {
                let locked_layer = why.ids.iter().any(|id| ed.is_locked(*id))
                    || own_points.iter().any(|p| ed.is_locked(*p));
                let guide = h.constants.iter().any(|p| own_points.contains(p));
                // (A fix in both directions on its own point: Fix X or Y is named as it is.)
                let fixed = h.holders.iter().any(|id| {
                    matches!(
                        ed.doc.constraint(*id),
                        Some(Constraint::Fix { point, .. }) if own_points.contains(point)
                    )
                });
                // A curve "moves that way" when some of it can: a fix at each end of a line
                // lets it turn about the other once one goes.
                let curve = why
                    .ids
                    .iter()
                    .any(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()));
                let n = h.holders.len();
                let title = if locked_layer {
                    "It's on a locked layer".to_owned()
                } else if guide {
                    "It's a guide".to_owned()
                } else if h.slides {
                    "Held one way: it can still slide".to_owned()
                } else if h.holders.is_empty() {
                    "It's held where it is".to_owned()
                } else if fixed && n == 1 {
                    "Held by a fix".to_owned()
                } else if n == 1 {
                    format!("Held by {}", self.holder_name(h.holders[0]))
                } else {
                    format!(
                        "Held by {n} relations and dimensions{}",
                        if fixed { ", a fix among them" } else { "" }
                    )
                };
                if locked_layer {
                    lines.push("Unlock its layer to move it.".into());
                } else if guide {
                    lines.push("Guides stay where they are.".into());
                } else {
                    if !h.locked.is_empty() {
                        lines.push("It's tied to geometry on a locked layer.".into());
                    }
                    if !h.constants.is_empty() {
                        lines.push("It's tied to a guide.".into());
                    }
                }
                let names: Vec<String> = why.lit().iter().map(|id| self.holder_name(*id)).collect();
                if !names.is_empty() {
                    let more = n - names.len();
                    let mut list = names.join(", ");
                    if more > 0 {
                        list.push_str(&format!(" and {more} more"));
                    }
                    lines.push(list);
                }
                if !h.holders.is_empty() && !locked_layer && !guide {
                    // (Asked with no direction: what frees it every way.)
                    let effect = match (why.direction.is_some(), h.slides, curve) {
                        (true, _, false) => format!("let it move{way}"),
                        (true, _, true) => format!("let some of it move{way}"),
                        (false, true, _) => "let it move every way".to_owned(),
                        (false, false, false) => "free it".to_owned(),
                        (false, false, true) => "let some of it move".to_owned(),
                    };
                    match h.releases.first() {
                        Some(&id) => {
                            lines
                                .push(format!("Removing {} would {effect}.", self.holder_name(id)));
                            release = Some(id);
                        }
                        None => lines.push(format!("No single removal would {effect}.")),
                    }
                }
                title
            }
        };
        let dark = ctx.theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        let style = ctx.style_of(ctx.theme());
        let mut remove = false;
        let mut close = false;
        egui::Area::new(egui::Id::new("why_held"))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .constrain_to(map.rect)
            .show(ctx, |ui| {
                egui::Frame::popup(&style)
                    .fill(n.raised)
                    .stroke(egui::Stroke::new(1.0, n.control_border))
                    .corner_radius(theme::radius::MENU)
                    .show(ui, |ui| {
                        ui.set_max_width(320.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&title).strong());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::close_button(ui)
                                        .on_hover_text("Close (Esc)")
                                        .clicked()
                                    {
                                        close = true;
                                    }
                                },
                            );
                        });
                        for line in &lines {
                            ui.label(line);
                        }
                        if let Some(id) = release
                            && ui
                                .button(format!("Remove {}", self.holder_name(id)))
                                .on_hover_text("One undo step puts it back")
                                .clicked()
                        {
                            remove = true;
                        }
                    });
            });
        if close {
            self.drawing.why_held = None;
        }
        if remove && let Some(id) = release {
            let name = self.holder_name(id);
            self.drawing.why_held = None;
            self.drawing.editor.remove_constraint(id);
            let now = ctx.input(|i| i.time);
            self.set_status(format!("Removed {name}: undo puts it back"), false, now);
        }
    }
}
