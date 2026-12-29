//! What floats over the canvas to help: the quick-constrain bar, and the hint on an empty
//! canvas.
//!
//! The bar puts the relations and dimensions the selection offers where the work is: just
//! under what is picked (above it when there is no room under), while the Select tool is
//! idle; at the foot of the canvas when what is picked is out of view. Each relation is a
//! button showing the symbol the canvas shows once it is applied; each dimension is a chip.
//! They do what the Inspector's chips do. The switch before them says whether a relation is
//! kept, or made once and not stored (#925). With two or more closed shapes picked,
//! "Combine" adds, subtracts, intersects or divides them, and with three or more objects
//! "Distribute" spaces them evenly (with nothing else to offer, these are all the bar has).
//! The bar gives way to the drawing: it is gone while
//! the pointer is down on the canvas, and it is never over what is picked.

use crate::annotations;
use crate::app::combine_ui::{self, OPS};
use crate::app::relate_ui::{self, RelationTips};
use crate::*;
use drift_edit::combine::Op;
use drift_edit::editor::ConstraintOption;

/// The bar's height, its gap from the canvas's edge, and how far under (or over) what is
/// picked it sits.
pub(crate) const HEIGHT: f32 = 36.0;
pub(crate) const MARGIN: f32 = 16.0;
pub(crate) const NEAR: f32 = 24.0;
/// The row inside the bar, and the room between the bar's edge and what is on it (with the
/// 1 pt edge: 12 at both ends, whatever the bar ends with).
const ROW: f32 = 28.0;
const PAD: i8 = 11;
/// A relation's tile, the symbol on it, and the gap between two tiles.
const TILE: egui::Vec2 = egui::vec2(28.0, 26.0);
const SYMBOL: f32 = 16.0;
const TILE_GAP: f32 = 2.0;
/// The room after the caption, and the hairline's between the relations and the dimensions.
const CAPTION_GAP: f32 = 8.0;
const DIVIDER: f32 = 13.0;
/// A dimension's chip, and the gap between two.
const CHIP: f32 = 24.0;
const CHIP_GAP: f32 = 4.0;
/// How many relations and dimensions show before the rest go under "More".
const MAX_ITEMS: usize = 9;
/// The canvas has to be this wide for the bar to show.
const MIN_CANVAS: f32 = 420.0;

/// Where the bar was drawn this frame (kept in egui's memory for the tests).
pub(crate) fn rect_id() -> egui::Id {
    egui::Id::new("quick_bar_rect")
}

/// One thing the bar offers.
#[derive(Clone)]
struct Item {
    option: ConstraintOption,
    is_dimension: bool,
}

impl Item {
    /// What it is called: never the bare name, which is the Inspector's chip.
    fn label(&self) -> String {
        if self.is_dimension {
            format!("Dimension: {}", self.option.label)
        } else {
            format!("Constrain: {}", self.option.label)
        }
    }
}

/// The bar for this frame: where it goes and what it offers.
pub(crate) struct QuickBar {
    pub(crate) rect: egui::Rect,
    items: Vec<Item>,
    /// How many of them show: the rest are under "More".
    shown: usize,
    /// Where the picks show, and what the bar lies on, for [`Held`].
    picks: Vec<egui::Rect>,
    under: Under,
    /// The Keep and Once switch leads the relations.
    switch: bool,
    extras: Extras,
}

/// Where the bar stays while the picks show where they did, once its switch was clicked: the
/// bar is as wide as what is offered, and centred, so the switch would go from under the
/// pointer, and a relation come there.
pub(crate) struct Held {
    canvas: egui::Rect,
    picks: Vec<egui::Rect>,
    at: egui::Pos2,
    /// What it lay on already, there being no better place: that doesn't move it now.
    under: Under,
}

/// What a bar lies on: a pick, and which of what is clicked on the canvas and the panels.
struct Under {
    pick: bool,
    others: Vec<egui::Rect>,
}

/// What the bar offers besides relations and dimensions. None of it leaves a relation.
#[derive(Clone, Copy, Default)]
struct Extras {
    /// Combining the picked closed shapes.
    combine: bool,
    /// Spacing evenly is offered.
    distribute: bool,
    /// Matching the curvature where picked curves meet.
    even: bool,
}

