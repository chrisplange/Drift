//! Export PNG's preview: the picture as it will be made, to zoom into and move about.
//!
//! Zoomed in, only the part looked at is drawn, but on the exported picture's own pixels
//! ([`raster::preview_part`]): at 100% each of them is one of the screen's, with the grain,
//! washes and line widths the file has. It is never drawn finer than that: past 100% its
//! pixels only grow.

use drift_draft::page::Drawing;

use crate::agent::raster::{self, Ground, LineWeights, Lines, PngSize, Preview};
use crate::agent::sketch::SketchStyle;
use crate::zoom_ease::{Ease, Place as View};
use crate::*;

/// How far in it goes: this many screen pixels to each of the picture's.
const CLOSEST: f64 = 8.0;
/// The part looked at is drawn again once it has been still this long (s).
const REST: f64 = 0.1;
/// Points left round the picture.
const EDGE: f64 = 8.0;
/// The row under the picture.
const ROW: f32 = 28.0;

/// The Export PNG dialog's pages (at 1 : 1, annotations for 1 : `n`): everything that
/// prints and the selection, each `None` when there's nothing; and which it exports.
pub(crate) struct PngPrompt {
    pub whole: Option<Drawing>,
    pub selection: Option<Drawing>,
    pub n: f64,
    /// The selection's own scale, where it isn't the drawing's: 1 for views picked on a
    /// sheet, which are on its paper.
    pub selection_n: f64,
    /// The selection is the views picked on a sheet.
    pub views: bool,
    pub whole_drawing: bool,
    pub preview: PngPreview,
}

/// What the picture is drawn like: on what, how by hand, and its pixels per paper mm (as
/// planned, for one of an `exact` width or height: it is known once what is drawn is measured).
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PngLook {
    pub ground: Ground,
    pub sketch: Option<SketchStyle>,
    pub weights: LineWeights,
    pub pen_k: f64,
    pub exact: Option<PngSize>,
}

impl PngLook {
    /// How its lines are drawn.
    fn lines(&self) -> Lines {
        Lines {
            sketch: self.sketch,
            weights: self.weights,
        }
    }
}

/// The picture as it is looked at.
#[derive(Default)]
pub(crate) struct PngPreview {
    /// All of it, as big as fits.
    all: Option<Shown>,
    /// How big what is drawn is (paper mm), once measured.
    drawn: Option<DVec2>,
    /// The part looked at, when it isn't all shown.
    part: Option<Shown>,
    /// Where it is looked at; all of it when `None`.
    view: Option<View>,
    /// When that last changed (s).
    moved: f64,
    /// A zoom on its way, and what `view` is when it is there.
    going: Option<(Ease, Option<View>)>,
    /// How often a part has been drawn.
    #[cfg(test)]
    pub parts_drawn: usize,
}

/// Where the picture is looked at: the paper point in the middle (mm, as [`Preview::at`])
/// and points per paper mm.
impl View {
    fn on_screen(&self, rect: egui::Rect, p: DVec2) -> egui::Pos2 {
        let q = (p - self.center) * self.scale;
        rect.center() + egui::vec2(q.x as f32, q.y as f32)
    }

    fn on_paper(&self, rect: egui::Rect, p: egui::Pos2) -> DVec2 {
        self.center + points(p - rect.center()) / self.scale
    }

    /// At another scale, with what is `at` a place on screen staying there.
    fn zoomed(&self, rect: egui::Rect, at: egui::Pos2, scale: f64) -> Self {
        let under = self.on_paper(rect, at);
        let center = under + (self.center - under) * self.scale / scale;
        Self { center, scale }
    }
}

fn points(v: egui::Vec2) -> DVec2 {
    DVec2::new(v.x.into(), v.y.into())
}

