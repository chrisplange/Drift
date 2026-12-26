//! A view on a sheet, entered: a double-click on a placed view shows the model canvas in the
//! view's frame, at the view's scale, with every tool, snap and key of the model, and the
//! rest of the sheet pale round it. Esc with nothing in hand, a double-click outside the
//! frame or Finish goes back to the sheet, with what was picked on it.
//!
//! While a view is entered the app is in the model (`CanvasView::sheet_preview` is false) for
//! everything but the canvas itself, which draws the page, then the model clipped to the
//! frame with the camera that puts each model point where the view shows it on the paper.
//! Nothing of it is in the document, and entering or leaving makes no undo step.

use drift_core::{Bounds, PlacedView, SheetId, ViewId};
use drift_edit::tools::ToolKind;
use drift_render::Camera;
use eframe::egui;
use glam::DVec2;

use crate::app::sheets_ui::LeftSheet;
use crate::{DriftApp, theme};

/// How long the document must have stood still before the pale page is drawn again from
/// it (seconds): a drag, a held arrow key or typing inside the view builds no page a frame.
const PAGE_PAUSE: f64 = 0.15;

/// How far the rest of the sheet goes towards the colour of its paper round an entered view.
const PALE: u8 = 165;

/// The view that is entered, and what to put back on leaving it.
#[derive(Clone, Debug)]
pub(crate) struct EnteredView {
    /// The sheet it is on. (Not the sheet shown: a new sheet made meanwhile is the current
    /// one.)
    pub sheet: SheetId,
    /// Which of the sheet's viewports it is, and the view that viewport must still show.
    pub index: usize,
    pub view: ViewId,
    /// How many times the sheet showed that view on entering: with one more or fewer, which
    /// of them `index` is can no longer be told.
    placements: usize,
    /// The sheet as it was left: what is picked again on going back.
    pub left: Option<LeftSheet>,
    /// The view the Views list had picked, which the model's Esc would otherwise let go of.
    picked_view: Option<ViewId>,
    /// The model's own camera, with the fit it was keeping and the fit last shown.
    model: (Camera, Option<Bounds>, Option<Bounds>),
    /// The last click was on the pale page and began a pair: a second there leaves.
    outside_click: bool,
    /// The document's revision as last seen, and when it was first seen so.
    page_seen: (u64, f64),
}

/// Where leaving a view ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// Whatever is shown now (a sheet was shown some other way meanwhile).
    Stay,
    /// The sheet the view is on, as it was.
    ToSheet,
    /// The model.
    ToModel,
}

impl DriftApp {
    /// The entered view as it is placed now, if it is still on its sheet.
    pub(crate) fn entered_placed(&self) -> Option<PlacedView> {
        let entered = self.drawing.view.entered_view.as_ref()?;
        let doc = &self.drawing.editor.doc;
        let port = doc.sheet(entered.sheet)?.viewports.get(entered.index)?;
        (port.view == entered.view)
            .then(|| doc.view(entered.view))
            .flatten()
            .map(|view| PlacedView::new(entered.view, view, port))
    }

    /// Whether what is painted on the canvas is painted for a dark one: the app's theme, but
    /// for a view on a sheet, which is the sheet's paper.
    pub(crate) fn canvas_is_dark(&self, ctx: &egui::Context) -> bool {
        if self.in_view() {
            self.paper_is_dark(ctx)
        } else {
            ctx.style_of(ctx.theme()).visuals.dark_mode
        }
    }

    /// Whether the grid and the origin axes show: the model's switches, or inside a view on
    /// a sheet, the ones for that.
    pub(crate) fn grid_and_axes(&self) -> (bool, bool) {
        if self.in_view() {
            (self.view_grid, self.view_axes)
        } else {
            (self.show_grid, self.show_axes)
        }
    }

    /// Whether a view on a sheet is entered.
    pub(crate) fn in_view(&self) -> bool {
        self.drawing.view.entered_view.is_some()
    }

    /// Whether the canvas shows a sheet's paper, as the sheet or round an entered view: what
    /// zooming then zooms.
    pub(crate) fn paper_shown(&self) -> bool {
        self.drawing.view.sheet_preview || self.in_view()
    }