impl Extras {
    /// These and `other`.
    fn and(self, other: Self) -> Self {
        Self {
            combine: self.combine || other.combine,
            distribute: self.distribute || other.distribute,
            even: self.even || other.even,
        }
    }

    fn any(self) -> bool {
        self.combine || self.distribute || self.even
    }
}

/// How many of `items` show on the bar, the rest going under "More": at most [`MAX_ITEMS`], and
/// as many as leave it no wider than `room`.
fn how_many(painter: &egui::Painter, items: &[Item], switch: bool, room: f32) -> usize {
    let all = items.len();
    let most = if all > MAX_ITEMS { MAX_ITEMS - 1 } else { all };
    let fits = |shown: &usize| {
        let (on, more) = items.split_at(*shown);
        bar_width(painter, on, !more.is_empty(), switch, Extras::default()) <= room
    };
    // (At least one, if it has the bar to itself.)
    let least = usize::from(!switch).min(all);
    (least..=most).rev().find(fits).unwrap_or(least)
}

/// One thing in the bar's row, left to right.
enum Step<'a> {
    Gap(f32),
    Caption,
    /// Keep or Once, in place of the caption.
    Relate,
    Relation(&'a Item),
    Divider,
    Chip(&'a Item),
    More,
    /// "Combine", before what is made of closed shapes.
    CombineCaption,
    Combine(Op),
    /// Spacing evenly, in a menu.
    Distribute,
    /// Matching the curvature.
    Even,
}

/// The bar's row: the caption (or the `switch` between Keep and Once), the relations' tiles, a
/// hairline, the dimensions' chips, and "More" for what found no room, then the `extras`:
/// combining and spacing evenly. The one description of the row: it is measured from this
/// before the bar is placed, and drawn from this.
fn steps(shown: &[Item], more: bool, switch: bool, extras: Extras) -> Vec<Step<'_>> {
    let mut row = Vec::new();
    if switch {
        row.push(Step::Relate);
        if !shown.is_empty() {
            row.push(Step::Gap(CAPTION_GAP));
        }
    } else if !shown.is_empty() {
        row.extend([Step::Caption, Step::Gap(CAPTION_GAP)]);
    }
    // (Whether the one before was a dimension.)
    let mut before: Option<bool> = None;
    for item in shown {
        match (before, item.is_dimension) {
            (Some(false), false) => row.push(Step::Gap(TILE_GAP)),
            (Some(false), true) => row.push(Step::Divider),
            (Some(true), _) => row.push(Step::Gap(CHIP_GAP)),
            (None, _) => {}
        }
        row.push(if item.is_dimension {
            Step::Chip(item)
        } else {
            Step::Relation(item)
        });
        before = Some(item.is_dimension);
    }
    if more {
        row.push(Step::Gap(CHIP_GAP));
        row.push(Step::More);
    }
    if extras.combine {
        if !row.is_empty() {
            row.push(Step::Divider);
        }
        row.push(Step::CombineCaption);
        for (i, op) in OPS.into_iter().enumerate() {
            row.push(Step::Gap(if i == 0 { CAPTION_GAP } else { TILE_GAP }));
            row.push(Step::Combine(op));
        }
    }
    if extras.distribute {
        if !row.is_empty() {
            row.push(Step::Divider);
        }
        row.push(Step::Distribute);
    }
    if extras.even {
        if !row.is_empty() {
            row.push(Step::Divider);
        }
        row.push(Step::Even);
    }
    row
}

fn caption_font() -> egui::FontId {
    egui::FontId::new(theme::size::CAPTION, theme::bold())
}

fn chip_font() -> egui::FontId {
    egui::FontId::proportional(theme::size::LABEL)
}

/// How wide `text` is set in `font`, in whole points.
fn text_width(painter: &egui::Painter, text: &str, font: egui::FontId) -> f32 {
    painter
        .layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE)
        .size()
        .x
        .ceil()
}

