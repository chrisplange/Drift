//! Detail views called out on a sheet: the circle or rectangle drawn on a view, the detail placed from it,
//! and dragging that outline afterwards.

use crate::app::placement_ui::{NamesView, mark_set_rows, reads_row};
use drift_core::sheets::BUBBLE_LEADER_MAX;
use drift_core::sheets::{detail_scale, scale_label};
use drift_core::{
    DVec2, Detail, DetailCallout, DetailShape, PlacedView, Sheet, SheetId, View, ViewId, Viewport,
};
use drift_draft::sheet::{BUBBLE_RADIUS, bubble_to, callout_box, callout_bubble, callout_text};
use drift_geom::SnapOptions;
use eframe::egui::{self, PointerButton};

use crate::app::sheet_editor::SheetPick;
use crate::{DriftApp, theme};

/// How long a new bubble's leader is (paper mm).
const NEW_LEADER: f64 = 8.0;

/// The smallest a callout can be (half its size, paper mm on the parent).
const MIN_RADIUS: f64 = 1.0;
/// How near a callout's outline or middle counts (points).
const REACH: f32 = 6.0;

/// A detail view being called out on a sheet.
#[derive(Clone, Debug)]
pub(crate) struct DetailDraft {
    sheet: SheetId,
    stage: Stage,
}

/// What the next click does. `parent` is the index of the viewport the circle is on, and its
/// view. A circle's `start` is its middle, a rectangle's a corner (world mm).
#[derive(Clone, Debug)]
enum Stage {
    Start,
    Size {
        parent: (usize, ViewId),
        start: DVec2,
    },
    Place {
        parent: (usize, ViewId),
        area: Area,
    },
}

/// What a detail shows: its middle and half its size (world mm).
#[derive(Clone, Copy, Debug)]
struct Area {
    shape: DetailShape,
    center: DVec2,
    half: DVec2,
}