    /// The sheet whose tab the canvas is on: the one shown, or the entered view's.
    pub(crate) fn shown_tab(&self) -> Option<SheetId> {
        if self.drawing.view.sheet_preview {
            self.current_sheet()
        } else {
            self.drawing.view.entered_view.as_ref().map(|e| e.sheet)
        }
    }

    /// The model point in the middle of what shows of the model: the middle of the entered
    /// view's frame, else of the canvas.
    pub(crate) fn view_middle(&self) -> DVec2 {
        self.entered_placed()
            .map_or(self.drawing.view.camera.center, |placed| placed.center)
    }

    /// Whether `response` was double-clicked on the model canvas. In a view clicks are
    /// counted in pairs, as on the sheet: the two that entered it and two more on the same
    /// spot are two double-clicks, where egui would call the third click a triple-click.
    pub(crate) fn canvas_double_clicked(&self, response: &egui::Response) -> bool {
        if self.in_view() {
            self.double_clicked(response)
        } else {
            response.double_clicked_by(egui::PointerButton::Primary)
        }
    }

    /// Enter the view in viewport `index` of sheet `sheet`, which is shown: the model canvas
    /// in its frame. No undo step.
    pub(crate) fn enter_view(&mut self, sheet: SheetId, index: usize) {
        let doc = &self.drawing.editor.doc;
        let Some(view) = doc
            .sheet(sheet)
            .and_then(|s| s.viewports.get(index))
            .map(|p| p.view)
            .filter(|v| doc.view(*v).is_some())
        else {
            return;
        };
        let placements = self.placements(sheet, view);
        let left = self.leave_sheet();
        let picked_view = self.drawing.picked_view;
        let v = &self.drawing.view;
        let model = (v.camera, v.fit_target, v.fitted);
        self.set_tool(ToolKind::Select);
        // Nothing is in hand in the model that the sheet did not show: each of these would
        // take an Esc, and a Delete right after entering must not remove unseen geometry.
        let ed = &mut self.drawing.editor;
        ed.pick(&Default::default());
        ed.selected_midpoints.clear();
        self.drawing.selected_constraint = None;
        self.drawing.selected_leader = None;
        self.drawing.why_held = None;
        self.drawing.adding_leader = None;
        self.drawing.picking_from = None;
        self.drawing.align_edge = None;
        self.drawing.picked_view = None;
        self.drawing.view.view_set = None;
        // (The model may change now: a page drawn from a block edit's finished drawing is
        // made again.)
        if self.drawing.finished_preview.take().is_some() {
            self.drawing.preview_cache = None;
        }
        let revision = self.drawing.editor.doc.revision();
        let v = &mut self.drawing.view;
        v.sheet_preview = false;
        v.entered_view = Some(EnteredView {
            sheet,
            index,
            view,
            placements,
            left,
            picked_view,
            model,
            outside_click: false,
            page_seen: (revision, 0.0),
        });
        v.fit_target = None;
        v.pointer = None;
        v.last_click = None;
        let rect = v.canvas_rect;
        let Some(placed) = self.entered_placed() else {
            return;
        };
        // (For the panels drawn before the canvas next frame.)
        self.drawing.view.camera =
            crate::sheet_notes::port_map(&self.paper_map(rect), &placed).camera;
        let mut status = format!(
            "In view {} · Esc or Finish goes back to the sheet",
            placed.title()
        );
        if placed
            .hidden_layers
            .contains(&self.drawing.editor.doc.current_layer())
        {
            status.push_str(
                " · this view hides the current layer: what is drawn on it shows only while \
                 inside",
            );
        }
        self.status_next = Some(status);
    }

    /// Leave the entered view for its sheet, with what was picked on it; the paper stays
    /// where it is looked at.
    pub(crate) fn leave_view(&mut self) {
        self.end_entered(End::ToSheet);
    }

