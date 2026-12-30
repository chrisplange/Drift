//! Combine (#754): Add, Subtract, Intersect and Divide on the picked closed shapes, from the
//! Modify menu, the palette and the quick bar.

use std::collections::BTreeSet;

use crate::app::palette::Command;
use crate::*;
use drift_edit::combine::{NoCombine, Op};
use drift_edit::picks_at::PicksAt;

/// The operations, in the order they are listed everywhere.
pub(crate) const OPS: [Op; 4] = [Op::Add, Op::Subtract, Op::Intersect, Op::Divide];

/// Modify's Combine submenu.
pub(crate) const MENU: [Command; 4] = [
    Command::Combine(Op::Add),
    Command::Combine(Op::Subtract),
    Command::Combine(Op::Intersect),
    Command::Combine(Op::Divide),
];

/// Whether the picks can be combined, as last found: asked every frame by the quick bar.
#[derive(Default)]
pub(crate) struct CombineMemo {
    known: Option<(Key, Result<(), NoCombine>)>,
    /// Where many picks were when it was found: it stays so while they move as one.
    at: Option<PicksAt>,
    /// How many times that was found out (tests).
    pub(crate) made: usize,
}

/// What it was found for: the drawing, and everything picked that counts.
#[derive(PartialEq)]
struct Key {
    drawing: (u64, u64),
    curves: BTreeSet<drift_core::EntityId>,
    fills: BTreeSet<drift_core::FillId>,
    copies: usize,
    area: Option<[u64; 2]>,
}

impl CombineMemo {
    /// Let go of where the picks were (the drawing waits in a tab behind).
    pub(crate) fn rest(&mut self) {
        self.at = None;
    }

    pub(crate) fn of(&mut self, ed: &mut Editor) -> Result<(), NoCombine> {
        // (Compared where they are: a big pick isn't copied every frame.)
        let area = ed.selected_region.map(|p| [p.x.to_bits(), p.y.to_bits()]);
        let drawing = (ed.doc.lineage(), ed.doc.revision());
        if let Some((k, found)) = &self.known
            && k.drawing == drawing
            && k.copies == ed.selected_instances.len()
            && k.area == area
            && k.fills == ed.selected_fills
            && k.curves == ed.selection
        {
            return found.clone();
        }
        if let Some((k, found)) = &mut self.known
            // (Ends that meet are told by a tolerance that grows with the distance out.)
            && self.at.as_ref().is_some_and(|at| at.moved_nearby(ed))
        {
            k.drawing = drawing;
            return found.clone();
        }
        self.made += 1;
        let found = ed.can_combine();
        // (A curve that is not solid bounds an area only where a fill has it for an edge, and
        // what fills have is not what this goes by.)
        let solid = |id: &drift_core::EntityId| {
            (ed.doc.get(*id)).is_some_and(|e| e.style == drift_core::LineKind::Solid)
        };
        self.at = PicksAt::of(ed).filter(|_| ed.selection.iter().all(solid));
        let key = Key {
            drawing,
            curves: ed.selection.clone(),
            fills: ed.selected_fills.clone(),
            copies: ed.selected_instances.len(),
            area,
        };
        self.known = Some((key, found.clone()));
        found
    }
}

impl DriftApp {
    /// Whether the picks can be combined, or why not. On a sheet nothing of the model is
    /// picked.
    pub(crate) fn can_combine(&mut self) -> Result<(), NoCombine> {
        if self.drawing.view.sheet_preview {
            return Err(NoCombine::Few);
        }
        let d = &mut self.drawing;
        d.combine_memo.of(&mut d.editor)
    }

    /// Combine the picked shapes, or say why not. (What it did, the editor says.)
    pub(crate) fn combine_picked(&mut self, op: Op) {
        // (A move in hand is given up first: its transaction is still open.)
        self.abort_operation();
        if let Err(why) = self.drawing.editor.combine_shapes(op) {
            self.drawing.editor.out.notice = Some(why);
        }
    }
}

/// An operation's tile on the quick bar, `size` big: its picture, two squares and what is
/// left of them.
pub(crate) fn tile(ui: &mut egui::Ui, op: Op, size: egui::Vec2) -> egui::Response {
    let n = theme::neutrals(ui.visuals().dark_mode);
    let spec = commands::spec(Command::Combine(op));
    let (title, about) = spec.map_or(("", ""), |s| (s.title, s.description));
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Combine: {title}"))
    });
    if let Some(fill) = app::quick_bar::button_fill(ui, &response) {
        ui.painter().rect_filled(rect, theme::radius::CONTROL, fill);
    }
    paint(ui.painter(), rect.center(), op, n.text, n.tertiary);
    response.on_hover_ui(|ui| theme::command_tip(ui, title, "", about))
}

/// The picture of an operation, 16 points square round `center`: what it leaves in `ink`, the
/// outline of what goes in `faint`.
fn paint(
    painter: &egui::Painter,
    center: egui::Pos2,
    op: Op,
    ink: egui::Color32,
    faint: egui::Color32,
) {
    /// The squares' side, and how far apart they are.
    const SIDE: f32 = 10.0;
    const STEP: f32 = 6.0;
    // (On whole points, so its edges are crisp.)
    let o = center.round() - egui::Vec2::splat((SIDE + STEP) / 2.0);
    let square =
        |at: f32| egui::Rect::from_min_size(o + egui::Vec2::splat(at), egui::Vec2::splat(SIDE));
    let (lower, upper) = (square(0.0), square(STEP));
    let both = lower.intersect(upper);
    let fill = |r: egui::Rect| {
        painter.rect_filled(r, 0.0, ink);
    };
    let outline = |r: egui::Rect| {
        let stroke = egui::Stroke::new(1.0, faint);
        painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Inside);
    };
    // A square without the corner the other is on, `gap` short of it.
    let rest = |square: egui::Rect, gap: f32| {
        let (over, beside) = if square == lower {
            (
                egui::Rect::from_min_max(square.min, egui::pos2(square.max.x, both.min.y - gap)),
                egui::Rect::from_min_max(
                    egui::pos2(square.min.x, both.min.y - gap),
                    egui::pos2(both.min.x - gap, square.max.y),
                ),
            )
        } else {
            (
                egui::Rect::from_min_max(egui::pos2(square.min.x, both.max.y + gap), square.max),
                egui::Rect::from_min_max(
                    egui::pos2(both.max.x + gap, square.min.y),
                    egui::pos2(square.max.x, both.max.y + gap),
                ),
            )
        };
        fill(over);
        fill(beside);
    };
    match op {
        Op::Add => {
            fill(lower);
            fill(upper);
        }
        Op::Subtract => {
            outline(upper);
            rest(lower, 0.0);
        }
        Op::Intersect => {
            outline(lower);
            outline(upper);
            fill(both);
        }
        Op::Divide => {
            rest(lower, 1.0);
            rest(upper, 1.0);
            fill(both);
        }
    }
}
