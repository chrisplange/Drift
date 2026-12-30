//! Several drawings open at once, as tabs (#766). One is in front: `DriftApp::drawing`, which
//! every tool, panel and command works on. The others wait in `DriftApp::parked`, whole (their
//! undo history, picks, camera and caches), in the order of their tabs. Bringing one to the
//! front swaps it with the one that was there. A big one left behind for a minute lets go of
//! its big caches ([`Drawing::rest`]) and makes them again when it comes back.

use crate::*;

/// The strip's height, and the widest and narrowest a tab gets.
pub(crate) const STRIP: f32 = 30.0;
const WIDEST: f32 = 220.0;
const NARROWEST: f32 = 72.0;
/// The + button's width, and the room a tab keeps for its ×.
const BUTTON: f32 = 28.0;
const CLOSE: f32 = 18.0;
/// The room the dot for unsaved changes takes before a tab's name.
const DOT: f32 = 12.0;

/// How long a drawing is behind before it lets go of its big caches, in seconds, and
/// how many entities it takes for that to be worth it: about 1 kB each. (In tests a few do.)
pub(crate) const REST_AFTER: f64 = 60.0;
const RESTS_FROM: usize = if cfg!(test) { 4 } else { 10_000 };

/// A tab as the strip draws it.
struct Tab {
    id: u64,
    name: String,
    dirty: bool,
    path: Option<String>,
}

impl Drawing {
    /// Let go of what is big and quickly made again, while it waits in a tab behind: on a
    /// drawing of 70,000 curves, over half of what it holds. The drawing itself, its undo
    /// history, picks and camera stay.
    fn rest(&mut self) {
        if !self.editor.rest() {
            return;
        }
        self.rested = true;
        self.sketch_items = Default::default();
        self.fill_meshes = Default::default();
        self.glyph_cache = Default::default();
        self.preview_cache = None;
        self.trace_cache = None;
        self.finished_preview = None;
        self.combine_memo.rest();
        self.distribute.rest();
    }

    /// More fonts have become available: have all that is kept of what was drawn made again.
    /// (The drawing is the same, so nothing else says that it is out of date.)
    pub(crate) fn fonts_arrived(&mut self) {
        self.editor.fonts_arrived();
        self.sketch_items = Default::default();
        self.preview_cache = None;
        self.trace_cache = None;
        self.finished_preview = None;
    }
}

impl DriftApp {
    /// How many drawings are open.
    pub(crate) fn drawing_count(&self) -> usize {
        self.parked.len() + 1
    }

    /// The drawing at `index` among the tabs.
    pub(crate) fn tab(&self, index: usize) -> Option<&Drawing> {
        match index.cmp(&self.front) {
            std::cmp::Ordering::Less => self.parked.get(index),
            std::cmp::Ordering::Equal => Some(&self.drawing),
            std::cmp::Ordering::Greater => self.parked.get(index - 1),
        }
    }

    /// Where the drawing with `id` is among the tabs.
    pub(crate) fn tab_of(&self, id: u64) -> Option<usize> {
        (0..self.drawing_count()).find(|i| self.tab(*i).is_some_and(|d| d.id == id))
    }

    /// The open drawing with `id`, in front or not.
    pub(crate) fn drawing_mut(&mut self, id: u64) -> Option<&mut Drawing> {
        if self.drawing.id == id {
            Some(&mut self.drawing)
        } else {
            self.parked.iter_mut().find(|d| d.id == id)
        }
    }