impl Area {
    /// Drawn from `start` (a circle's middle, a rectangle's corner) to `end`.
    fn drawn(shape: DetailShape, start: DVec2, end: DVec2) -> Self {
        let (center, half) = match shape {
            DetailShape::Circle => (start, DVec2::splat(start.distance(end))),
            DetailShape::Rectangle => ((start + end) * 0.5, (end - start).abs() * 0.5),
        };
        Self {
            shape,
            center,
            half,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalloutGrip {
    Center,
    /// The outline: the sides taken hold of, for a rectangle (as a view's resize grip).
    Edge(i8, i8),
    Label,
}

/// A callout being dragged: the detail as it was, and the view the callout is on.
#[derive(Clone, Debug)]
pub(crate) struct CalloutDrag {
    view: ViewId,
    grip: CalloutGrip,
    parent: PlacedView,
    was: View,
    /// The paper point it was taken hold of at.
    from: DVec2,
    /// Where the middle of its bubble was then, on the paper.
    ring: Option<DVec2>,
}

impl DriftApp {
    /// Detail view: the next clicks on the sheet outline it on a view and place it.
    pub(crate) fn start_detail(&mut self, sheet: SheetId) {
        self.set_tool(drift_edit::tools::ToolKind::Select);
        self.abort_operation();
        self.drawing.view.detail_draft = Some(DetailDraft {
            sheet,
            stage: Stage::Start,
        });
    }

    /// The shape to draw a detail as. One being drawn starts over.
    pub(crate) fn set_detail_shape(&mut self, shape: DetailShape) {
        self.drawing.view.detail_shape = shape;
        if let Some(d) = &mut self.drawing.view.detail_draft {
            d.stage = Stage::Start;
        }
    }

    /// Give up a detail being called out, or a callout being dragged. Returns whether one was.
    pub(crate) fn cancel_detail(&mut self) -> bool {
        if self.drawing.view.detail_draft.take().is_some() {
            return true;
        }
        if self.drawing.view.callout_drag.take().is_none() {
            return false;
        }
        self.drawing.editor.doc.rollback();
        self.drawing.editor.sync();
        true
    }

    fn draft_parent(views: &[PlacedView], parent: (usize, ViewId)) -> Option<&PlacedView> {
        views.get(parent.0).filter(|v| v.id == parent.1)
    }

    /// The model point under paper point `paper` through `view`, snapped to geometry.
    fn detail_snap(&self, view: &PlacedView, paper: DVec2, zoom: f64, free: bool) -> DVec2 {
        let world = view.to_world(paper);
        if free {
            return world;
        }
        let ed = &self.drawing.editor;
        let out = ed.left_out(&view.hidden_layers, &view.hidden_things);
        self.drawing
            .editor
            .sketch_snap(
                world,
                SnapOptions {
                    tolerance: f64::from(REACH) * view.scale / zoom,
                    grid: None,
                    from: None,
                },
                |e| out.entity(&self.drawing.editor.doc, e),
            )
            .map_or(world, |s| s.at)
    }

    /// The scale a detail of `parent` starts at.
    fn new_detail_scale(&self, parent: &PlacedView) -> f64 {
        detail_scale(parent.scale, self.imperial())
    }

    /// While a detail is being called out: its clicks. True while it is, so the pointer does
    /// nothing else.
    pub(crate) fn detail_draft_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
    ) -> bool {
        let Some(draft) = self.drawing.view.detail_draft.clone() else {
            return false;
        };
        let parent = match &draft.stage {
            Stage::Start => None,
            Stage::Size { parent, .. } | Stage::Place { parent, .. } => Some(*parent),
        };
        // (The view it was started on went: an undo, say.)
        let gone = parent.is_some_and(|p| Self::draft_parent(views, p).is_none());
        if draft.sheet != id || gone || response.clicked_by(PointerButton::Secondary) {
            self.drawing.view.detail_draft = None;
            return true;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let Some(pos) = response.interact_pointer_pos().or(response.hover_pos()) else {
            return true;
        };
        let map = self.paper_map(rect);
        let paper = map.to_world(pos);
        let clicked = response.clicked_by(PointerButton::Primary);
        let down = clicked || response.drag_stopped_by(PointerButton::Primary);
        let next = |stage| Some(DetailDraft { sheet: id, stage });
        match draft.stage {
            Stage::Start => {
                // A click, or a press that is dragged out.
                let start = if response.drag_started_by(PointerButton::Primary) {
                    ui.input(|i| i.pointer.press_origin())
                        .map(|p| map.to_world(p))
                } else {
                    clicked.then_some(paper)
                };
                if let Some(at) = start
                    && let Some(i) = Self::view_under(views, at)
                {
                    // (A rectangle's corner stands off the geometry: it isn't snapped.)
                    let free = self.drawing.view.detail_shape == DetailShape::Rectangle
                        || ui.input(|i| i.modifiers.alt);
                    let start = self.detail_snap(&views[i], at, map.camera.scale, free);
                    let parent = (i, views[i].id);
                    self.drawing.view.detail_draft = next(Stage::Size { parent, start });
                }
            }
            Stage::Size { parent, start } => {
                let view = &views[parent.0];
                let shape = self.drawing.view.detail_shape;
                let area = Area::drawn(shape, start, view.to_world(paper));
                if down && area.half.min_element() >= MIN_RADIUS * view.scale {
                    self.drawing.view.detail_draft = next(Stage::Place { parent, area });
                }
            }
            Stage::Place { parent, area } => {
                if down {
                    self.drawing.view.detail_draft = None;
                    let parent = &views[parent.0];
                    let scale = self.new_detail_scale(parent);
                    let at = Self::detail_place(sheet, parent.turn.sides(area.half) / scale, paper);
                    self.place_detail(id, parent, area, scale, at);
                }
            }
        }
        true
    }

    /// The topmost view whose frame holds paper point `at`.
    fn view_under(views: &[PlacedView], at: DVec2) -> Option<usize> {
        views.iter().rposition(|v| {
            let b = v.frame.bounds();
            at.cmpge(b.min).all() && at.cmple(b.max).all()
        })
    }

    /// `at` moved so that a detail of half size `half` (paper mm) is inside the sheet's drawing area,
    /// where it fits.
    fn detail_place(sheet: &Sheet, half: DVec2, at: DVec2) -> DVec2 {
        let area = drift_draft::sheet::drawing_area(sheet);
        let half = half.min(area.size() * 0.5);
        at.max(area.min + half).min(area.max - half)
    }

    /// Make a detail of `parent` and put it on the sheet, picked: one undo step.
    fn place_detail(
        &mut self,
        id: SheetId,
        parent: &PlacedView,
        area: Area,
        scale: f64,
        at: DVec2,
    ) {
        let doc = &mut self.drawing.editor.doc;
        let Some(mut sheet) = doc.sheet(id).cloned() else {
            return;
        };
        let label = doc.next_detail_label();
        let crop = drift_core::Bounds {
            min: area.center - area.half,
            max: area.center + area.half,
        };
        let mut view = View::new(Detail::name(&label), crop, scale);
        (view.center, view.size) = (area.center, area.half * 2.0);
        // It shows what its parent does, but not the model's dimensions and notes, which its
        // outline would cut.
        view.hidden_layers.clone_from(&parent.hidden_layers);
        view.layer_looks.clone_from(&parent.layer_looks);
        view.hidden_things.clone_from(&parent.hidden_things);
        view.thing_looks.clone_from(&parent.thing_looks);
        view.construction = parent.construction;
        (view.fills, view.texts) = (parent.fills, parent.texts);
        view.dimensions = false;
        view.notes = false;
        // (A bubble, where the drawing's last one is.)
        let last = doc.views().filter_map(|(_, v)| v.detail.as_ref()).last();
        view.detail = Some(Detail {
            shape: area.shape,
            bubble: last.and_then(|d| d.bubble),
            ..Detail::new(parent.id, label)
        });
        doc.begin();
        let made = doc.add_view(view);
        let mut port = Viewport::new(made, at);
        port.title = true;
        port.border = true;
        // (It lies as what it was drawn round does.)
        port.turn = parent.turn;
        sheet.viewports.push(port);
        let index = sheet.viewports.len() - 1;
        doc.set_sheet(id, sheet);
        self.drawing.editor.commit("Detail view");
        self.drawing.view.sheet_view = index;
        self.drawing.picked_view = Some(made);
        self.drawing.view.view_set = None;
        self.drawing.view.sheet_pick = SheetPick::View;
        self.show_panel(crate::dock::Panel::Inspector);
    }

    /// The callout under `pos`: the index of the view it is on, the callout and the grip.
    pub(crate) fn callout_at(
        &self,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
        pos: egui::Pos2,
    ) -> Option<(usize, DetailCallout, CalloutGrip)> {
        let map = self.paper_map(rect);
        let paper = map.to_world(pos);
        let reach = f64::from(REACH) / map.camera.scale;
        let top = Self::view_under(views, paper);
        for (i, view) in views.iter().enumerate().rev() {
            // (Under another view's paper.)
            if top.is_some_and(|t| t > i) {
                continue;
            }
            for c in self.drawing.editor.doc.detail_callouts(sheet, view) {
                let (center, half) = callout_box(view, &c);
                let text = callout_text(view, &c);
                let picked = self.drawing.picked_view == Some(c.view);
                let d = paper - center;
                let edge = match c.shape {
                    DetailShape::Circle => {
                        ((d.length() - half.x).abs() <= reach).then_some(CalloutGrip::Edge(0, 0))
                    }
                    DetailShape::Rectangle => {
                        let side = |k: usize| {
                            if (d[k].abs() - half[k]).abs() > reach {
                                0
                            } else if d[k] < 0.0 {
                                -1
                            } else {
                                1
                            }
                        };
                        let near = d.abs().cmple(half + DVec2::splat(reach)).all();
                        let (x, y) = (side(0), side(1));
                        (near && (x, y) != (0, 0)).then_some(CalloutGrip::Edge(x, y))
                    }
                };
                let grip = if paper.cmpge(text.min).all() && paper.cmple(text.max).all() {
                    CalloutGrip::Label
                } else if let Some(edge) = edge {
                    edge
                } else if picked && d.length() <= reach {
                    CalloutGrip::Center
                } else {
                    continue;
                };
                return Some((i, c, grip));
            }
        }
        None
    }

    /// Picking and dragging callouts. True when the pointer is theirs this frame.
    pub(crate) fn callout_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
    ) -> bool {
        let map = self.paper_map(rect);
        if let Some(drag) = self.drawing.view.callout_drag.clone() {
            if let Some(pos) = response.interact_pointer_pos() {
                let world = drag.parent.to_world(map.to_world(pos));
                let out = world - drag.was.center;
                let mut v = drag.was.clone();
                match drag.grip {
                    CalloutGrip::Center => v.center += world - drag.parent.to_world(drag.from),
                    CalloutGrip::Edge(0, 0) => {
                        let r = out.length().max(MIN_RADIUS * drag.parent.scale);
                        v.size = DVec2::splat(2.0 * r);
                    }
                    CalloutGrip::Edge(dx, dy) => {
                        // (Held by its side on the paper.)
                        let (dx, dy) = drag.parent.turn.side((dx, dy));
                        // The sides held follow the pointer, never past the opposite ones.
                        let least = 2.0 * MIN_RADIUS * drag.parent.scale;
                        let b = drag.was.crop();
                        let (mut min, mut max) = (b.min, b.max);
                        for (k, side) in [dx, dy].into_iter().enumerate() {
                            match side {
                                -1 => min[k] = world[k].min(max[k] - least),
                                1 => max[k] = world[k].max(min[k] + least),
                                _ => {}
                            }
                        }
                        (v.center, v.size) = ((min + max) * 0.5, max - min);
                    }
                    CalloutGrip::Label => {
                        let shown = &drag.parent;
                        if let Some(d) = &mut v.detail {
                            if let Some(ring) = drag.ring {
                                // The ring follows the pointer from where it was held, on a
                                // leader straight out from the outline.
                                let ring = ring + map.to_world(pos) - drag.from;
                                let center = shown.to_paper(drag.was.center);
                                let half = shown.turn.sides(drag.was.size) * 0.5 / shown.scale;
                                if let Some((angle, leader)) =
                                    bubble_to(d.shape, center, half, ring)
                                {
                                    let way = shown.model_way(DVec2::from_angle(angle));
                                    (d.angle, d.bubble) = (way.to_angle(), Some(leader));
                                }
                            } else if out.length() > 0.0 {
                                d.angle = out.to_angle();
                            }
                        }
                    }
                }
                self.drawing.editor.doc.set_view(drag.view, v);
            }
            if !response.dragged_by(PointerButton::Primary) {
                self.drawing.view.callout_drag = None;
                self.drawing.editor.commit(match drag.grip {
                    CalloutGrip::Center => "Move detail callout",
                    CalloutGrip::Edge(..) => "Resize detail callout",
                    CalloutGrip::Label if drag.ring.is_some() => "Move callout bubble",
                    CalloutGrip::Label => "Move detail letter",
                });
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return true;
        }
        if self.drawing.view.view_drag.is_some() || self.drawing.view.view_box.is_some() {
            return false;
        }
        let started = response.drag_started_by(PointerButton::Primary);
        let pos = if started {
            ui.input(|i| i.pointer.press_origin())
        } else {
            response.hover_pos().or(response.interact_pointer_pos())
        };
        let Some((pos, (parent, c, grip))) =
            pos.and_then(|p| Some((p, self.callout_at(rect, sheet, views, p)?)))
        else {
            return false;
        };
        ui.ctx().set_cursor_icon(match grip {
            CalloutGrip::Center => egui::CursorIcon::Move,
            CalloutGrip::Edge(0, 0) => egui::CursorIcon::AllScroll,
            CalloutGrip::Edge(0, _) => egui::CursorIcon::ResizeVertical,
            CalloutGrip::Edge(_, 0) => egui::CursorIcon::ResizeHorizontal,
            CalloutGrip::Edge(dx, dy) if dx == dy => egui::CursorIcon::ResizeNeSw,
            CalloutGrip::Edge(..) => egui::CursorIcon::ResizeNwSe,
            CalloutGrip::Label => egui::CursorIcon::Grab,
        });
        let clicked = response.clicked_by(PointerButton::Primary)
            || response.clicked_by(PointerButton::Secondary);
        if started || clicked {
            // The detail is picked, where it is on this sheet.
            match views.iter().position(|v| v.id == c.view) {
                Some(i) => self.pick_views(id, views, [i].into(), i),
                None => self.drawing.picked_view = Some(c.view),
            }
            if clicked {
                self.show_panel(crate::dock::Panel::Inspector);
            }
        }
        // (The outline is the detail's crop: locked on this sheet, it stays. Not where it has a
        // crop of its own there, which the outline isn't.)
        let locked = (0..views.len())
            .find(|i| views[*i].id == c.view && !views[*i].own && self.view_stays(sheet, *i));
        if started
            && grip != CalloutGrip::Label
            && let Some(i) = locked
        {
            self.say_stays(id, &([i].into(), Default::default()));
            return true;
        }
        if started && let Some(was) = self.drawing.editor.doc.view(c.view).cloned() {
            self.drawing.view.callout_drag = Some(CalloutDrag {
                view: c.view,
                grip,
                parent: views[parent].clone(),
                was,
                from: map.to_world(pos),
                ring: callout_bubble(&views[parent], &c).map(|(_, ring)| ring),
            });
            self.drawing.editor.doc.begin();
        }
        true
    }

    /// What to do next with a detail view being drawn, if one is.
    pub(crate) fn detail_step_hint(&self) -> Option<&'static str> {
        let draft = self.drawing.view.detail_draft.as_ref()?;
        let shape = self.drawing.view.detail_shape;
        Some(match (&draft.stage, shape) {
            (Stage::Start, DetailShape::Circle) => {
                "Detail view: click the middle of the detail inside a view, or drag its circle \
                 out (Alt: no snapping) · Shift+V: rectangle · Esc cancels"
            }
            (Stage::Start, DetailShape::Rectangle) => {
                "Detail view: click a corner of the detail inside a view, or drag its rectangle \
                 out · Shift+V: circle · Esc cancels"
            }
            (Stage::Size { .. }, DetailShape::Circle) => {
                "Click how far out the detail reaches · Esc cancels"
            }
            (Stage::Size { .. }, DetailShape::Rectangle) => {
                "Click the opposite corner · Esc cancels"
            }
            (Stage::Place { .. }, _) => "Click where the detail goes · Esc cancels",
        })
    }

    /// Over the sheet: the detail being called out, or the picked or hovered callouts.
    pub(crate) fn paint_details(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
        dark: bool,
    ) {
        let accent = theme::accent(dark);
        let stroke = egui::Stroke::new(1.5, accent);
        let map = self.paper_map(rect);
        let zoom = map.camera.scale;
        // An outline, from its middle and half its size on the paper.
        let outline = |shape, center: DVec2, half: DVec2, fill| {
            let at = map.to_screen(center);
            let half = half * zoom;
            match shape {
                DetailShape::Circle => painter.circle(at, half.x as f32, fill, stroke),
                DetailShape::Rectangle => painter.rect(
                    egui::Rect::from_center_size(
                        at,
                        egui::vec2(half.x as f32, half.y as f32) * 2.0,
                    ),
                    0.0,
                    fill,
                    stroke,
                    egui::StrokeKind::Middle,
                ),
            };
        };
        let clear = egui::Color32::TRANSPARENT;
        let hover = painter
            .ctx()
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p));
        let Some(draft) = &self.drawing.view.detail_draft else {
            let over = hover
                .filter(|_| self.drawing.view.callout_drag.is_none() && !self.sheet_tool())
                .and_then(|p| self.callout_at(rect, sheet, views, p))
                .map(|(i, c, _)| (i, c.view));
            for (i, view) in views.iter().enumerate() {
                for c in self.drawing.editor.doc.detail_callouts(sheet, view) {
                    let picked = self.drawing.picked_view == Some(c.view)
                        && self.drawing.view.sheet_pick == SheetPick::View;
                    if !picked && over != Some((i, c.view)) {
                        continue;
                    }
                    let (center, half) = callout_box(view, &c);
                    outline(c.shape, center, half, clear);
                    if let Some((from, ring)) = callout_bubble(view, &c) {
                        let out = (ring - from).normalize_or_zero() * BUBBLE_RADIUS;
                        let ends = [from, ring - out].map(|p| map.to_screen(p));
                        painter.line_segment(ends, stroke);
                        let r = (BUBBLE_RADIUS * map.camera.scale) as f32;
                        painter.circle_stroke(map.to_screen(ring), r, stroke);
                    }
                    let at = map.to_screen(center);
                    if picked {
                        for d in [egui::vec2(5.0, 0.0), egui::vec2(0.0, 5.0)] {
                            painter.line_segment([at - d, at + d], stroke);
                        }
                    }
                }
            }
            return;
        };
        let paper = hover.map(|p| map.to_world(p));
        let shape = self.drawing.view.detail_shape;
        match &draft.stage {
            Stage::Start => {
                if let Some(at) = paper
                    && let Some(i) = Self::view_under(views, at)
                    && shape == DetailShape::Circle
                {
                    let free = painter.ctx().input(|i| i.modifiers.alt);
                    let start = self.detail_snap(&views[i], at, zoom, free);
                    painter.circle_stroke(map.to_screen(views[i].to_paper(start)), 4.0, stroke);
                }
            }
            Stage::Size { parent, start } => {
                if let Some(view) = Self::draft_parent(views, *parent)
                    && let Some(p) = paper
                {
                    let a = Area::drawn(shape, view.to_paper(*start), p);
                    outline(shape, a.center, a.half, clear);
                }
            }
            Stage::Place { parent, area } => {
                if let Some(view) = Self::draft_parent(views, *parent) {
                    let c = view.to_paper(area.center);
                    let turned = view.turn.sides(area.half);
                    outline(area.shape, c, turned / view.scale, clear);
                    if let Some(p) = paper {
                        let scale = self.new_detail_scale(view);
                        let half = turned / scale;
                        let at = Self::detail_place(sheet, half, p);
                        outline(area.shape, at, half, accent.gamma_multiply(0.12));
                        painter.text(
                            map.to_screen(at - DVec2::new(0.0, half.y)) + egui::vec2(0.0, 4.0),
                            egui::Align2::CENTER_TOP,
                            format!(
                                "{} · {}",
                                Detail::name(&self.drawing.editor.doc.next_detail_label()),
                                scale_label(scale, self.imperial())
                            ),
                            egui::FontId::proportional(12.0),
                            accent,
                        );
                    }
                }
            }
        }
    }