/// How wide a step of the row is.
fn step_width(painter: &egui::Painter, step: &Step<'_>) -> f32 {
    match step {
        Step::Gap(width) => *width,
        Step::Caption => text_width(painter, "Constrain", caption_font()),
        Step::Relate => switch_widths(painter).iter().sum::<f32>() + 2.0 * SWITCH_EDGE,
        Step::Relation(_) | Step::Combine(_) => TILE.x,
        Step::CombineCaption => text_width(painter, "Combine", caption_font()),
        Step::Divider => DIVIDER,
        Step::Chip(item) => text_width(painter, item.option.label, chip_font()) + 18.0,
        Step::More => text_width(painter, "More", chip_font()) + 30.0,
        Step::Distribute => text_width(painter, "Distribute", chip_font()) + 30.0,
        Step::Even => text_width(painter, EVEN, chip_font()) + 18.0,
    }
}

/// How wide the bar is with these on it.
fn bar_width(
    painter: &egui::Painter,
    shown: &[Item],
    more: bool,
    switch: bool,
    extras: Extras,
) -> f32 {
    let row: f32 = steps(shown, more, switch, extras)
        .iter()
        .map(|step| step_width(painter, step))
        .sum();
    row + 2.0 * (f32::from(PAD) + 1.0)
}

/// Where a bar of `size` goes on `canvas`, given where each pick shows on screen: centred
/// [`NEAR`] under all of them when they are in view and there is room, else as far above
/// them; and when they are out of view (or fill it), at the foot of the canvas, or at its
/// top when a pick lies there. Under or over the picks it never lies on what is clicked on
/// the canvas there (`keep_clear`: the dimensions' labels, the relations' symbols): it goes
/// to the foot instead. Nor under a floating panel (`covered`): it slides sideways clear of
/// one, and failing that goes to the foot or the top. Inside the canvas, never over a pick,
/// and the same every frame for the same picks and view.
pub(crate) fn place(
    canvas: egui::Rect,
    size: egui::Vec2,
    picks: &[egui::Rect],
    keep_clear: &[egui::Rect],
    covered: &[egui::Rect],
) -> egui::Rect {
    let (lo, hi) = (canvas.left() + MARGIN, canvas.right() - MARGIN - size.x);
    let left = |middle: f32| {
        if hi >= lo {
            (middle - size.x / 2.0).clamp(lo, hi)
        } else {
            canvas.center().x - size.x / 2.0
        }
    };
    let at = |x: f32, y: f32| egui::Rect::from_min_size(egui::pos2(x, y).round(), size);
    let fits = |top: f32| top >= canvas.top() + MARGIN && top + size.y <= canvas.bottom() - MARGIN;
    let covers = |bar: egui::Rect| keep_clear.iter().chain(covered).any(|r| r.intersects(bar));
    // At a height: where it would be, else just left or right of each floating panel it
    // would lie under (staying in the canvas).
    let along = |x: f32, top: f32| -> Vec<egui::Rect> {
        let first = at(x, top);
        let mut bars = vec![first];
        for r in covered.iter().filter(|r| r.intersects(first)) {
            for x in [r.left() - MARGIN - size.x, r.right() + MARGIN] {
                if x >= lo - 0.5 && x <= hi + 0.5 {
                    bars.push(at(x, top));
                }
            }
        }
        bars
    };
    let all = picks.iter().copied().reduce(|a, b| a.union(b));
    if let Some(all) = all.filter(|all| canvas.intersects(*all)) {
        let x = left(all.center().x);
        for top in [all.bottom() + NEAR, all.top() - NEAR - size.y] {
            if !fits(top) {
                continue;
            }
            if let Some(bar) = along(x, top).into_iter().find(|bar| !covers(*bar)) {
                return bar;
            }
        }
    }
    // At the foot, else at the top: whichever is clear of the picks, of what is clicked and
    // of the panels; failing both, the one clear of the picks.
    let x = left(canvas.center().x);
    let foot = at(x, canvas.bottom() - MARGIN - size.y);
    let top = at(x, canvas.top() + MARGIN);
    let on_pick = |bar: egui::Rect| picks.iter().any(|pick| pick.intersects(bar.expand(8.0)));
    along(foot.left(), foot.top())
        .into_iter()
        .chain(along(top.left(), top.top()))
        .find(|bar| !on_pick(*bar) && !covers(*bar))
        .unwrap_or(if on_pick(foot) { top } else { foot })
}