    /// Leave the entered view, if one is: what was being done in it is finished or given
    /// up, the model's camera is its own again, and the canvas ends on `to`. Returns what
    /// was entered. No undo step.
    pub(crate) fn end_entered(&mut self, to: End) -> Option<EnteredView> {
        let entered = self.drawing.view.entered_view.take()?;
        // What is typed is kept; what is half done is given up.
        self.finish_text();
        self.finish_note_edit();
        self.drawing.dimension_edit = None;
        self.drawing.typing = None;
        self.abort_operation();
        // (A drag that is not the tool's, on a dimension's label, a note, a hatch's handle,
        // holds a step open: it goes back.)
        if self.drawing.editor.doc.in_transaction() {
            self.drawing.editor.doc.rollback();
            self.drawing.editor.sync();
        }
        self.drawing.label_drag = None;
        self.drawing.array_dim_drag = None;
        self.drawing.row_drag.clear();
        self.drawing.ext_drag = None;
        self.drawing.note_drag = None;
        self.drawing.mark_drag = None;
        self.drawing.leader_grip = None;
        self.drawing.hatch_drag = None;
        self.drawing.view.crop_drag = None;
        self.set_tool(ToolKind::Select);

        let v = &mut self.drawing.view;
        (v.camera, v.fit_target, v.fitted) = entered.model;
        v.pointer = None;
        v.last_click = None;
        // (The page is drawn from the model as it is now.)
        if self.drawing.finished_preview.take().is_some() {
            self.drawing.preview_cache = None;
        }
        if to == End::ToSheet {
            // (Not `show_sheet`: the paper stays where it is looked at.)
            self.drawing.view.active_sheet = Some(entered.sheet);
            self.drawing.view.sheet_preview = true;
            match &entered.left {
                Some(left) => self.restore_sheet_picks(left),
                None => {
                    self.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
                }
            }
            if self.drawing.picked_view.is_none() {
                self.drawing.picked_view = entered
                    .picked_view
                    .filter(|v| self.drawing.editor.doc.view(*v).is_some());
            }
        }
        Some(entered)
    }

    /// The entered view is left if it can no longer be shown: a sheet was shown some other
    /// way, or the sheet or the view has gone from it (an undo, a delete).
    pub(crate) fn check_entered(&mut self) {
        let Some(entered) = &self.drawing.view.entered_view else {
            return;
        };
        if self.drawing.view.sheet_preview {
            self.end_entered(End::Stay);
        } else if self.drawing.editor.doc.sheet(entered.sheet).is_none() {
            self.end_entered(End::ToModel);
            self.status_next = Some("The sheet is gone: back in the model".to_owned());
        } else {
            // (Following the view to another place among the sheet's views is not done: it
            // is left, and the status line says which of the two happened.)
            let now = self.placements(entered.sheet, entered.view);
            if self.entered_placed().is_none() || now != entered.placements {
                self.end_entered(End::ToSheet);
                self.status_next = Some(
                    if now == 0 {
                        "The view is no longer on the sheet"
                    } else {
                        "The sheet's views changed: back on the sheet"
                    }
                    .to_owned(),
                );
            }
        }
    }

    /// How many of a sheet's viewports show `view`.
    fn placements(&self, sheet: SheetId, view: ViewId) -> usize {
        self.drawing
            .editor
            .doc
            .sheet(sheet)
            .map_or(0, |s| s.viewports.iter().filter(|p| p.view == view).count())
    }

    /// Keep the entered view's sheet, and the sheet as it was left, after sheets moved
    /// between ids (`follow`).
    pub(crate) fn follow_entered(&mut self, follow: impl Fn(SheetId) -> SheetId) {
        if let Some(entered) = &mut self.drawing.view.entered_view {
            entered.sheet = follow(entered.sheet);
            if let Some(left) = &mut entered.left {
                left.sheet = follow(left.sheet);
            }
        }
    }