    /// A detail's letter, shape and parent, in the Inspector. Returns true if it was typed in.
    /// (Another placement chosen for its callout to read is written once the rest is.)
    pub(crate) fn detail_label_row(&mut self, ui: &mut egui::Ui, view: &mut PlacedView) -> bool {
        let Some(d) = &mut view.detail else {
            return false;
        };
        let before = d.label.clone();
        let mut typed = false;
        theme::row(ui, "Letter", |ui| {
            typed = crate::theme::row_field(
                ui,
                egui::TextEdit::singleline(&mut d.label).desired_width(60.0),
            )
            .on_hover_text("The letter at its outline, and in its name")
            .changed();
        });
        // Its name follows, unless it was given another.
        if d.label != before && view.name == Detail::name(&before) {
            view.name = Detail::name(&d.label);
        }
        let on = d.parent.and_then(|p| self.drawing.editor.doc.view(p));
        theme::row(ui, "Shape", |ui| {
            if let Some(shape) = theme::segmented(
                ui,
                d.shape,
                &[
                    (DetailShape::Circle, "Circle"),
                    (DetailShape::Rectangle, "Rectangle"),
                ],
            ) && shape != d.shape
            {
                d.shape = shape;
                // A circle as wide as the rectangle is long.
                if shape == DetailShape::Circle {
                    view.frame.size = DVec2::splat(view.frame.size.max_element());
                }
            }
        });
        theme::row(ui, "Detail of", |ui| {
            ui.label(on.map_or("(deleted view)", |v| v.title()));
        });
        let imperial = self.imperial();
        theme::row(ui, "Callout", |ui| {
            let mut on = d.bubble.is_some();
            theme::checkbox(ui, &mut on, "Bubble")
                .on_hover_text("Its number over its sheet in a ring, in place of the letter");
            if on != d.bubble.is_some() {
                d.bubble = on.then_some(NEW_LEADER);
            }
        });
        // (Typed, a bubble that was dragged under another view can be brought back.)
        if let Some(leader) = &mut d.bubble {
            theme::row(ui, "Leader", |ui| {
                let (width, tip) = (ui.available_width(), "From the outline to the bubble");
                if crate::app::sheets_ui::paper_place(ui, width, leader, 0.0, imperial, tip) {
                    *leader = leader.clamp(0.0, BUBBLE_LEADER_MAX);
                    typed = true;
                }
            });
        }
        let doc = &self.drawing.editor.doc;
        typed |= mark_set_rows(ui, &mut d.set, doc.draft_style().scale, imperial);
        let free = "This sheet's, else the first";
        if let Some(at) = reads_row(ui, doc, view.id, d.set.port, free) {
            self.drawing.view.placement_chosen = Some((NamesView::Detail(view.id), at));
        }
        typed
    }
}