/// What a relation does, in a sentence, for its tooltip.
fn relation_about(label: &str) -> &'static str {
    match label {
        "Horizontal" => "Makes the picked lines level, or puts two points level with each other.",
        "Vertical" => "Makes the picked lines upright, or puts two points one above the other.",
        "Parallel" => "Makes the picked lines run in the same direction.",
        "Perpendicular" => "Makes the picked lines square to each other.",
        "Collinear" => "Puts the picked lines on one straight line.",
        "Equal" => "Gives the picked lines one length, or the picked circles and arcs one radius.",
        "Coincident" => "Brings the picked points together, and keeps them together.",
        "Midpoint" => "Keeps the point at the middle of the line.",
        "On curve" => "Keeps the point on the curve.",
        "Tangent" => "Makes the two curves touch smoothly, with no corner where they meet.",
        "Smooth" => "Keeps the two handles in line, so the curves run on with no corner (G1).",
        "Concentric" => "Gives the picked circles and arcs one centre.",
        "Coradial" => "Gives the picked circles and arcs one centre and one radius.",
        "Symmetric" => "Keeps the two picks mirror images of each other about the line.",
        _ => "Adds this relation to what is picked.",
    }
}

impl DriftApp {
    /// Whether anything is typed into, chosen from or asked on top of the canvas.
    fn canvas_occupied(&self) -> bool {
        let d = &self.drawing;
        d.editor.editing_text.is_some()
            || d.note_edit.is_some()
            || d.dimension_edit.is_some()
            || d.property_edit.is_some()
            || d.temp_dims.edit.is_some()
            || d.typing.is_some()
            || self.pie.is_some()
            || self.palette.is_some()
            || self.any_dialog_open()
    }

    /// What the bar would offer for the selection: relations first, as the Inspector lists
    /// them. (A relation is offered by name: what it adds is found when it is clicked.)
    fn quick_bar_items(&mut self) -> Vec<Item> {
        let relations = self.relations_offered().into_iter().map(|label| Item {
            option: ConstraintOption {
                label,
                constraints: Vec::new(),
            },
            is_dimension: false,
        });
        let dimensions = self
            .drawing
            .editor
            .dimension_options()
            .into_iter()
            .map(|option| Item {
                option,
                is_dimension: true,
            });
        relations.chain(dimensions).collect()
    }