/// A drawn picture, or part of one, and what it was drawn as.
struct Shown {
    whole_drawing: bool,
    look: PngLook,
    texture: egui::TextureHandle,
    /// Where it is on paper (mm).
    lo: DVec2,
    hi: DVec2,
    /// What it was to show, for a part: more than it is, past the page's edges.
    area: [DVec2; 2],
    /// Its pixels show as squares.
    squares: bool,
}

impl Shown {
    fn new(ui: &egui::Ui, whole_drawing: bool, look: PngLook, p: &Preview, squares: bool) -> Self {
        let image = egui::ColorImage::from_rgba_premultiplied(
            [p.pixmap.width() as usize, p.pixmap.height() as usize],
            p.pixmap.data(),
        );
        let options = if squares {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };
        Self {
            whole_drawing,
            look,
            texture: ui.ctx().load_texture("png_preview", image, options),
            lo: p.at,
            hi: p.at + p.size(),
            area: [p.at, p.at + p.size()],
            squares,
        }
    }

    /// Whether it must be drawn again now to be `look`: finer or coarser can wait, unless it
    /// is finer than the exported picture's own `finest`.
    fn differs(&self, look: &PngLook, finest: f64) -> bool {
        (self.look.ground, self.look.sketch, self.look.weights)
            != (look.ground, look.sketch, look.weights)
            || self.look.pen_k > finest
    }

    /// Whether it has all there is of the picture from `lo` to `hi`.
    fn covers(&self, [lo, hi]: [DVec2; 2]) -> bool {
        let near = DVec2::splat(1.0 / self.look.pen_k);
        (self.area[0] - near).cmple(lo).all() && (self.area[1] + near).cmpge(hi).all()
    }

    /// Paint it; where it went.
    fn paint(&self, painter: &egui::Painter, view: &View, rect: egui::Rect) -> egui::Rect {
        let ppp = painter.pixels_per_point();
        let corner = |p| view.on_screen(rect, p);
        let mut at = egui::Rect::from_min_max(corner(self.lo), corner(self.hi));
        let own = self.texture.size_vec2() / ppp;
        if (at.size() - own).abs().max_elem() * ppp < 0.5 {
            // Pixel for pixel: on the screen's own.
            let min = (at.min.to_vec2() * ppp).round() / ppp;
            at = egui::Rect::from_min_size(min.to_pos2(), own);
        }
        painter.image(
            self.texture.id(),
            at,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        at
    }
}

impl PngPrompt {
    /// The page it exports, and the scale it is for.
    pub fn page(&self) -> (Option<&Drawing>, f64) {
        if self.whole_drawing {
            (self.whole.as_ref(), self.n)
        } else {
            (self.selection.as_ref(), self.selection_n)
        }
    }

    /// The picture as it will be made, `height` tall with the row under it: all of it, or
    /// the part zoomed in to.
    pub fn show_preview(
        &mut self,
        ui: &mut egui::Ui,
        height: f32,
        mut look: PngLook,
        animate: bool,
        wheel: &mut app::view::Wheel,
    ) {
        let whole_drawing = self.whole_drawing;
        let (page, n) = if whole_drawing {
            (self.whole.as_ref(), self.n)
        } else {
            (self.selection.as_ref(), self.selection_n)
        };
        let preview = &mut self.preview;
        if (preview.all.as_ref()).is_some_and(|a| a.whole_drawing != whole_drawing) {
            *preview = PngPreview::default();
        }
        // (The row under it and the gap between them are of its height too.)
        let size = egui::vec2(
            ui.available_width(),
            height - ROW - ui.spacing().item_spacing.y,
        );
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Image, ui.is_enabled(), "Preview")
        });
        if let Some(page) = page {
            let of = (page, n, whole_drawing);
            preview.draw_all(ui, rect, &response, of, look);
            look.pen_k = preview.pen_k(&look);
            preview.moved_by(ui, rect, &response, (look.pen_k, animate), wheel);
            preview.draw_part(ui, rect, &response, of, look);
        }
        preview.paint(ui, rect, look.ground);
        if response.has_focus() {
            let stroke = ui.visuals().selection.stroke;
            ui.painter()
                .rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
        }
        if preview.all.is_some() {
            preview.row(ui, rect, (look.pen_k, animate));
        }
    }
}