    /// The canvas with a view entered: the page, gone pale, and the model canvas in the view's
    /// frame. The wheel and the middle button move the paper, wherever the pointer is;
    /// inside the frame everything else is the model's; outside it a double-click leaves.
    pub(crate) fn entered_canvas(&mut self, ui: &mut egui::Ui) {
        let (rect, backdrop) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        // The model's own camera follows the canvas as the panels change it, as it does
        // while a sheet is shown. (A fit asked for meanwhile is this view's: see below.)
        let request = self.drawing.view.fit_target.take();
        self.swap_model_camera();
        self.set_canvas_rect(rect, ui.ctx().content_rect());
        self.swap_model_camera();
        let dark = ui.visuals().dark_mode;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, theme::desk(dark));
        let (Some(placed), Some(id)) = (
            self.entered_placed(),
            self.drawing.view.entered_view.as_ref().map(|e| e.sheet),
        ) else {
            return;
        };
        let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };

        // The frame takes the pointer where it was drawn last frame.
        let positive = |r: egui::Rect| {
            if r.is_positive() {
                r
            } else {
                egui::Rect::NOTHING
            }
        };
        let inner = ui.interact(
            positive(self.view_rect(rect, &placed).intersect(rect)),
            backdrop.id.with("entered"),
            egui::Sense::click_and_drag(),
        );
        // (The frame's id first: the canvas keys what it keeps on its response's id.)
        let both = inner.union(backdrop.clone());

        // Zooming and panning move the paper; a fit shows the view's frame, or what was
        // asked for of it (Zoom to Selection, the checker's Show).
        self.preview_wheel_pan(ui, &both, rect);
        let fit_frame = both.double_clicked_by(egui::PointerButton::Middle);
        if fit_frame {
            self.ease_zoom();
        }
        if fit_frame || request.is_some() {
            self.fit_in_view(rect, &placed, request.filter(|_| !fit_frame));
        }
        self.step_zoom(ui.ctx(), true);

        // From here the paper is where it is this frame: the frame on it, and the camera
        // that puts each model point where the view shows it.
        let frame = self.view_rect(rect, &placed);
        let clip = positive(frame.intersect(rect));
        let camera = crate::sheet_notes::port_map(&self.paper_map(rect), &placed).camera;
        self.drawing.view.fit_target = None;
        self.drawing.view.camera = camera;

        self.refresh_entered_page(ui, &painter, id, &sheet);
        // One paper inside the frame and round it: the canvas's own white (or dark, for dark
        // paper), which what it hides things with (a paper fill, the gap behind a dimension's
        // text) matches.
        let dark_paper = self.paper_is_dark(ui.ctx());
        let paper = theme::canvas(dark_paper);
        self.paint_page(&painter, rect, sheet.size(), paper);
        // The paper stays as it is, and what is on it goes pale: the view that is worked in is
        // what stands out, on the same page.
        let page = egui::Rect::from_two_pos(
            self.paper_to_preview(rect, DVec2::ZERO),
            self.paper_to_preview(rect, sheet.size()),
        );
        painter.rect_filled(page, 0.0, paper.gamma_multiply_u8(PALE));

        // The model canvas, clipped to the frame. A move, rotate or scale under way follows
        // the pointer over the whole canvas, and its confirming click lands anywhere.
        let response = if self.tool.is_modal() { &both } else { &inner };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(clip);
        // (Drawn as on paper: light in either theme, unless sheets are shown on dark paper.)
        if !dark_paper {
            *child.visuals_mut() = ui.ctx().style_of(egui::Theme::Light).visuals.clone();
        }
        self.canvas_body(&mut child, Some(&*ui), rect, response, true);

        painter.rect_stroke(
            frame,
            0.0,
            egui::Stroke::new(1.0, theme::accent(dark)),
            egui::StrokeKind::Outside,
        );
        if self.finish_chip(ui.ctx(), rect, &placed) {
            self.leave_view();
            return;
        }
        if self.tool.is_modal() {
            return;
        }
        // A press on the pale page ends the text being typed, as one on the canvas does.
        if backdrop.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary))
        {
            self.finish_text();
        }
        // Two clicks on the pale page leave; one does nothing, and nor does one that
        // follows a click in the frame.
        if backdrop.clicked_by(egui::PointerButton::Primary) {
            let second = self.double_clicked(&backdrop)
                && self
                    .drawing
                    .view
                    .entered_view
                    .as_ref()
                    .is_some_and(|e| e.outside_click);
            if second {
                if self.tool.is_busy() {
                    self.status_next =
                        Some("Finish or cancel what the tool is doing first".to_owned());
                } else {
                    self.leave_view();
                }
            }
            let first = !self.drawing.view.paired_double;
            if let Some(entered) = &mut self.drawing.view.entered_view {
                entered.outside_click = first;
            }
        } else if inner.clicked_by(egui::PointerButton::Primary)
            && let Some(entered) = &mut self.drawing.view.entered_view
        {
            entered.outside_click = false;
        }
    }

    /// Exchange the canvas's camera and fits with the model's own, kept while a view is
    /// entered.
    fn swap_model_camera(&mut self) {
        let view = &mut self.drawing.view;
        if let Some(entered) = &mut view.entered_view {
            std::mem::swap(&mut view.camera, &mut entered.model.0);
            std::mem::swap(&mut view.fit_target, &mut entered.model.1);
            std::mem::swap(&mut view.fitted, &mut entered.model.2);
        }
    }

    /// Zoom the paper so the entered view's frame fits the canvas; with `world`, that part
    /// of the model as far as it is in the frame (the frame again if none of it is, or if
    /// it is the whole model).
    fn fit_in_view(&mut self, rect: egui::Rect, placed: &PlacedView, world: Option<Bounds>) {
        let frame = placed.frame.bounds();
        let part = world
            .filter(|b| !b.is_empty() && *b != self.fit_bounds())
            .map(|b| {
                let (a, b) = (placed.to_paper(b.min), placed.to_paper(b.max));
                let (min, max) = (a.min(b), a.max(b));
                Bounds {
                    min: min.max(frame.min),
                    max: max.min(frame.max),
                }
            })
            // (A level or upright line has no size one way: it is fitted by the other.)
            .filter(|b| b.min.x <= b.max.x && b.min.y <= b.max.y && b.min != b.max);
        let shown = part.unwrap_or(frame);
        let size = shown.size();
        let across = |room: f32, size: f64| (size > 0.0).then(|| (room - 48.0) / size as f32);
        let fit = match (across(rect.width(), size.x), across(rect.height(), size.y)) {
            (Some(w), Some(h)) => w.min(h),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => return,
        };
        let preview = &mut self.drawing.view.preview;
        preview.zoom = fit.clamp(0.05, 200.0);
        preview.center = (shown.min + shown.max) * 0.5;
    }

    /// The pale page is built again from the document once it has stood still for a
    /// moment with no button down, so the sheet's other views show what was drawn.
    fn refresh_entered_page(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        id: SheetId,
        sheet: &drift_core::Sheet,
    ) {
        let revision = self.drawing.editor.doc.revision();
        let built = match &self.drawing.preview_cache {
            Some((r, s, _)) if *s == id => Some(*r),
            _ => None,
        };
        if built == Some(revision) {
            return;
        }
        let (now, down) = ui.input(|i| (i.time, i.pointer.any_down()));
        let Some(entered) = &mut self.drawing.view.entered_view else {
            return;
        };
        if entered.page_seen.0 != revision {
            entered.page_seen = (revision, now);
        }
        let waited = now - entered.page_seen.1;
        if built.is_none() || (waited >= PAGE_PAUSE && !down) {
            self.refresh_preview_cache(painter, id, sheet);
        } else {
            let wait = (PAGE_PAUSE - waited).max(0.016);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
    }

    /// The chip at the top of the canvas that names the entered view and leaves it. Returns
    /// true when Finish was clicked.
    fn finish_chip(&self, ctx: &egui::Context, rect: egui::Rect, placed: &PlacedView) -> bool {
        let dark = ctx.global_style().visuals.dark_mode;
        let name = format!(
            "{} · {}",
            placed.title(),
            drift_core::sheets::scale_label(placed.scale, self.imperial())
        );
        let mut finish = false;
        egui::Area::new(egui::Id::new("entered_view_chip"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(rect.center_top() + egui::vec2(0.0, 10.0))
            .constrain_to(rect)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::neutrals(dark).raised)
                    .stroke(egui::Stroke::new(1.0, theme::accent(dark)))
                    .corner_radius(theme::radius::MENU)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(name);
                            finish = ui
                                .button("Finish")
                                .on_hover_text("Back to the sheet (Esc)")
                                .clicked();
                        });
                    });
            });
        finish
    }
}