    /// The quick-constrain bar, if it shows this frame: the Select tool idle on the model,
    /// something picked that relations, dimensions, Combine or Distribute fit, and nothing else
    /// going on (the start panel included). `canvas` is the canvas's own response: while the pointer is
    /// down on the canvas (a click, a drag, a pan) the bar is out of the way. Where it goes
    /// is worked out here, from what it holds and where the picks show: nothing of the
    /// frame before is used, so it is in its place from the first frame. (But a click on its
    /// switch leaves it where it is: see [`Held`].) `keep_clear` is what is clicked on the
    /// canvas (see [`place`]).
    pub(crate) fn quick_bar_wanted(
        &mut self,
        canvas: &egui::Response,
        map: &ScreenMap,
        painter: &egui::Painter,
        keep_clear: &[egui::Rect],
    ) -> Option<QuickBar> {
        let ed = &self.drawing.editor;
        let curves = !ed.selection.is_empty() || !ed.selected_midpoints.is_empty();
        if !curves {
            self.bar_held = None;
        }
        if !self.show_quick_bar
            || self.show_start
            || self.tool.kind() != ToolKind::Select
            || self.tool.is_busy()
            || self.drawing.view.sheet_preview
            || map.rect.width() < MIN_CANVAS
            || map.rect.height() < 4.0 * (HEIGHT + MARGIN)
            || !(curves
                || !ed.selected_fills.is_empty()
                || ed.selected_region.is_some()
                || !ed.selected_instances.is_empty()
                || !ed.selected_texts.is_empty())
            || canvas.is_pointer_button_down_on()
            || canvas.dragged()
            || self.canvas_occupied()
        {
            return None;
        }
        // (Only once the bar could show: finding these out goes through every pick, and a
        // move changes the drawing on every frame.)
        let combine = self.can_combine().is_ok();
        let distribute = self.can_distribute();
        let even = self.can_even_curvature();
        let items = if curves {
            self.quick_bar_items()
        } else {
            Vec::new()
        };
        // (Never left off, however narrow the canvas: it says what the relations do.)
        let switch = curves && self.relate_switch_shows();
        if items.is_empty() && !switch && !combine && !distribute && !even {
            return None;
        }
        let picks = self.picks_on_screen(map);
        let held = self.bar_held.take();
        self.bar_held =
            held.filter(|held| switch && held.canvas == map.rect && held.picks == picks);
        let right = map.rect.right() - MARGIN;
        // How many items and which extras show in this much room, and how big that is.
        let fill = |room: f32| {
            let count = how_many(painter, &items, switch, room);
            let (shown, more) = items.split_at(count);
            let width = |extras| bar_width(painter, shown, !more.is_empty(), switch, extras);
            // (Each is left off where the canvas is too narrow for it: the menus have them too.
            // The first thing on the bar always shows.)
            let mut extras = Extras::default();
            for (offered, with) in [
                (
                    combine,
                    Extras {
                        combine: true,
                        ..extras
                    },
                ),
                (
                    distribute,
                    Extras {
                        distribute: true,
                        ..extras
                    },
                ),
                (
                    even,
                    Extras {
                        even: true,
                        ..extras
                    },
                ),
            ] {
                let with = extras.and(with);
                let first = items.is_empty() && !switch && !extras.any();
                if offered && (first || width(with) <= room) {
                    extras = with;
                }
            }
            (count, extras, egui::vec2(width(extras), HEIGHT))
        };
        let panels = self.floating_windows();
        let under = |bar: egui::Rect| Under {
            pick: picks.iter().any(|pick| pick.intersects(bar.expand(8.0))),
            others: (keep_clear.iter().chain(&panels).copied())
                .filter(|r| r.intersects(bar))
                .collect(),
        };
        // Where it was, unless that is over something it wasn't over then.
        let held = self.bar_held.as_ref().and_then(|held| {
            let (count, extras, size) = fill(right - held.at.x);
            let left = held.at.x.min(right - size.x).max(map.rect.left() + MARGIN);
            let rect = egui::Rect::from_min_size(egui::pos2(left, held.at.y).round(), size);
            let (now, then) = (under(rect), &held.under);
            let clear =
                (!now.pick || then.pick) && now.others.iter().all(|r| then.others.contains(r));
            clear.then_some((rect, count, extras))
        });
        if held.is_none() {
            self.bar_held = None;
        }
        let (rect, shown, extras) = held.unwrap_or_else(|| {
            let (count, extras, size) = fill(map.rect.width() - 2.0 * MARGIN);
            let rect = place(map.rect, size, &picks, keep_clear, &panels);
            (rect, count, extras)
        });
        let under = under(rect);
        Some(QuickBar {
            rect,
            shown,
            items,
            picks,
            under,
            switch,
            extras,
        })
    }