impl PngPreview {
    /// Forget the pictures drawn: the page they were of was made again. Where it is looked
    /// at stays.
    pub fn forget(&mut self) {
        (self.all, self.part, self.drawn) = (None, None, None);
    }

    /// Whether something else is held down, a slider: the picture is drawn more coarsely, so
    /// it keeps up. (A press that changes nothing leaves the sharp one up.)
    fn held(ui: &egui::Ui, response: &egui::Response) -> bool {
        ui.input(|i| i.pointer.any_down()) && !response.is_pointer_button_down_on()
    }

    /// Pixels drawn to the point.
    fn sharpness(ui: &egui::Ui, held: bool) -> f64 {
        if held {
            1.0
        } else {
            f64::from(ui.pixels_per_point().max(2.0))
        }
    }

    /// Pixels per paper mm of the picture that is exported.
    fn pen_k(&self, look: &PngLook) -> f64 {
        let measured =
            (look.exact.zip(self.drawn)).and_then(|(size, drawn)| raster::exact_pen_k(size, drawn));
        measured.unwrap_or(look.pen_k)
    }

    /// Draw all of the picture again if its look has changed.
    fn draw_all(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
        (page, n, whole_drawing): (&Drawing, f64, bool),
        look: PngLook,
    ) {
        let held = Self::held(ui, response);
        // (Zoomed in, it is only what is round the part looked at.)
        if held && self.view.is_some() && self.all.is_some() {
            return;
        }
        // (No bigger than the largest picture the screen's card takes: a big window on a
        // big screen asks for more.)
        let side = ui.input(|i| i.max_texture_side) as f64 - 2.0;
        let most = (points(rect.size()) * Self::sharpness(ui, held)).min(DVec2::splat(side));
        let fitting = raster::fitting(page, n, most, look.sketch);
        let finest = self.pen_k(&look);
        let stale = self.all.as_ref().is_none_or(|a| {
            a.differs(&look, finest) || (!held && a.look.pen_k != fitting.min(finest))
        });
        if stale {
            let white_ink = look.ground == Ground::WhiteInk;
            let draw = |pen_k| raster::preview(page, n, pen_k, white_ink, look.lines()).ok();
            let mut p = None;
            if look.exact.is_some() {
                // (Always measured as big as fits, whatever size is asked for: so a size
                // doesn't change what it is worked out from.)
                p = draw(fitting);
                self.drawn = p.as_ref().map(Preview::drawn);
            }
            let pen_k = fitting.min(self.pen_k(&look));
            if p.as_ref().is_none_or(|p| p.pen_k != pen_k) {
                p = draw(pen_k);
            }
            let look = PngLook { pen_k, ..look };
            self.all = p.map(|p| Shown::new(ui, whole_drawing, look, &p, false));
            if held {
                ui.ctx().request_repaint();
            }
        }
    }

    /// All of the picture, as big as fits.
    fn fitted(&self, rect: egui::Rect) -> Option<View> {
        let all = self.all.as_ref()?;
        let room = points(rect.size()) - DVec2::splat(2.0 * EDGE);
        Some(View {
            center: (all.lo + all.hi) / 2.0,
            scale: (room / (all.hi - all.lo)).min_element(),
        })
    }

    /// Points per paper mm at 100%: a pixel of the picture to each of the screen's.
    fn actual(ui: &egui::Ui, pen_k: f64) -> f64 {
        pen_k / f64::from(ui.pixels_per_point())
    }