    /// The tab of the drawing whose file is `path`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn tab_with_file(&self, path: &std::path::Path) -> Option<usize> {
        (0..self.drawing_count()).find(|i| {
            self.tab(*i)
                .and_then(|d| d.file.path.as_deref())
                .is_some_and(|p| app::session::same_file(p, path))
        })
    }

    /// The first drawing closing the window still has to ask about.
    pub(crate) fn first_unsaved(&self) -> Option<usize> {
        (0..self.drawing_count()).find(|i| self.tab(*i).is_some_and(Drawing::unanswered))
    }

    /// The drawing in front is about to give up its place (to another one, or for good): what
    /// is half done in it is called off, as Esc would, so nothing of a gesture is left to
    /// finish in a drawing it wasn't begun in.
    pub(crate) fn leave_drawing(&mut self) {
        // (Only what is under way: a tool at rest has nothing to call off, and cancelling
        // Select would let go of what is picked, which stays with its drawing.)
        self.abort_operation();
        self.tool = ToolKind::Select.create();
        self.pie = None;
        self.select_pie = None;
        self.snap_pie = None;
        let drawing = &mut self.drawing;
        drawing.typing = None;
        drawing.view.keynote_tool = None;
        drawing.guide_sources.clear();
        drawing.editor.highlight.clear();
        drawing.editor.pick_cycle.reset();
        drawing.editor.hovered = None;
        drawing.editor.forget_chain_hover();
        drawing.editor.reach = None;
        drawing.editor.hovered_fill = None;
        drawing.view.pointer = None;
        drawing.view.pan_anchor = None;
    }

    /// Another drawing has just taken the front from `was`. It gets what is the app's and
    /// only kept with the drawing in front: the tool preferences, and where the canvas is
    /// (the docks and the start panel read that before the canvas draws again).
    pub(crate) fn enter_drawing(&mut self, was: &Drawing) {
        self.drawing.editor.prefs = was.editor.prefs.clone();
        self.drawing.view.canvas_rect = was.view.canvas_rect;
        self.drawing.behind_since = None;
        if std::mem::take(&mut self.drawing.rested) {
            self.drawing.editor.wake();
        }
    }

    /// Once a frame: big drawings that have been behind for [`REST_AFTER`] let go of their
    /// big caches. Until then a switch back finds everything as it was, so going to
    /// and fro between two drawings costs nothing. Returns how long until the next is due.
    pub(crate) fn rest_drawings_behind(&mut self, now: f64) -> Option<f64> {
        let mut next: Option<f64> = None;
        for drawing in &mut self.parked {
            let since = *drawing.behind_since.get_or_insert(now);
            if drawing.rested || drawing.editor.doc.len() < RESTS_FROM {
                continue;
            }
            let left = since + REST_AFTER - now;
            if left <= 0.0 {
                drawing.rest();
            } else {
                next = Some(next.map_or(left, |n| n.min(left)));
            }
        }
        next
    }

    /// Bring the drawing at `index` among the tabs to the front.
    pub(crate) fn show_drawing(&mut self, index: usize) {
        if index == self.front || index >= self.drawing_count() {
            return;
        }
        self.leave_drawing();
        let from = if index < self.front { index } else { index - 1 };
        let next = self.parked.remove(from);
        let was = std::mem::replace(&mut self.drawing, next);
        self.enter_drawing(&was);
        // (Among the parked, which leave out the one now in front.)
        let back = if self.front < index {
            self.front
        } else {
            self.front - 1
        };
        self.parked.insert(back, was);
        self.front = index;
    }

    /// Put `drawing` in front, in a new tab after the others. (The caller has left the
    /// drawing that was in front: [`Self::leave_drawing`].)
    pub(crate) fn add_drawing(&mut self, drawing: Drawing) {
        let was = std::mem::replace(&mut self.drawing, drawing);
        self.enter_drawing(&was);
        self.parked.insert(self.front, was);
        self.front = self.parked.len();
    }

    /// Close the drawing with `id` (asked about already, if it had unsaved changes). The
    /// one after it comes to the front, or the one before; the last drawing leaves a new,
    /// empty one.
    pub(crate) fn close_drawing(&mut self, id: u64) {
        let Some(index) = self.tab_of(id) else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(drawing) = self.drawing_mut(id) {
            drawing.leave_blender();
        }
        if self.parked.is_empty() {
            self.show_start = !cfg!(test);
            let doc = self.new_document();
            self.replace_document(doc, UNTITLED.into(), None, Metadata::default(), true);
        } else if index == self.front {
            self.leave_drawing();
            let at = self.front.min(self.parked.len() - 1);
            let next = self.parked.remove(at);
            let was = std::mem::replace(&mut self.drawing, next);
            self.enter_drawing(&was);
            self.front = at;
        } else {
            let at = if index < self.front { index } else { index - 1 };
            self.parked.remove(at);
            if index < self.front {
                self.front -= 1;
            }
        }
        // Nothing is kept of a drawing that was closed. (The new drawing that takes the last
        // one's place has taken on its session already.)
        #[cfg(not(target_arch = "wasm32"))]
        self.session_files.forget(id);
    }

    /// Bring the next drawing (or the one before) to the front, wrapping at the ends.
    pub(crate) fn step_drawing(&mut self, forward: bool) {
        let n = self.drawing_count();
        let to = if forward {
            (self.front + 1) % n
        } else {
            (self.front + n - 1) % n
        };
        self.show_drawing(to);
    }

    /// Move the tab at `from` to `to` among the tabs.
    fn move_tab(&mut self, from: usize, to: usize) {
        let n = self.drawing_count();
        if from == to || from >= n || to >= n {
            return;
        }
        // The order as ids, moved, then the parked put in that order.
        let mut order: Vec<u64> = (0..n).filter_map(|i| self.tab(i).map(|d| d.id)).collect();
        let id = order.remove(from);
        order.insert(to, id);
        let front = self.drawing.id;
        self.parked
            .sort_by_key(|d| order.iter().position(|id| *id == d.id));
        self.front = order.iter().position(|id| *id == front).unwrap_or(0);
    }

    /// The open drawings as a strip of tabs over the canvas, drawn while more than one is
    /// open: click a tab to bring its drawing to the front, × (or a middle click) to close
    /// it, drag to reorder, + for a new drawing. Right-click for Close and Close the others.
    pub(crate) fn drawing_tabs(&mut self, ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        let n = theme::neutrals(dark);
        let bar = ui.max_rect();
        let tabs: Vec<Tab> = (0..self.drawing_count())
            .filter_map(|i| self.tab(i))
            .map(|d| Tab {
                id: d.id,
                name: d.file.name.clone(),
                dirty: d.is_dirty(),
                path: d
                    .file
                    .path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            })
            .collect();
        let font = |active: bool| {
            egui::FontId::new(
                theme::size::BODY,
                if active {
                    theme::bold()
                } else {
                    egui::FontFamily::Proportional
                },
            )
        };
        // Each tab as wide as its name asks, up to the widest; all of them narrower alike
        // when the strip can't hold that.
        let room = (bar.width() - BUTTON).max(0.0);
        let mut widths: Vec<f32> = tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                let text =
                    ui.painter()
                        .layout_no_wrap(tab.name.clone(), font(i == self.front), n.text);
                let lead = if tab.dirty { DOT } else { 0.0 };
                (text.size().x + 30.0 + CLOSE + lead).clamp(NARROWEST, WIDEST)
            })
            .collect();
        let asked: f32 = widths.iter().sum();
        if asked > room {
            let even = (room / tabs.len() as f32).max(36.0);
            // (The narrow ones keep their width; the wide ones share what is left.)
            let mut left = room;
            let mut wide = tabs.len();
            for w in widths.iter().filter(|w| **w <= even) {
                left -= w;
                wide -= 1;
            }
            let share = if wide > 0 {
                (left / wide as f32).max(36.0)
            } else {
                even
            };
            for w in widths.iter_mut().filter(|w| **w > even) {
                *w = share;
            }
        }
        let mut show = None;
        let mut close = None;
        let mut close_others = None;
        let mut dragging = None;
        let mut dropped = None;
        let mut spots: Vec<(f32, f32)> = Vec::new();
        let mut x = bar.left();
        for (i, tab) in tabs.iter().enumerate() {
            let active = i == self.front;
            let w = widths[i];
            let r =
                egui::Rect::from_min_size(egui::pos2(x, bar.top()), egui::vec2(w, bar.height()));
            x += w;
            spots.push((r.left(), r.right()));
            let id = ui.id().with(("drawing_tab", tab.id));
            let response = ui.interact(r, id, egui::Sense::click_and_drag());
            let label = if tab.dirty {
                format!("{} (unsaved changes)", tab.name)
            } else {
                tab.name.clone()
            };
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, &label)
            });
            // The × shows on the tab in front and on the one under the pointer.
            let close_rect = egui::Rect::from_center_size(
                egui::pos2(r.right() - 8.0 - CLOSE / 2.0, r.center().y),
                egui::Vec2::splat(CLOSE),
            );
            let over = ui.rect_contains_pointer(r);
            let closer = (active || over).then(|| {
                ui.interact(close_rect, id.with("close"), egui::Sense::click())
                    .on_hover_text("Close the drawing")
            });
            if active {
                // The tab in front is of a piece with the canvas side below it.
                ui.painter().rect_filled(r, 0.0, n.control);
                ui.painter().hline(
                    r.x_range(),
                    r.top() + 1.0,
                    egui::Stroke::new(2.0, theme::accent(dark)),
                );
            } else if over {
                ui.painter().rect_filled(r, 0.0, n.faint);
            }
            ui.painter().vline(
                r.right() - 0.5,
                r.y_range(),
                egui::Stroke::new(1.0, n.border),
            );
            let color = if active || over { n.text } else { n.secondary };
            let mut job = egui::text::LayoutJob::single_section(
                tab.name.clone(),
                egui::TextFormat {
                    font_id: font(active),
                    color,
                    ..Default::default()
                },
            );
            job.break_on_newline = false;
            // A dot before the name marks unsaved changes, as in the window's title.
            let lead = if tab.dirty { DOT } else { 0.0 };
            job.wrap.max_width = (w - 20.0 - CLOSE - lead).max(8.0);
            job.wrap.max_rows = 1;
            let galley = ui.painter().layout_job(job);
            let elided = galley.elided;
            if tab.dirty {
                ui.painter().circle_filled(
                    egui::pos2(r.left() + 12.0 + 3.0, r.center().y),
                    3.0,
                    color,
                );
            }
            ui.painter().galley(
                egui::pos2(r.left() + 12.0 + lead, r.center().y - galley.size().y / 2.0),
                galley,
                color,
            );
            if let Some(c) = &closer {
                if c.hovered() {
                    ui.painter()
                        .rect_filled(close_rect, theme::radius::CONTROL, n.hover);
                }
                let stroke = egui::Stroke::new(1.3, if c.hovered() { n.text } else { n.secondary });
                let (c0, d) = (close_rect.center(), 3.5);
                ui.painter()
                    .line_segment([c0 + egui::vec2(-d, -d), c0 + egui::vec2(d, d)], stroke);
                ui.painter()
                    .line_segment([c0 + egui::vec2(-d, d), c0 + egui::vec2(d, -d)], stroke);
            }
            if closer.as_ref().is_some_and(egui::Response::clicked)
                || response.clicked_by(egui::PointerButton::Middle)
            {
                close = Some(tab.id);
            } else if response.clicked() {
                show = Some(i);
            }
            if response.dragged() {
                dragging = Some(i);
            }
            if response.drag_stopped() {
                dropped = Some(i);
            }
            // The whole name when the tab cut it short, where the file is, and what is
            // unsaved.
            let mut hint = Vec::new();
            if elided || tab.path.is_none() {
                hint.push(tab.name.clone());
            }
            hint.extend(tab.path.clone());
            if tab.dirty {
                hint.push("Unsaved changes".to_owned());
            }
            let several = tabs.len() > 1;
            response.on_hover_text(hint.join("\n")).context_menu(|ui| {
                if ui.button("Close").clicked() {
                    close = Some(tab.id);
                    ui.close();
                }
                if ui
                    .add_enabled(several, egui::Button::new("Close the others"))
                    .clicked()
                {
                    close_others = Some(tab.id);
                    ui.close();
                }
            });
        }
        // + : a new drawing.
        let r =
            egui::Rect::from_min_size(egui::pos2(x, bar.top()), egui::vec2(BUTTON, bar.height()));
        let plus = ui
            .interact(r, ui.id().with("drawing_tab_new"), egui::Sense::click())
            .on_hover_text("New drawing");
        plus.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "New drawing")
        });
        if plus.hovered() {
            ui.painter().rect_filled(
                r.shrink2(egui::vec2(3.0, 4.0)),
                theme::radius::CONTROL,
                n.faint,
            );
        }
        icons::glyph(
            ui.painter(),
            egui::Rect::from_center_size(r.center(), egui::Vec2::splat(16.0)),
            icons::Glyph::Plus,
            if plus.hovered() { n.text } else { n.secondary },
        );
        // Where a dragged tab would go: a bar in the gap, and there it goes when let go.
        let pointer = ui.ctx().pointer_interact_pos();
        if let (Some(from), Some(p)) = (dragging.or(dropped), pointer) {
            // Among the other tabs: after each whose middle the pointer has passed.
            let others: Vec<(f32, f32)> = spots
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != from)
                .map(|(_, s)| *s)
                .collect();
            let to = others.iter().filter(|(l, r)| (l + r) / 2.0 < p.x).count();
            if dragging.is_some() && to != from {
                let gap = match to.checked_sub(1).and_then(|k| others.get(k)) {
                    Some((_, end)) => *end,
                    None => bar.left() + 1.0,
                };
                ui.painter().vline(
                    gap,
                    bar.y_range(),
                    egui::Stroke::new(2.0, theme::accent(dark)),
                );
            }
            if dropped.is_some() {
                self.move_tab(from, to);
                show = None;
            }
        }
        // While a window or a question is open the tabs wait, as the keys do: what it shows
        // is of the drawing in front.
        if self.any_dialog_open() {
            return;
        }
        if plus.clicked() {
            self.request(Pending::New);
        } else if let Some(id) = close {
            self.request(Pending::Close(id));
        } else if let Some(keep) = close_others {
            self.close_others(keep);
        } else if let Some(i) = show {
            self.show_drawing(i);
        }
    }

    /// Close every drawing but the one with id `keep`: those with nothing unsaved at once,
    /// the first with unsaved (or unapplied) changes after asking (the rest stay, to be closed in turn).
    pub(crate) fn close_others(&mut self, keep: u64) {
        let clean: Vec<u64> = (0..self.drawing_count())
            .filter_map(|i| self.tab(i))
            .filter(|d| d.id != keep && !d.is_dirty() && !d.has_unapplied())
            .map(|d| d.id)
            .collect();
        for id in clean {
            self.close_drawing(id);
        }
        let unsaved = (0..self.drawing_count())
            .filter_map(|i| self.tab(i))
            .find(|d| d.id != keep)
            .map(|d| d.id);
        match unsaved {
            Some(id) => self.request(Pending::Close(id)),
            None => {
                if let Some(index) = self.tab_of(keep) {
                    self.show_drawing(index);
                }
            }
        }
    }
}