    /// Where each thing picked shows on screen.
    fn picks_on_screen(&mut self, map: &ScreenMap) -> Vec<egui::Rect> {
        let areas = self.picked_area_bounds();
        let ed = &self.drawing.editor;
        ed.selection
            .iter()
            .chain(ed.selected_midpoints.iter())
            // (Plenty to tell by; a pick of thousands isn't walked every frame.)
            .take(2000)
            .filter_map(|id| ed.doc.shape(*id))
            .map(|shape| shape.bounds())
            .chain(areas)
            .chain(
                ed.selected_instances
                    .iter()
                    .map(|id| ed.instance_bounds(*id)),
            )
            .chain(
                ed.selected_texts
                    .iter()
                    .filter_map(|id| Some(ed.text_outline(*id)?.bounds)),
            )
            .filter(|b| !b.is_empty())
            .map(|b| egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max)))
            .collect()
    }

    /// The boxes of the areas picked: fills, and the area a click picked.
    fn picked_area_bounds(&mut self) -> Vec<drift_core::Bounds> {
        let ed = &mut self.drawing.editor;
        let mut out: Vec<_> = ed.region().map(|r| r.bounds).into_iter().collect();
        if !ed.selected_fills.is_empty() {
            let shapes = ed.fill_shapes();
            let picked = ed.selected_fills.iter().take(2000);
            out.extend(picked.filter_map(|f| Some(shapes.get(f)?.region.bounds)));
        }
        out
    }

    /// Draw the quick-constrain bar on the canvas, and do what is clicked on it.
    pub(crate) fn quick_bar(&mut self, ctx: &egui::Context, canvas: egui::Rect, bar: QuickBar) {
        let QuickBar {
            rect,
            items,
            shown,
            picks,
            under,
            switch,
            extras,
        } = bar;
        let dark = ctx.theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        let (shown, more) = items.split_at(shown);
        let tips = self.relation_tips();
        let mut switched = false;
        let mut chosen: Option<Item> = None;
        let mut combine: Option<Op> = None;
        let mut evened = false;
        let style = ctx.style_of(ctx.theme());
        let area = egui::Area::new(egui::Id::new("quick_bar"))
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            // (Where it was placed, to the point, from the first frame: it is clipped to the
            // canvas, and not moved by egui to fit a size it only knows a frame late.)
            .constrain_to(canvas)
            .constrain(false)
            .default_size(rect.size())
            .show(ctx, |ui| {
                egui::Frame::popup(&style)
                    .fill(n.raised)
                    .stroke(egui::Stroke::new(1.0, n.control_border))
                    .corner_radius(theme::radius::MENU)
                    // (With the 1 pt edge: 36 high around a row of 28.)
                    .inner_margin(egui::Margin {
                        left: PAD,
                        right: PAD,
                        top: 3,
                        bottom: 3,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_height(ROW);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for step in steps(shown, !more.is_empty(), switch, extras) {
                                let width = step_width(ui.painter(), &step);
                                let (item, response) = match step {
                                    Step::Gap(_) => {
                                        ui.add_space(width);
                                        continue;
                                    }
                                    Step::Caption => {
                                        caption(ui, "Constrain", width);
                                        continue;
                                    }
                                    Step::CombineCaption => {
                                        caption(ui, "Combine", width);
                                        continue;
                                    }
                                    Step::Combine(op) => {
                                        if combine_ui::tile(ui, op, TILE).clicked() {
                                            combine = Some(op);
                                        }
                                        continue;
                                    }
                                    Step::Relate => {
                                        if let Some(once) =
                                            relate_switch(ui, self.relate_once, width)
                                        {
                                            self.relate_once = once;
                                            switched = true;
                                        }
                                        continue;
                                    }
                                    Step::Distribute => {
                                        self.distribute_menu(ui, width);
                                        continue;
                                    }
                                    Step::Even => {
                                        evened |= even_chip(ui, width).clicked();
                                        continue;
                                    }
                                    Step::Divider => {
                                        divider(ui);
                                        continue;
                                    }
                                    Step::More => {
                                        if let Some(item) = more_menu(ui, more, width) {
                                            chosen = Some(item);
                                        }
                                        continue;
                                    }
                                    Step::Relation(item) => (item, relation_button(ui, item)),
                                    Step::Chip(item) => (item, dimension_chip(ui, item, width)),
                                };
                                if self.quick_tip(response, item, &tips).clicked() {
                                    chosen = Some(item.clone());
                                }
                            }
                        });
                    });
            });
        ctx.data_mut(|d| d.insert_temp(rect_id(), area.response.rect));
        if switched {
            self.bar_held = Some(Held {
                canvas,
                picks,
                at: rect.min,
                under,
            });
        }
        let now = ctx.input(|i| i.time);
        if let Some(op) = combine {
            self.run_command(ctx, crate::commands::Command::Combine(op));
            return;
        }
        if evened {
            self.run_command(ctx, crate::commands::Command::EvenCurvature);
            return;
        }
        let Some(item) = chosen else {
            return;
        };
        if !item.is_dimension {
            // (With Alt, the other of Keep and Once.)
            let flip = ctx.input(|i| i.modifiers.alt);
            self.apply_relation(item.option.label, flip, now);
        } else if let Some(id) = self.apply_constraint_option(&item.option, true, now) {
            // Let the user type the value straight away: in the Inspector's field when it
            // is in view (its tab in front, and the panels not all hidden), or else on the
            // dimension itself.
            let inspector =
                self.layout.is_shown(crate::dock::Panel::Inspector) && !self.dock_view.hide_all;
            if inspector {
                self.drawing.focus_dimension = Some(id);
            } else if self.show_dimensions {
                self.open_dimension_edit(id);
            }
        }
    }

    /// What a button on the bar says when pointed at: its name, what it does, and which of
    /// the picks give way (as the Inspector's chip says), in whole sentences.
    fn quick_tip(
        &self,
        response: egui::Response,
        item: &Item,
        tips: &RelationTips,
    ) -> egui::Response {
        let name = item.option.label;
        let what = if item.is_dimension {
            "Adds this dimension to what is picked. Type its value straight away."
        } else {
            relation_about(name)
        };
        let about = match self.drawing.editor.relation_role(name) {
            _ if item.is_dimension => what.to_owned(),
            Some("They all move") => format!(
                "{what} None of the picks is the active one, so all of them may move: \
                 Shift-click one to keep it where it is."
            ),
            Some(role) => format!("{what} {role}."),
            None => what.to_owned(),
        };
        let about = if item.is_dimension {
            about
        } else {
            tips.of(name, Some(about)).unwrap_or_default()
        };
        response.on_hover_ui(|ui| theme::command_tip(ui, name, "", &about))
    }
}