    /// `view` as near as goes: no further in than [`CLOSEST`], no further out than all of it
    /// (or 100%), and never past its edges. `None` for all of it.
    fn within(&self, ui: &egui::Ui, rect: egui::Rect, pen_k: f64, view: View) -> Option<View> {
        let (fit, all) = (self.fitted(rect)?, self.all.as_ref()?);
        let actual = Self::actual(ui, pen_k);
        let least = fit.scale.min(actual);
        let scale = view.scale.clamp(least, (actual * CLOSEST).max(fit.scale));
        let half = (points(rect.size()) / 2.0 - DVec2::splat(EDGE)) / scale;
        let (lo, hi) = (all.lo + half, all.hi - half);
        let along = |at: f64, lo: f64, hi: f64| {
            if lo < hi {
                at.clamp(lo, hi)
            } else {
                (lo + hi) / 2.0
            }
        };
        let center = DVec2::new(
            along(view.center.x, lo.x, hi.x),
            along(view.center.y, lo.y, hi.y),
        );
        let fits = (scale / fit.scale - 1.0).abs() < 1e-6;
        (!fits).then_some(View { center, scale })
    }

    /// Go to `to` (all of it for `None`), easing there if it is to `animate`.
    fn go(&mut self, ui: &egui::Ui, rect: egui::Rect, to: Option<View>, animate: bool) {
        let fit = self.fitted(rect);
        let (Some(from), Some(end)) = (self.view.or(fit), to.or(fit)) else {
            return;
        };
        if animate {
            let now = ui.input(|i| i.time);
            self.going = Some((Ease::new(from, end, now), to));
        } else {
            (self.view, self.going) = (to, None);
            self.moved = f64::NEG_INFINITY;
        }
        ui.ctx().request_repaint();
    }

    /// Carry on with a zoom on its way.
    fn step(&mut self, ui: &egui::Ui) {
        let Some((ease, to)) = self.going else {
            return;
        };
        if let Some(view) = ease.at(ui.input(|i| i.time)) {
            self.view = Some(view);
            ui.ctx().request_repaint();
        } else {
            (self.view, self.going) = (to, None);
            self.moved = f64::NEG_INFINITY;
        }
    }

    /// Where a click `at` a place on screen goes, and whether that is nearer: back to all of
    /// it, or in from there. `None` when it is as near as it goes already.
    fn click(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        pen_k: f64,
        at: egui::Pos2,
    ) -> Option<(Option<View>, bool)> {
        let fit = self.fitted(rect)?;
        if let Some(from) = self.going.map_or(self.view, |(_, to)| to) {
            // (A small picture at 100% is smaller than one that fits.)
            return Some((None, from.scale < fit.scale));
        }
        // (A picture shown nearly as big as it is, or bigger, goes in further.)
        let actual = Self::actual(ui, pen_k);
        let scale = if actual > 1.5 * fit.scale {
            actual
        } else {
            2.0 * fit.scale
        };
        let from = self.view.unwrap_or(fit);
        let to = self.within(ui, rect, pen_k, from.zoomed(rect, at, scale))?;
        Some((Some(to), true))
    }

