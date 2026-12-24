//! A placed view's title on its sheet: dragged on its own, and set up in the Inspector.

use drift_core::sheets::MOST_RULE;
use drift_core::{DVec2, PlacedView, Sheet, SheetId};
use eframe::egui::{self, PointerButton};

use crate::app::sheets_ui::ViewGrip;
use crate::*;

/// Nearer its usual spot than this, across or down (paper mm), a dragged title goes back in
/// line with it.
const IN_LINE_MM: f64 = 2.0;
/// The furthest a title is dragged from its usual spot (paper mm).
const FURTHEST: f64 = 2000.0;
/// The rule's length when it is first given one (paper mm).
const RULE_START: f64 = 60.0;

/// A title being dragged: whose, and as it was.
#[derive(Clone, Debug)]
pub(crate) struct TitleDrag {
    sheet: SheetId,
    index: usize,
    was: PlacedView,
    from: DVec2,
}

/// The rows of a placed view's title. True if one was typed or dragged in.
pub(crate) fn caption_rows(ui: &mut egui::Ui, view: &mut PlacedView) -> bool {
    let name = view.title().to_owned();
    let set = &mut view.caption;
    let mut typing = false;
    theme::row(ui, "Title text", |ui| {
        let field = theme::field(
            ui,
            egui::TextEdit::singleline(&mut set.text)
                .hint_text(name)
                .desired_width(ui.available_width()),
        );
        typing |= field
            .on_hover_text("On this sheet, in place of the view's name")
            .changed();
    });
    theme::row(ui, "Rule", |ui| {
        let mut own = set.rule.is_some();
        if theme::checkbox(ui, &mut own, "Length")
            .on_hover_text("Off: as long as the title")
            .changed()
        {
            set.rule = own.then_some(RULE_START);
        }
        if let Some(length) = &mut set.rule {
            let field = egui::DragValue::new(length)
                .speed(0.5)
                .range(5.0..=MOST_RULE)
                // (A shorter one in a file isn't changed by looking at it.)
                .clamp_existing_to_range(false)
                .suffix(" mm");
            typing |= theme::drag(ui, field).changed();
        }
    });
    theme::row(ui, "Under it", |ui| {
        ui.vertical(|ui| {
            theme::checkbox(ui, &mut set.bar, "Scale bar");
            theme::checkbox(ui, &mut set.references, "Referenced on")
                .on_hover_text("The sheets with a mark that points at the view");
        });
    });
    if set.offset != DVec2::ZERO
        && ui
            .button("Move title back")
            .on_hover_text("To its usual place, under the view")
            .clicked()
    {
        set.offset = DVec2::ZERO;
    }
    typing
}

impl DriftApp {
    /// Dragging a placed view's title moves it, and the frame stays. One undo step a drag. True
    /// while one is dragged.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn title_drag_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
        layouts: &[crate::sheet_notes::SheetLayout],
    ) -> bool {
        let map = self.paper_map(rect);
        if self.drawing.view.title_drag.is_none()
            && response.drag_started_by(PointerButton::Primary)
            // (With Alt it is the view's drawing that slides, and with Shift a box adds.)
            && !ui.input(|i| i.modifiers.alt || i.modifiers.shift)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && Self::sheet_annotation_at(layouts, from).is_none()
            // (A detail's outline comes first, as it does under the pointer.)
            && self.callout_at(rect, sheet, views, from).is_none()
            && let Some(index) = title_at(sheet, views, map.to_world(from))
            && !gives_way(views, index, self.view_grip_at(rect, sheet, views, from, false))
        {
            self.pick_views(id, views, [index].into(), index);
            self.pick_whole_groups(None);
            if self.say_stays(id, &([index].into(), Default::default())) {
                return true;
            }
            self.drawing.view.title_drag = Some(TitleDrag {
                sheet: id,
                index,
                was: views[index].clone(),
                from: map.to_world(from),
            });
            self.drawing.editor.doc.begin();
        }
        let Some(drag) = self.drawing.view.title_drag.clone() else {
            return false;
        };
        // (The view may have gone from there meanwhile: what it was isn't put on another.)
        let its = |v: &PlacedView| v.id == drag.was.id && v.port == drag.was.port;
        if drag.sheet != id || !views.get(drag.index).is_some_and(its) {
            self.cancel_title_drag();
            return true;
        }
        if let Some(pos) = response.interact_pointer_pos() {
            let mut moved = drag.was.clone();
            let mut to = drag.was.caption.offset + map.to_world(pos) - drag.from;
            // In line with its usual spot again, across and down apart (Ctrl: freely).
            if !ui.input(|i| i.modifiers.command) {
                for k in 0..2 {
                    if to[k].abs() < IN_LINE_MM {
                        to[k] = 0.0;
                    }
                }
            }
            let far = DVec2::splat(FURTHEST);
            moved.caption.offset = to.clamp(-far, far);
            let doc = &mut self.drawing.editor.doc;
            doc.set_placed_view(drag.sheet, drag.index, &moved);
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        if !response.dragged_by(PointerButton::Primary) {
            self.drawing.view.title_drag = None;
            let doc = &self.drawing.editor.doc;
            let now = doc
                .sheet(drag.sheet)
                .and_then(|s| Some(s.viewports.get(drag.index)?.caption.offset));
            if now == Some(drag.was.caption.offset) {
                self.drawing.editor.doc.rollback();
                self.drawing.editor.sync();
            } else {
                self.drawing.editor.commit("Move view title");
            }
        }
        true
    }

    /// Give up a title being dragged. Returns whether one was.
    pub(crate) fn cancel_title_drag(&mut self) -> bool {
        if self.drawing.view.title_drag.take().is_none() {
            return false;
        }
        self.drawing.editor.doc.rollback();
        self.drawing.editor.sync();
        true
    }
}

/// Whether a press on view `index`'s title is for what `grip` holds there: a handle of the
/// picked view's frame, or another view, over a title in its usual place. (A title moved onto
/// a view was put there: it is taken hold of, and typed in, where it is.)
pub(crate) fn gives_way(
    views: &[PlacedView],
    index: usize,
    grip: Option<(usize, ViewGrip)>,
) -> bool {
    match grip {
        Some((_, ViewGrip::Resize(..))) => true,
        Some((on, ViewGrip::Move)) => {
            let usual = |v: &PlacedView| v.caption.offset == DVec2::ZERO;
            on != index && views.get(index).is_none_or(usual)
        }
        _ => false,
    }
}

/// The view whose title is at `at` on the paper (the topmost).
fn title_at(sheet: &Sheet, views: &[PlacedView], at: DVec2) -> Option<usize> {
    (0..views.len()).rev().find(|i| {
        drift_draft::sheet::view_title_bounds(sheet, views, *i)
            .is_some_and(|b| at.cmpge(b.min).all() && at.cmple(b.max).all())
    })
}