/// A caption on the bar: painted, so it is nothing to click and has no name of its own. Its
/// letters' middle is on the middle of the row, where the symbols' is.
fn caption(ui: &mut egui::Ui, text: &str, width: f32) {
    let n = theme::neutrals(ui.visuals().dark_mode);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), caption_font(), n.tertiary);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, ROW), egui::Sense::hover());
    ui.painter().galley(
        egui::pos2(rect.left(), rect.center().y - galley.mesh_bounds.center().y),
        galley,
        n.tertiary,
    );
}

/// A hairline between the relations and the dimensions.
fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(DIVIDER, 16.0), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        egui::Stroke::new(1.0, theme::hairline(ui)),
    );
}

/// The fill of a button on the bar: nothing at rest, so the symbols read as one row.
pub(crate) fn button_fill(ui: &egui::Ui, response: &egui::Response) -> Option<egui::Color32> {
    let n = theme::neutrals(ui.visuals().dark_mode);
    if response.is_pointer_button_down_on() {
        Some(n.pressed)
    } else if response.hovered() || response.has_focus() {
        Some(n.hover)
    } else {
        None
    }
}

/// A relation: a tile with the relation's own symbol, in the colour of the bar's text.
fn relation_button(ui: &mut egui::Ui, item: &Item) -> egui::Response {
    let n = theme::neutrals(ui.visuals().dark_mode);
    let (rect, response) = ui.allocate_exact_size(TILE, egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, item.label()));
    if let Some(fill) = button_fill(ui, &response) {
        ui.painter().rect_filled(rect, theme::radius::CONTROL, fill);
    }
    // (On whole pixels, so the symbol's strokes are as crisp as on the canvas.)
    let center = rect.center().round();
    annotations::paint_glyph_icon(
        ui.painter(),
        egui::Rect::from_center_size(center, egui::Vec2::splat(SYMBOL)),
        app::pie::glyph(item.option.label),
        n.text,
    );
    response
}

/// The room either side of each word on the switch, and inside its edge.
const SWITCH_PAD: f32 = 6.0;
const SWITCH_EDGE: f32 = 2.0;

/// How wide each half of the switch is: Keep, then Once.
fn switch_widths(painter: &egui::Painter) -> [f32; 2] {
    ["Keep", "Once"].map(|word| text_width(painter, word, caption_font()) + 2.0 * SWITCH_PAD)
}

/// Whether relations are kept, or made `once`: the two words, the one in force standing out.
/// Returns the one clicked. (Not [`theme::segmented`]: each is called more than its word, which
/// is what the Inspector's switch calls it.)
fn relate_switch(ui: &mut egui::Ui, once: bool, width: f32) -> Option<bool> {
    let dark = ui.visuals().dark_mode;
    let n = theme::neutrals(dark);
    let widths = switch_widths(ui.painter());
    let (track, whole) = ui.allocate_exact_size(egui::vec2(width, CHIP), egui::Sense::hover());
    ui.painter().rect(
        track,
        theme::radius::CONTROL + 1,
        theme::segment_track(dark),
        egui::Stroke::new(1.0, n.border),
        egui::StrokeKind::Inside,
    );
    let mut x = track.left() + SWITCH_EDGE;
    let mut clicked = None;
    for (i, (word, about)) in [
        ("Keep", relate_ui::KEEP_ABOUT),
        ("Once", relate_ui::ONCE_ABOUT),
    ]
    .into_iter()
    .enumerate()
    {
        let half = egui::Rect::from_min_size(
            egui::pos2(x, track.top() + SWITCH_EDGE),
            egui::vec2(widths[i], CHIP - 2.0 * SWITCH_EDGE),
        );
        x += widths[i];
        let on = once == (i == 1);
        let response = ui.interact(half, whole.id.with(("half", i)), egui::Sense::click());
        response.widget_info(|| {
            let name = format!("Relations: {word}");
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name)
        });
        if on {
            ui.painter().rect(
                half,
                theme::radius::CONTROL - 1,
                theme::segment_picked(dark),
                egui::Stroke::new(1.0, n.control_border),
                egui::StrokeKind::Inside,
            );
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                half,
                theme::radius::CONTROL - 1,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        let lit = on || response.hovered() || response.has_focus();
        ui.painter().text(
            half.center(),
            egui::Align2::CENTER_CENTER,
            word,
            caption_font(),
            if lit { n.text } else { n.secondary },
        );
        if response
            .on_hover_ui(|ui| theme::command_tip(ui, word, "", about))
            .clicked()
        {
            clicked = Some(i == 1);
        }
    }
    clicked
}