    /// A click goes in to 100% where it is, or back out to all of it. Zoom at the pointer and
    /// move it as the canvas does (the wheel, two fingers), and with a drag, the arrow keys,
    /// + and −; Space and Enter click in the middle.
    fn moved_by(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
        (pen_k, animate): (f64, bool),
        wheel: &mut app::view::Wheel,
    ) {
        self.step(ui);
        let Some(mut view) = self.view.or(self.fitted(rect)) else {
            return;
        };
        let (mut pan, mut factor, mut at) = (egui::Vec2::ZERO, 1.0, rect.center());
        if let Some(p) = response.hover_pos() {
            (pan, factor) = wheel.read(ui);
            at = p;
        }
        if response.dragged() {
            pan += response.drag_delta();
        }
        if response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            ui.input(|i| {
                let times = |key| i.num_presses(key) as f32;
                pan.x += 40.0 * (times(egui::Key::ArrowLeft) - times(egui::Key::ArrowRight));
                pan.y += 40.0 * (times(egui::Key::ArrowUp) - times(egui::Key::ArrowDown));
                let nearer = times(egui::Key::Plus) + times(egui::Key::Equals);
                factor *= 1.25_f64.powf(f64::from(nearer - times(egui::Key::Minus)));
            });
        }
        if response.clicked() {
            response.request_focus();
            let at = response.interact_pointer_pos().unwrap_or(rect.center());
            if let Some((to, _)) = self.click(ui, rect, pen_k, at) {
                self.go(ui, rect, to, animate);
            }
        } else {
            let moved = pan != egui::Vec2::ZERO || factor != 1.0;
            if moved {
                // (It takes over from a zoom on its way.)
                self.going = None;
                view.center -= points(pan) / view.scale;
                view = view.zoomed(rect, at, view.scale * factor);
            }
            // (Even when still: the picture's size, and so how far in it goes, may have
            // changed.)
            if self.going.is_none() && (moved || self.view.is_some()) {
                let view = self.within(ui, rect, pen_k, view);
                if view != self.view {
                    self.view = view;
                    self.moved = ui.input(|i| i.time);
                }
            }
        }
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.hovered() {
            match self.click(ui, rect, pen_k, at) {
                Some((_, true)) => ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn),
                Some((_, false)) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
                None => {}
            }
        }
    }

    /// Draw the part looked at again if its look has changed, or it has come to rest
    /// somewhere else.
    fn draw_part(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
        (page, n, whole_drawing): (&Drawing, f64, bool),
        look: PngLook,
    ) {
        let Some(view) = self.view else {
            self.part = None;
            return;
        };
        if self.going.is_some() {
            // On the way, what there is will do: it is drawn when it gets there.
            self.part.take_if(|p| p.differs(&look, look.pen_k));
            return;
        }
        let held = Self::held(ui, response);
        let pen_k = (view.scale * Self::sharpness(ui, held)).min(look.pen_k);
        let ppp = f64::from(ui.pixels_per_point());
        let squares = view.scale * ppp >= 2.0 * pen_k;
        // (No bigger than a texture can be.)
        let most = ui.input(|i| i.max_texture_side) as f64 / 2.0 - 1.0;
        let around = |more: f64| {
            let half = points(rect.size()) / 2.0 / view.scale * more;
            let half = half.min(DVec2::splat(most / pen_k));
            [view.center - half, view.center + half]
        };
        let still = ui.input(|i| i.time) - self.moved;
        let stale = self.part.as_ref().is_none_or(|p| {
            let elsewhere = p.look.pen_k != pen_k || p.squares != squares || !p.covers(around(1.0));
            if elsewhere && !held && still < REST {
                let wait = std::time::Duration::from_secs_f64(REST - still);
                ui.ctx().request_repaint_after(wait);
            }
            p.differs(&look, look.pen_k) || (elsewhere && !held && still >= REST)
        });
        if !stale {
            return;
        }
        // Some more all round, to move into.
        let area = around(1.5);
        #[cfg(test)]
        {
            self.parts_drawn += 1;
        }
        let white_ink = look.ground == Ground::WhiteInk;
        self.part = raster::preview_part(page, n, pen_k, area, white_ink, look.lines()).map(|p| {
            let look = PngLook { pen_k, ..look };
            Shown {
                area,
                ..Shown::new(ui, whole_drawing, look, &p, squares)
            }
        });
    }

    fn paint(&self, ui: &egui::Ui, rect: egui::Rect, ground: Ground) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        // Clear shows as a check: light, or dark under white ink.
        let (back, check) = match ground {
            Ground::WhiteInk => (egui::Color32::from_gray(38), egui::Color32::from_gray(48)),
            _ => (egui::Color32::WHITE, egui::Color32::from_gray(238)),
        };
        painter.rect_filled(rect, 4.0, back);
        if ground != Ground::White {
            let cell = 8.0;
            let (nx, ny) = ((rect.width() / cell) as i32, (rect.height() / cell) as i32);
            for (i, j) in (0..=ny).flat_map(|j| (0..=nx).map(move |i| (i, j))) {
                if (i + j) % 2 == 0 {
                    let at = rect.min + egui::vec2(i as f32, j as f32) * cell;
                    painter.rect_filled(
                        egui::Rect::from_min_size(at, egui::Vec2::splat(cell)),
                        0.0,
                        check,
                    );
                }
            }
        }
        let (Some(all), Some(fit)) = (&self.all, self.fitted(rect)) else {
            return;
        };
        let view = self.view.unwrap_or(fit);
        let Some(part) = &self.part else {
            all.paint(&painter, &view, rect);
            return;
        };
        // Round the part, until it is drawn there too, what there is of all of it. (Not
        // under it: they are clear.)
        let at = part.paint(&painter, &view, rect);
        let within = at.intersect(rect);
        let (l, r, t, b) = (rect.min.x, rect.max.x, rect.min.y, rect.max.y);
        let round = if within.is_positive() {
            [
                [l, t, r, within.min.y],
                [l, within.max.y, r, b],
                [l, within.min.y, within.min.x, within.max.y],
                [within.max.x, within.min.y, r, within.max.y],
            ]
        } else {
            [[l, t, r, b], [0.0; 4], [0.0; 4], [0.0; 4]]
        };
        for [x0, y0, x1, y1] in round {
            let strip = egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
            if strip.is_positive() {
                let painter = painter.with_clip_rect(strip.intersect(painter.clip_rect()));
                all.paint(&painter, &view, rect);
            }
        }
    }

    /// Where it is looked at (the paper point in the middle and points per paper mm), and how
    /// fine the part shown is drawn; `None` when it is all shown.
    #[cfg(test)]
    pub fn looked_at(&self) -> Option<(DVec2, f64, Option<f64>)> {
        let part = self.part.as_ref().map(|p| p.look.pen_k);
        self.view.map(|v| (v.center, v.scale, part))
    }

    /// The line weights all of the picture is shown with.
    #[cfg(test)]
    pub fn weights_shown(&self) -> Option<LineWeights> {
        self.all.as_ref().map(|a| a.look.weights)
    }

    /// Under the picture: Fit and 100%, and how big it is shown.
    fn row(&mut self, ui: &mut egui::Ui, rect: egui::Rect, (pen_k, animate): (f64, bool)) {
        ui.horizontal(|ui| {
            ui.set_height(ROW - ui.spacing().item_spacing.y);
            let fit = egui::Button::new("Fit");
            if ui.add_enabled(self.view.is_some(), fit).clicked() {
                self.go(ui, rect, None, animate);
            }
            let hint = "The picture's own pixels, one to each of the screen's";
            if ui.button("100%").on_hover_text(hint).clicked()
                && let Some(view) = self.view.or(self.fitted(rect))
            {
                let scale = Self::actual(ui, pen_k);
                let to = self.within(ui, rect, pen_k, View { scale, ..view });
                self.go(ui, rect, to, animate);
            }
            if let Some(percent) = self.percent(ui, rect, pen_k) {
                let how = match self.click(ui, rect, pen_k, rect.center()) {
                    Some((_, true)) => "  ·  click or scroll to zoom in",
                    Some((_, false)) => "  ·  click to zoom out, drag to move",
                    None => "",
                };
                let text = format!("{percent:.0}%{how}");
                ui.label(egui::RichText::new(text).small().weak());
            }
        });
    }

    /// How big it is shown: screen pixels to each hundred of the picture's.
    fn percent(&self, ui: &egui::Ui, rect: egui::Rect, pen_k: f64) -> Option<f64> {
        let view = self.view.or(self.fitted(rect))?;
        Some(100.0 * view.scale / Self::actual(ui, pen_k))
    }
}