/// The command that matches the curvature where the picked curves meet.
const EVEN: &str = "Even curvature";

fn even_chip(ui: &mut egui::Ui, width: f32) -> egui::Response {
    chip(ui, EVEN, EVEN, width).on_hover_ui(|ui| {
        let about = "Moves the handles until the curvature matches (G2). Nothing is stored.";
        theme::command_tip(ui, EVEN, "", about);
    })
}

/// A dimension: a compact chip with its name.
fn dimension_chip(ui: &mut egui::Ui, item: &Item, width: f32) -> egui::Response {
    chip(ui, item.option.label, &item.label(), width)
}

/// A chip that says `text`, called `name`.
fn chip(ui: &mut egui::Ui, text: &str, name: &str, width: f32) -> egui::Response {
    let n = theme::neutrals(ui.visuals().dark_mode);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), chip_font(), n.text);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, CHIP), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let fill = button_fill(ui, &response).unwrap_or(n.control);
    ui.painter().rect(
        rect,
        theme::radius::CONTROL,
        fill,
        egui::Stroke::new(1.0, n.control_border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        n.text,
    );
    response
}

/// A button on the bar that opens a menu: `text` and a chevron, called `name`.
pub(super) fn menu_chip(ui: &mut egui::Ui, text: &str, name: &str, width: f32) -> egui::Response {
    let n = theme::neutrals(ui.visuals().dark_mode);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), chip_font(), n.text);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, CHIP), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    if let Some(fill) = button_fill(ui, &response) {
        ui.painter().rect_filled(rect, theme::radius::CONTROL, fill);
    }
    ui.painter().galley(
        egui::pos2(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
        galley,
        n.text,
    );
    // A chevron: there is more under it.
    theme::chevron(
        ui.painter(),
        egui::pos2(rect.right() - 12.0, rect.center().y + 0.5),
        true,
        n.secondary,
    );
    response
}

/// What didn't fit on the bar, in a menu. Returns the one chosen.
fn more_menu(ui: &mut egui::Ui, items: &[Item], width: f32) -> Option<Item> {
    let n = theme::neutrals(ui.visuals().dark_mode);
    let response = menu_chip(ui, "More", "More constraints", width);
    let mut chosen = None;
    egui::Popup::menu(&response).show(|ui| {
        ui.set_min_width(170.0);
        for item in items {
            let (row, response) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, item.label())
            });
            if response.hovered() {
                ui.painter()
                    .rect_filled(row, theme::radius::CONTROL, n.hover);
            }
            let mut x = row.left() + 8.0;
            if !item.is_dimension {
                annotations::paint_glyph_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(
                        egui::pos2(x + 8.0, row.center().y).round(),
                        egui::Vec2::splat(15.0),
                    ),
                    app::pie::glyph(item.option.label),
                    n.secondary,
                );
            }
            x += 24.0;
            ui.painter().text(
                egui::pos2(x, row.center().y),
                egui::Align2::LEFT_CENTER,
                item.option.label,
                egui::FontId::proportional(theme::size::BODY),
                n.text,
            );
            if response.clicked() {
                chosen = Some(item.clone());
                ui.close();
            }
        }
    });
    chosen
}
