//! Working on sheets: the tabs in the top bar (the model and each sheet), the sheet tools
//! in the rail, adding a view from a sheet (drawn with the View tool in the model, then put
//! on the sheet), and the Inspector for what is picked on a sheet (a view, or the sheet
//! itself).

use drift_core::{Bounds, PlacedView, Sheet, SheetId, ViewId};

use crate::icons::{self, Glyph};
use crate::overlay::ScreenMap;
use crate::*;

/// What is picked on the sheet shown: one of its views, one of its own annotations (#432),
/// or the sheet itself (its paper, title block and revisions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SheetPick {
    #[default]
    Paper,
    View,
    /// The annotation in `sheet_annotation`.
    Annotation,
}

/// A sheet as it is listed and named on its tab: "A-101  Ground floor", or just the name
/// while it has no number.
pub(crate) fn sheet_label(sheet: &Sheet) -> String {
    let number = sheet.fields.number.trim();
    if number.is_empty() {
        sheet.name.clone()
    } else {
        format!("{number}  {}", sheet.name)
    }
}

/// The number after `last` ("A-101" → "A-102", "S-09" → "S-10"); "A-101" for the first.
pub(crate) fn next_sheet_number(last: Option<&str>) -> String {
    let Some(last) = last.map(str::trim).filter(|s| !s.is_empty()) else {
        return "A-101".to_owned();
    };
    let digits = last.len() - last.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return format!("{last}-2");
    }
    let (stem, n) = last.split_at(last.len() - digits);
    let next = n.parse::<u64>().map_or(1, |n| n + 1);
    format!("{stem}{next:0digits$}")
}

/// The number after `after` that no sheet has yet.
pub(crate) fn free_sheet_number(doc: &drift_core::Document, after: Option<&str>) -> String {
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let taken = |n: &str| doc.sheets().any(|(_, s)| same(&s.fields.number, n));
    let mut number = next_sheet_number(after);
    // (Each of these is another number, so one of them is free.)
    for _ in 0..doc.sheets().count() {
        if !taken(&number) {
            break;
        }
        number = next_sheet_number(Some(&number));
    }
    number
}

/// Where a placed view's drawing is on the paper: `model` (the sketch's extent) seen through
/// the view, cut at its frame.
pub(crate) fn drawing_extent(view: &PlacedView, model: Bounds) -> Bounds {
    let f = view.frame.bounds();
    if model.is_empty() {
        return f;
    }
    let (a, b) = (view.to_paper(model.min), view.to_paper(model.max));
    Bounds {
        min: a.min(b).max(f.min),
        max: a.max(b).min(f.max),
    }
}

/// What a sheet's right-click menu asked for.
pub(crate) enum SheetMenu {
    /// Duplicate it, with copies of its views or empty.
    Duplicate(bool),
    /// Move it to this position.
    Move(usize),
    /// Open its setup.
    Setup,
    Delete,
    /// Trace it under the sheet shown, or stop tracing.
    Trace,
    StopTrace,
    /// Export just it as a PDF, or print just it.
    Output(crate::app::sheets_ui::Output),
    /// Put it in a group.
    Group(crate::app::sheet_set_ui::GroupChoice),
}

/// The right-click menu of a sheet (a canvas tab or a row in the Sheets list), at position
/// `at` of `count` sheets. `views`: views are on it (deleting it then asks first). `trace`:
/// what it offers about tracing, if anything. `group`: the drawing's groups, and its own.
pub(crate) fn sheet_menu(
    ui: &mut egui::Ui,
    at: usize,
    count: usize,
    views: bool,
    trace: Option<crate::app::sheet_trace::TraceOffer>,
    group: (&[String], &str),
) -> Option<SheetMenu> {
    use crate::app::sheet_trace::TraceOffer;
    let mut chose = None;
    if ui
        .button("Duplicate with views")
        .on_hover_text("A copy after it, with copies of its views")
        .clicked()
    {
        chose = Some(SheetMenu::Duplicate(true));
    }
    if ui
        .button("Duplicate empty")
        .on_hover_text("A copy after it with its paper and title block, but no views")
        .clicked()
    {
        chose = Some(SheetMenu::Duplicate(false));
    }
    ui.separator();
    if ui
        .add_enabled(at > 0, egui::Button::new("Move earlier"))
        .clicked()
    {
        chose = Some(SheetMenu::Move(at - 1));
    }
    if ui
        .add_enabled(at + 1 < count, egui::Button::new("Move later"))
        .clicked()
    {
        chose = Some(SheetMenu::Move(at + 1));
    }
    ui.menu_button("Group", |ui| {
        if let Some(g) = crate::app::sheet_set_ui::group_rows(ui, group.0, Some(group.1)) {
            chose = Some(SheetMenu::Group(g));
        }
    });
    ui.separator();
    if ui
        .button("Sheet setup…")
        .on_hover_text("Its paper, plot style, title block and revisions")
        .clicked()
    {
        chose = Some(SheetMenu::Setup);
    }
    if trace == Some(TraceOffer::Trace)
        && ui
            .button("Trace under the current sheet")
            .on_hover_text(
                "Show it faintly under the sheet you are laying out: views line up with its \
                 views. Nothing of it is saved or printed",
            )
            .clicked()
    {
        chose = Some(SheetMenu::Trace);
    }
    if trace == Some(TraceOffer::Stop) && ui.button("Stop tracing").clicked() {
        chose = Some(SheetMenu::StopTrace);
    }
    ui.separator();
    if ui.button("Export PDF…").clicked() {
        chose = Some(SheetMenu::Output(crate::app::sheets_ui::Output::Pdf));
    }
    if ui.button("Export SVG…").clicked() {
        chose = Some(SheetMenu::Output(crate::app::sheets_ui::Output::Svg));
    }
    if ui.button("Export Illustrator…").clicked() {
        chose = Some(SheetMenu::Output(crate::app::sheets_ui::Output::Ai));
    }
    if ui.button("Print…").clicked() {
        chose = Some(SheetMenu::Output(crate::app::sheets_ui::Output::Print));
    }
    ui.separator();
    if ui
        .button(if views {
            "Delete sheet\u{2026}"
        } else {
            "Delete sheet"
        })
        .clicked()
    {
        chose = Some(SheetMenu::Delete);
    }
    if chose.is_some() {
        ui.close();
    }
    chose
}

/// The position a dragged sheet would take, dropped at `pointer` along a row of sheets
/// (`spots`: each one's start and end along it): after every other sheet whose middle it is
/// past.
pub(crate) fn drop_index(spots: &[(SheetId, f32, f32)], dragged: SheetId, pointer: f32) -> usize {
    spots
        .iter()
        .filter(|(s, a, b)| *s != dragged && (a + b) / 2.0 < pointer)
        .count()
}

/// Where a sheet dropped just after `before` (the row showing over it) goes among `every`
/// other sheet, each with its group, to be in `group`: after that one, if it is in the group;
/// else first of the group; `from`, its own place, if no other sheet is in it.
pub(crate) fn place_in_group(
    every: &[(SheetId, String)],
    before: Option<SheetId>,
    group: &str,
    from: usize,
) -> usize {
    let after = every
        .iter()
        .position(|(s, g)| Some(*s) == before && g == group);
    let first = || every.iter().position(|(_, g)| g == group);
    after.map(|p| p + 1).or_else(first).unwrap_or(from)
}

/// Position `to` among the sheets `showing`, as a position among `every` sheet (some may have
/// no tab or row): just after the one it goes after.
pub(crate) fn place_among(every: &[SheetId], showing: &[SheetId], to: usize) -> usize {
    match to.checked_sub(1).and_then(|k| showing.get(k)) {
        Some(before) => every.iter().position(|s| s == before).map_or(to, |p| p + 1),
        None => 0,
    }
}

/// Where along the row to mark position `to` for a dragged sheet: just after the other sheet
/// before it, or just before the first.
pub(crate) fn gap_at(spots: &[(SheetId, f32, f32)], dragged: SheetId, to: usize) -> f32 {
    let others: Vec<(f32, f32)> = spots
        .iter()
        .filter(|(s, _, _)| *s != dragged)
        .map(|(_, a, b)| (*a, *b))
        .collect();
    match to.checked_sub(1).and_then(|k| others.get(k)) {
        Some((_, end)) => end + 1.0,
        None => others.first().map_or(0.0, |(start, _)| start - 1.0),
    }
}

/// Whether a paper point is on a placed view's drawing, rather than on the empty paper round
/// it.
pub(crate) fn on_drawing(view: &PlacedView, model: Bounds, at: DVec2) -> bool {
    let b = drawing_extent(view, model);
    at.x >= b.min.x && at.x <= b.max.x && at.y >= b.min.y && at.y <= b.max.y
}

/// Where the views on `sheet` take up paper, titles included: their frames, or, for one
/// filling the drawing area, just its drawing.
fn occupied(sheet: &Sheet, placed: &[PlacedView], model: Bounds) -> Vec<Bounds> {
    placed
        .iter()
        .enumerate()
        .flat_map(|(i, v)| {
            let b = if drift_draft::sheet::fills_drawing_area(sheet, v.frame.bounds()) {
                drawing_extent(v, model)
            } else {
                v.frame.bounds()
            };
            // (Its title apart: it may be moved, or be in the corner of a view that fills the
            // sheet, and the paper between is free.)
            let title = drift_draft::sheet::view_title_bounds(sheet, placed, i);
            std::iter::once(b).chain(title)
        })
        .collect()
}

/// The middle of a free spot for a frame of `size` (with its title: `title` from the frame's
/// middle, or room for a usual one under it) in `area`, clear of `taken` by `gap`: the first
/// found scanning from the top left.
fn free_spot(
    area: Bounds,
    size: DVec2,
    title: Option<Bounds>,
    taken: &[Bounds],
    gap: f64,
) -> Option<DVec2> {
    let frame = Bounds {
        min: size * -0.5,
        max: size * 0.5,
    };
    let title = title.unwrap_or(Bounds {
        min: frame.min - DVec2::new(0.0, drift_draft::sheet::VIEW_TITLE_DEPTH),
        max: frame.max,
    });
    let all = frame.union(title);
    let step = 4.0;
    let mut y = area.max.y - gap - all.max.y;
    while y + all.min.y - gap >= area.min.y {
        let mut x = area.min.x + gap - all.min.x;
        while x + all.max.x + gap <= area.max.x {
            let at = DVec2::new(x, y);
            let clear = |part: Bounds| {
                let r = Bounds {
                    min: at + part.min - DVec2::splat(gap),
                    max: at + part.max + DVec2::splat(gap),
                };
                !taken.iter().any(|t| t.intersects(&r))
            };
            if clear(frame) && clear(title) {
                return Some(at);
            }
            x += step;
        }
        y -= step;
    }
    None
}

/// The middle of a free spot on `sheet` for a frame of `size` (paper mm) and its title (see
/// [`free_spot`]), clear of the views already there (`placed`, whose drawings show `model`),
/// if there is one.
pub(crate) fn free_spot_on_sheet(
    sheet: &Sheet,
    placed: &[PlacedView],
    model: Bounds,
    size: DVec2,
    title: Option<Bounds>,
) -> Option<DVec2> {
    let area = drift_draft::sheet::view_area(sheet);
    free_spot(area, size, title, &occupied(sheet, placed, model), 6.0)
}

/// Where the title of a copy of `placed`'s view `index` would be, from the middle of its
/// frame, if it isn't a usual one.
pub(crate) fn copied_title(sheet: &Sheet, placed: &[PlacedView], index: usize) -> Option<Bounds> {
    let view = placed.get(index)?;
    if view.caption == drift_core::Caption::default() {
        return None;
    }
    // (As one view more on the sheet, which numbers them all.)
    let mut with = placed.to_vec();
    with.push(view.clone());
    let title = drift_draft::sheet::view_title_bounds(sheet, &with, placed.len())?;
    Some(Bounds {
        min: title.min - view.frame.at,
        max: title.max - view.frame.at,
    })
}

impl DriftApp {
    /// The rail's Symbol button: a menu of what can be put on the paper.
    fn symbol_button(&mut self, ui: &mut egui::Ui, names: bool, edge: f32) {
        use crate::app::rail;
        use crate::app::sheet_draw::PaperTool;
        use crate::sheet_symbols::SymbolPick;
        let on = matches!(self.paper_tool(), Some(PaperTool::Symbol(_)));
        let draw = |p: &egui::Painter, r: egui::Rect, c: egui::Color32| {
            icons::glyph(p, r.shrink(1.0), Glyph::Symbol, c);
        };
        let button = if names {
            icons::tool_row(ui, on, "Symbol", None, draw)
        } else {
            let size = egui::vec2(rail::TILE_WIDTH, rail::TILE);
            icons::tool_tile(ui, size, on, "Symbol", draw)
        };
        rail::tip_beside(&button, edge, |ui| {
            theme::command_tip(
                ui,
                "Symbol",
                "",
                "A north arrow, a scale bar that reads a view, a break line, or any block of the \
                 drawing, on this sheet's paper",
            );
        });
        let mut pick = None;
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(170.0);
            for symbol in [
                SymbolPick::NorthArrow,
                SymbolPick::ScaleBar,
                SymbolPick::BreakLine,
            ] {
                if ui.button(symbol.label()).clicked() {
                    pick = Some(symbol);
                }
            }
            let mut blocks: Vec<_> = self
                .drawing
                .editor
                .doc
                .blocks()
                .map(|(id, b)| (b.name.clone(), id))
                .collect();
            blocks.sort();
            if !blocks.is_empty() {
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for (name, id) in blocks {
                            if ui.button(name).clicked() {
                                pick = Some(SymbolPick::Block(id));
                            }
                        }
                    });
            }
        });
        if let Some(pick) = pick {
            egui::Popup::close_all(ui.ctx());
            self.start_symbol(pick);
        }
    }

    /// Show a sheet (or the model, with `None`) on the canvas.
    pub(crate) fn show_sheet(&mut self, id: Option<SheetId>) {
        // From inside a view: its own sheet is that sheet as it was (Finish); the model or
        // another sheet is left for.
        if let Some(entered) = &self.drawing.view.entered_view {
            let to = if id == Some(entered.sheet) {
                crate::app::enter_view::End::ToSheet
            } else {
                crate::app::enter_view::End::ToModel
            };
            self.end_entered(to);
        }
        self.drawing.add_view_on = None;
        self.drawing.view.detail_draft = None;
        // (A line's grip held mid-drag goes back: its step isn't left open on another sheet.)
        self.cancel_paper_points();
        self.cancel_title_drag();
        self.cancel_note_drag();
        self.drawing.view.paper_draw = None;
        // Leaving a sheet (for the model or another sheet) lets go of its picked annotation.
        if self.drawing.view.sheet_preview
            && id != self.drawing.view.active_sheet
            && self.drawing.view.sheet_pick == SheetPick::Annotation
        {
            self.pick_sheet_annotation(None);
        }
        match id {
            Some(id) => {
                if self.drawing.view.active_sheet != Some(id) || !self.drawing.view.sheet_preview {
                    self.drawing.view.preview.zoom = 0.0;
                    self.drawing.view.sheet_pick = SheetPick::Paper;
                }
                self.drawing.view.active_sheet = Some(id);
                self.drawing.view.sheet_preview = true;
            }
            None => {
                self.drawing.view.sheet_preview = false;
                // (The model may change meanwhile: a preview drawn from a block edit's finished
                // drawing is made again, with its page.)
                if self.drawing.finished_preview.take().is_some() {
                    self.drawing.preview_cache = None;
                    self.drawing.trace_cache = None;
                }
            }
        }
    }

    /// A new sheet, numbered after the last, added to the Sheets list and the top bar while
    /// the canvas stays where it is: on the model, or on the sheet already shown.
    pub(crate) fn new_sheet(&mut self) {
        let (shown, view) = (self.drawing.view.active_sheet, self.drawing.view.sheet_view);
        self.add_sheet();
        if self.drawing.view.sheet_preview {
            self.drawing.view.active_sheet = shown;
            self.drawing.view.sheet_view = view;
        }
    }

    /// A new sheet, shown with its settings in the Inspector.
    #[cfg(test)]
    pub(crate) fn new_sheet_shown(&mut self) {
        self.add_sheet();
        self.show_newest_sheet();
    }

    /// Show the last sheet with its settings in the Inspector, as a sheet just made from the
    /// panel or the top bar used to open.
    #[cfg(test)]
    pub(crate) fn show_newest_sheet(&mut self) {
        let id = self.drawing.editor.doc.sheets().last().map(|(id, _)| id);
        self.show_sheet(id);
        self.drawing.view.sheet_pick = SheetPick::Paper;
        self.show_panel(crate::dock::Panel::Inspector);
    }

    /// The model and each sheet as tabs in the top bar, and + for a new sheet: a track of
    /// tabs centred on `middle` when the room (`ui`'s, between the bar's two ends) allows,
    /// with the sheets that don't fit under a "More sheets" button.
    pub(crate) fn sheet_tabs(&mut self, ui: &mut egui::Ui, middle: f32) {
        /// A tab's height, the track's padding round the tabs, a button's width, and the
        /// widest a tab gets.
        const TAB: f32 = 24.0;
        const PAD: f32 = 2.0;
        const BUTTON: f32 = 24.0;
        const WIDEST: f32 = 180.0;
        let zone = ui.max_rect();
        let dark = ui.visuals().dark_mode;
        let n = theme::neutrals(dark);
        // (With each label, how much of its start is the sheet's number: set quieter.)
        let sheets: Vec<(SheetId, String, usize)> = self
            .drawing
            .editor
            .doc
            .sheets()
            .map(|(id, s)| {
                let label = sheet_label(s);
                let number = label.len() - s.name.len();
                (id, label, number)
            })
            .collect();
        // (Inside a view the tab is still its sheet's.)
        let current = self.shown_tab();
        let on_sheet = current.is_some();
        let mut numbers = vec![0];
        let mut tabs: Vec<(Option<SheetId>, String)> = vec![(None, "Model".to_owned())];
        for (id, label, number) in sheets {
            tabs.push((Some(id), label));
            numbers.push(number);
        }
        let is_active = |id: &Option<SheetId>| match id {
            None => !on_sheet,
            Some(id) => on_sheet && current == Some(*id),
        };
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
        let mut widths: Vec<f32> = tabs
            .iter()
            .map(|(id, label)| {
                let text = ui
                    .painter()
                    .layout_no_wrap(label.clone(), font(is_active(id)), n.text);
                (text.size().x + 24.0).min(WIDEST)
            })
            .collect();
        // Which tabs show: all of them when they fit; else the model and the sheets from the
        // first for as long as they fit beside the "More sheets" button, and always the one
        // shown on the canvas.
        let ends = 2.0 * PAD + BUTTON;
        let mut shown: Vec<usize> = (0..tabs.len()).collect();
        if widths.iter().sum::<f32>() + ends > zone.width() {
            shown.clear();
            let mut used = ends + BUTTON;
            for (k, w) in widths.iter().enumerate() {
                if k > 0 && used + w > zone.width() {
                    break;
                }
                shown.push(k);
                used += w;
            }
            if let Some(active) = tabs.iter().position(|(id, _)| is_active(id))
                && !shown.contains(&active)
            {
                while shown.len() > 1 && used + widths[active] > zone.width() {
                    if let Some(k) = shown.pop() {
                        used -= widths[k];
                    }
                }
                shown.push(active);
            }
        }
        let hidden: Vec<usize> = (0..tabs.len()).filter(|k| !shown.contains(k)).collect();
        let more = if hidden.is_empty() { 0.0 } else { BUTTON };
        let total = |widths: &[f32]| shown.iter().map(|k| widths[*k]).sum::<f32>() + ends + more;
        // Still too wide (a long name in a narrow window): the last tab's name is cut short.
        let over = total(&widths) - zone.width();
        if let Some(last) = shown.last().copied().filter(|k| *k > 0 && over > 0.0) {
            widths[last] = (widths[last] - over).max(56.0);
        }
        let width = total(&widths);
        let left = (middle - width / 2.0)
            .min(zone.right() - width)
            .max(zone.left())
            .round();
        let track = egui::Rect::from_min_size(
            egui::pos2(left, (zone.center().y - TAB / 2.0 - PAD).round()),
            egui::vec2(width, TAB + 2.0 * PAD),
        );
        // A well, as a segmented control's: the tab shown stands in it as a control.
        ui.painter().rect(
            track,
            theme::radius::CONTROL + 2,
            n.field,
            egui::Stroke::new(1.0, n.border),
            egui::StrokeKind::Inside,
        );
        let mut x = track.left() + PAD;
        let mut choose = None;
        let mut delete = None;
        let mut duplicate = None;
        let mut moved = None;
        let (mut stepped, mut group) = (None, None);
        let mut output = None;
        let mut setup = None;
        // To trace a sheet (or, `None`, to stop).
        let mut trace: Option<Option<SheetId>> = None;
        // Sheet tabs (where each starts and ends), and a tab being dragged to a new place.
        let mut spots: Vec<(SheetId, f32, f32)> = Vec::new();
        let mut dragging = None;
        let mut dropped = None;
        let count = tabs.len() - 1;
        // A hairline between two tabs at rest, so a row of them isn't one run of words.
        let mut rest_before: Option<f32> = None;
        for k in shown {
            let (id, label) = &tabs[k];
            let active = is_active(id);
            let w = widths[k];
            let r = egui::Rect::from_min_size(egui::pos2(x, track.top() + PAD), egui::vec2(w, TAB));
            x += w;
            let sense = if id.is_some() {
                egui::Sense::click_and_drag()
            } else {
                egui::Sense::click()
            };
            let response = ui.interact(r, ui.id().with(("canvas_tab", k)), sense);
            if let Some(sheet) = *id {
                spots.push((sheet, r.left(), r.right()));
                if response.dragged() {
                    dragging = Some(sheet);
                }
                if response.drag_stopped() {
                    dropped = Some(sheet);
                }
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label)
            });
            if active {
                ui.painter().rect(
                    r,
                    theme::radius::CONTROL,
                    n.control,
                    egui::Stroke::new(1.0, n.control_border),
                    egui::StrokeKind::Inside,
                );
            } else if response.hovered() {
                ui.painter().rect_filled(r, theme::radius::CONTROL, n.faint);
            }
            let at_rest = !active && !response.hovered();
            if let Some(x) = rest_before.filter(|_| at_rest) {
                ui.painter().vline(
                    x.round() + 0.5,
                    r.center().y - 7.0..=r.center().y + 7.0,
                    egui::Stroke::new(1.0, n.control_border),
                );
            }
            rest_before = at_rest.then_some(r.right());
            // The one shown in bold, in the text's colour; of the others the name in the
            // secondary tone and the sheet's number quieter still.
            let (number_color, color) = if active || response.hovered() {
                (n.text, n.text)
            } else {
                (n.tertiary, n.secondary)
            };
            let format = |color| egui::TextFormat {
                font_id: font(active),
                color,
                ..Default::default()
            };
            let (number, name) = label.split_at(numbers[k].min(label.len()));
            let mut job = egui::text::LayoutJob::default();
            job.append(number, 0.0, format(number_color));
            job.append(name, 0.0, format(color));
            job.break_on_newline = false;
            job.wrap.max_width = w - 16.0;
            job.wrap.max_rows = 1;
            let galley = ui.painter().layout_job(job);
            let elided = galley.elided;
            ui.painter().galley(
                egui::pos2(
                    r.center().x - galley.size().x / 2.0,
                    r.center().y - galley.size().y / 2.0,
                ),
                galley,
                color,
            );
            if response.clicked() {
                choose = Some(*id);
            }
            if let Some(sheet) = *id {
                let at = k - 1;
                let views = self
                    .drawing
                    .editor
                    .doc
                    .sheet(sheet)
                    .is_some_and(|s| !s.viewports.is_empty());
                // A name cut short by the tab's width is given whole above the hint.
                let hint = "Drag to reorder; right-click for more";
                let hint = if elided {
                    format!("{label}\n{hint}")
                } else {
                    hint.to_owned()
                };
                let offer = self.trace_offer(sheet);
                response.on_hover_text(hint).context_menu(|ui| {
                    let doc = &self.drawing.editor.doc;
                    let own = doc.sheet(sheet).map_or("", |s| s.set_group.as_str());
                    let groups = doc.sheet_groups();
                    if let Some(d) = sheet_menu(ui, at, count, views, offer, (&groups, own)) {
                        match d {
                            SheetMenu::Trace => trace = Some(Some(sheet)),
                            SheetMenu::StopTrace => trace = Some(None),
                            SheetMenu::Duplicate(views) => duplicate = Some((sheet, views)),
                            SheetMenu::Move(to) => stepped = Some((sheet, to)),
                            SheetMenu::Group(choice) => group = Some((sheet, choice)),
                            SheetMenu::Setup => setup = Some(sheet),
                            SheetMenu::Delete => delete = Some(sheet),
                            SheetMenu::Output(kind) => output = Some((sheet, kind)),
                        }
                    }
                });
            } else {
                let _ = response.on_hover_text("The drawing at full size");
            }
        }
        // A button at the track's end: its glyph brightens under the pointer.
        let mut button = |ui: &mut egui::Ui, id: &str, name: &str, glyph: Glyph| {
            let r = egui::Rect::from_min_size(
                egui::pos2(x, track.top() + PAD),
                egui::vec2(BUTTON, TAB),
            );
            x += BUTTON;
            let response = ui.interact(r, ui.id().with(id), egui::Sense::click());
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            if response.hovered() {
                ui.painter().rect_filled(r, theme::radius::CONTROL, n.faint);
            }
            let color = if response.hovered() {
                n.text
            } else {
                n.secondary
            };
            icons::glyph(
                ui.painter(),
                egui::Rect::from_center_size(r.center(), egui::Vec2::splat(13.0)),
                glyph,
                color,
            );
            response
        };
        // The sheets that found no room, in a menu.
        if !hidden.is_empty() {
            let response = button(ui, "canvas_tab_more", "More sheets", Glyph::ChevronDown)
                .on_hover_text("The sheets there is no room for here");
            egui::Popup::menu(&response).show(|ui| {
                for k in &hidden {
                    let (id, label) = &tabs[*k];
                    if theme::name_item(ui, label).clicked() {
                        choose = Some(*id);
                        ui.close();
                    }
                }
            });
        }
        // + : a new sheet.
        if button(ui, "canvas_tab_new", "Add a sheet", Glyph::Plus)
            .on_hover_text("New sheet")
            .clicked()
        {
            self.new_sheet();
        }
        // Where a dragged tab would go: a bar in the gap.
        let pointer = ui.ctx().pointer_interact_pos();
        if let (Some(sheet), Some(p)) = (dragging.or(dropped), pointer) {
            let to = drop_index(&spots, sheet, p.x);
            // Its own spot among the tabs showing: let go there and nothing moves. (The
            // sheet shown may have its tab after the others, out of its place among the
            // sheets: a press that wobbles isn't a move to where its tab happens to be.)
            let own = spots.iter().position(|(s, _, _)| *s == sheet);
            let stays = own == Some(to);
            if dragging.is_some() && !stays {
                let x = gap_at(&spots, sheet, to);
                ui.painter().vline(
                    x,
                    track.top() + 3.0..=track.bottom() - 3.0,
                    egui::Stroke::new(2.0, theme::accent(dark)),
                );
            }
            if dropped.is_some() && !stays {
                // (Its place among every sheet: some may have no tab.)
                let every: Vec<SheetId> = tabs
                    .iter()
                    .filter_map(|(id, _)| *id)
                    .filter(|s| *s != sheet)
                    .collect();
                let showing: Vec<SheetId> = spots
                    .iter()
                    .map(|(s, _, _)| *s)
                    .filter(|s| *s != sheet)
                    .collect();
                moved = Some((sheet, place_among(&every, &showing, to)));
            }
        }
        if let Some(id) = choose {
            self.show_sheet(id);
        }
        if let Some(id) = setup {
            self.open_sheet_setup(ui.ctx(), id);
        }
        if let Some(id) = delete {
            self.request_delete_sheet(id);
        }
        match trace {
            Some(Some(id)) => self.trace_sheet(id),
            Some(None) => self.stop_tracing(),
            None => {}
        }
        if let Some((id, views)) = duplicate {
            self.duplicate_sheet(id, views);
        }
        if let Some((id, to)) = moved {
            self.move_sheet(id, to);
        }
        if let Some((id, to)) = stepped {
            self.step_sheet(id, to);
        }
        if let Some((id, choice)) = group {
            self.choose_group(vec![id], choice);
        }
        if let Some((id, kind)) = output {
            let painter = ui.painter().clone();
            self.output_sheet(&painter, id, kind);
        }
    }

    /// Move a sheet to position `to` among the sheets, as one undo step.
    pub(crate) fn move_sheet(&mut self, id: SheetId, to: usize) {
        let from = self.drawing.editor.doc.sheets().position(|(s, _)| s == id);
        if from.is_none_or(|from| from == to) {
            return;
        }
        self.drawing.editor.doc.begin();
        let went = self.drawing.editor.doc.move_sheet(id, to);
        self.drawing.editor.commit("Move sheet");
        self.follow_sheets(&went);
    }

    /// Keep what refers to sheets on the same sheets after they moved between ids.
    pub(crate) fn follow_sheets(&mut self, went: &std::collections::BTreeMap<SheetId, SheetId>) {
        let follow = |s: SheetId| went.get(&s).copied().unwrap_or(s);
        self.drawing.view.active_sheet = self.drawing.view.active_sheet.map(follow);
        self.drawing.view.trace = self.drawing.view.trace.map(follow);
        self.drawing.add_view_on = self.drawing.add_view_on.map(follow);
        self.follow_entered(follow);
        if let Some(e) = &mut self.drawing.title_block_editor {
            e.follow_sheet(follow);
        }
        if let Some(left) = &mut self.drawing.view.left_sheet {
            left.sheet = follow(left.sheet);
        }
        let list = &mut self.drawing.sheets_list;
        list.picked = list.picked.iter().map(|s| follow(*s)).collect();
        list.anchor = list.anchor.map(follow);
        let v = &mut self.drawing.view;
        if let Some((sheet, _)) = &mut v.view_set {
            *sheet = follow(*sheet);
        }
        if let Some(set) = &mut v.anno_set {
            set.sheet = follow(set.sheet);
        }
        self.drawing.pdf_left_out = self
            .drawing
            .pdf_left_out
            .iter()
            .map(|s| follow(*s))
            .collect();
    }

    /// After an undo or redo: sheets move between ids when they are put in another order or
    /// group, or one is added before them, and a step back moves them again. What refers to a
    /// sheet of `was`, the drawing before the step, goes on referring to it, wherever it went.
    pub(crate) fn follow_stepped_sheets(&mut self, was: &drift_core::Document) {
        let doc = &self.drawing.editor.doc;
        // (Its group is what the step may have changed.)
        let same = |a: &Sheet, b: &Sheet| {
            let but_group = |s: &Sheet| Sheet {
                set_group: String::new(),
                ..s.clone()
            };
            a == b || a.name == b.name && but_group(a) == but_group(b)
        };
        // (Sheets only given other numbers are where they were, however alike they are.)
        let but_number = |s: &Sheet| {
            let mut s = s.clone();
            s.fields.number.clear();
            s
        };
        let renumbered = was.sheets().count() == doc.sheets().count()
            && was.sheets().all(|(id, s)| {
                let now = doc.sheet(id);
                now.is_some_and(|now| now == s || but_number(now) == but_number(s))
            });
        if renumbered {
            return;
        }
        let mut went = std::collections::BTreeMap::new();
        for (id, s) in was.sheets() {
            if doc.sheet(id).is_some_and(|now| same(now, s)) {
                continue;
            }
            // (Changed where it is, not moved: no other sheet is what it was.)
            let mut there = doc
                .sheets()
                .filter(|(_, now)| same(now, s))
                .map(|(to, _)| to);
            if let (Some(to), None) = (there.next(), there.next()) {
                went.insert(id, to);
            }
        }
        if !went.is_empty() {
            self.follow_sheets(&went);
        }
    }

    /// The views on the sheet shown, as they are before an undo or redo (see
    /// [`Self::follow_stepped_views`]).
    pub(crate) fn views_followed(&self) -> Option<(SheetId, Vec<drift_core::Viewport>)> {
        let id = self.current_sheet()?;
        Some((id, self.drawing.editor.doc.sheet(id)?.viewports.clone()))
    }

    /// After an undo or redo: a step that put the sheet's views in another order (View to
    /// front, View to back) moved them between places, and the views picked are picked by
    /// place. The ones picked before the step (`was`) are picked still, wherever they went.
    /// A step that placed or removed a view leaves the pick where it is.
    pub(crate) fn follow_stepped_views(
        &mut self,
        was: Option<(SheetId, Vec<drift_core::Viewport>)>,
    ) {
        let Some((id, was)) = was else {
            return;
        };
        let Some(now) = self.drawing.editor.doc.sheet(id).map(|s| &s.viewports) else {
            return;
        };
        if now.len() != was.len() {
            return;
        }
        // Where each went: the one with its id, else (the step gave or took the ids) the
        // first one left that is the same but for its id and number.
        let mut taken = std::collections::BTreeSet::new();
        let mut to: Vec<Option<usize>> = was
            .iter()
            .map(|p| {
                let k = now.iter().position(|q| p.id.is_some() && q.id == p.id)?;
                taken.insert(k);
                Some(k)
            })
            .collect();
        for (t, p) in to.iter_mut().zip(&was) {
            if t.is_some() {
                continue;
            }
            let like = |q: &drift_core::Viewport| {
                q.view == p.view
                    && q.at == p.at
                    && q.title == p.title
                    && q.border == p.border
                    && q.caption == p.caption
                    && q.framing == p.framing
                    && (q.colours, q.halftone, q.clear, q.turn)
                        == (p.colours, p.halftone, p.clear, p.turn)
            };
            let k = (0..now.len()).find(|k| !taken.contains(k) && now.get(*k).is_some_and(like));
            if let Some(k) = k {
                taken.insert(k);
                *t = Some(k);
            }
        }
        let Some(to) = to.into_iter().collect::<Option<Vec<usize>>>() else {
            return;
        };
        if to.iter().enumerate().all(|(from, to)| from == *to) {
            return;
        }
        let moved = |i: usize| to.get(i).copied();
        let v = &mut self.drawing.view;
        v.sheet_view = moved(v.sheet_view).unwrap_or(v.sheet_view);
        v.align_with = v.align_with.and_then(moved);
        if let Some((sheet, set)) = &mut v.view_set
            && *sheet == id
        {
            *set = set.iter().filter_map(|i| moved(*i)).collect();
        }
    }

    /// A copy of a sheet, right after it and numbered after it: its paper, title block and
    /// fields, without its revisions. With `views`, it gets copies of the views (each its own
    /// view, to change apart from the first); without, it starts empty.
    pub(crate) fn duplicate_sheet(&mut self, id: SheetId, views: bool) {
        let doc = &self.drawing.editor.doc;
        let Some(mut sheet) = doc.sheet(id).cloned() else {
            return;
        };
        let at = doc.sheets().position(|(s, _)| s == id).unwrap_or(0);
        let number = free_sheet_number(doc, Some(&sheet.fields.number));
        sheet.fields.number = number;
        sheet.name = format!("{} copy", sheet.name.trim());
        sheet.revisions.clear();
        // (And no clouds, which are round what they changed.)
        sheet
            .annotations
            .retain(|_, a| !matches!(a, drift_core::SheetAnnotation::Cloud(_)));
        self.drawing.editor.doc.begin();
        if views {
            let mut copies = std::collections::BTreeMap::new();
            let mut placed = std::collections::BTreeMap::new();
            for port in &mut sheet.viewports {
                if let Some(mut v) = self.drawing.editor.doc.view(port.view).cloned() {
                    v.name = format!("{} copy", v.title());
                    let copy = self.drawing.editor.doc.add_view(v);
                    copies.insert(port.view, copy);
                    placed.extend(port.id.map(|p| (p, copy)));
                    port.view = copy;
                }
            }
            // A note that reads one of the views reads its copy. (The placement it names, if
            // it does, is the copy's once the sheet is added; one on another sheet stays.)
            for a in sheet.annotations.values_mut() {
                if let drift_core::SheetAnnotation::Note { reads: Some(r), .. } = a {
                    let copy = match &r.port {
                        Some(port) => placed.get(port),
                        None => copies.get(&r.view),
                    };
                    r.view = copy.copied().unwrap_or(r.view);
                }
            }
            // A detail's copy is called out from the copy of its parent, under a letter of
            // its own.
            for copy in copies.values() {
                let doc = &mut self.drawing.editor.doc;
                let label = doc.next_detail_label();
                if let Some(mut v) = doc.view(*copy).cloned()
                    && let Some(d) = &mut v.detail
                {
                    if v.name == format!("{} copy", drift_core::Detail::name(&d.label)) {
                        v.name = drift_core::Detail::name(&label);
                    }
                    d.parent = d.parent.and_then(|p| copies.get(&p).copied());
                    d.label = label;
                    doc.set_view(*copy, v);
                }
            }
        } else {
            sheet.viewports.clear();
        }
        let new = self.drawing.editor.doc.add_sheet(sheet);
        let went = self.drawing.editor.doc.move_sheet(new, at + 1);
        self.drawing.editor.commit("Duplicate sheet");
        self.follow_sheets(&went);
        self.show_sheet(Some(went.get(&new).copied().unwrap_or(new)));
        self.drawing.view.sheet_view = 0;
        self.drawing.view.sheet_pick = SheetPick::Paper;
    }

    /// Delete a sheet; the canvas goes back to the model if none are left.
    pub(crate) fn delete_sheet(&mut self, id: SheetId) {
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.remove_sheet(id);
        self.drawing.editor.commit("Delete sheet");
        if self.drawing.view.active_sheet == Some(id) {
            self.drawing.view.active_sheet = None;
        }
        if self.drawing.view.trace == Some(id) {
            self.drawing.view.trace = None;
            self.drawing.trace_cache = None;
        }
        if self.drawing.editor.doc.sheets().next().is_none() {
            self.drawing.view.sheet_preview = false;
        }
    }

    /// The rail while a sheet is shown: what can be done on paper, as icon tiles or (with
    /// `names`) as rows with names and keys, like the model's rail. `edge` is the rail's right
    /// edge, where the tooltips start.
    pub(crate) fn sheet_rail(&mut self, ui: &mut egui::Ui, names: bool, edge: f32) {
        use crate::app::rail;
        ui.spacing_mut().item_spacing.y = 0.0;
        if names {
            ui.add_space(2.0);
            let color = theme::neutrals(ui.visuals().dark_mode).secondary;
            theme::caps_header_in(ui, "Sheet", color);
            ui.add_space(2.0);
        }
        let place = |ui: &mut egui::Ui,
                     selected: bool,
                     label: &str,
                     key: &str,
                     hint: &str,
                     icon: Result<Glyph, ToolKind>| {
            rail::own_button(ui, names, edge, selected, label, key, hint, icon)
        };
        let kind = self.tool.kind();
        let on_tool = self.sheet_tool();
        let calling_out = self.drawing.view.detail_draft.is_some();
        let drawing = self.paper_tool();
        if place(
            ui,
            !on_tool && !calling_out && drawing.is_none(),
            "Select",
            "S",
            "Pick a view, a note, a dimension, a table, a line, a fill or the paper; drag a \
             view, a note's text, a dimension's label, a table, a line or a fill to move it",
            Err(ToolKind::Select),
        ) {
            self.set_tool(ToolKind::Select);
        }
        // The annotation tools that work on paper: what they make is this sheet's own.
        for (tool, name, key, hint) in [
            (
                ToolKind::Note,
                "Note",
                "N",
                "A note on this sheet: click the paper for its text, or geometry inside a \
                 view first for a leader tied to it. It shows only on this sheet",
            ),
            (
                ToolKind::Dimension,
                "Dimension",
                "D",
                "A dimension on this sheet: click a line, circle or arc inside a view, or \
                 two points, then where it goes. It reads the model's true size at any \
                 view scale and never holds the geometry",
            ),
        ] {
            let on = kind == tool && self.keynote_in_hand().is_none();
            if place(ui, on, name, key, hint, Err(tool)) {
                self.set_tool(tool);
            }
        }
        let top = ui.cursor().top();
        if place(
            ui,
            self.keynote_in_hand().is_some(),
            "Keynote",
            "",
            "A numbered note from the drawing's list of keynotes: choose one, click what it is \
             about, then where it goes",
            Ok(Glyph::Keynote),
        ) {
            let at = egui::pos2(edge + 6.0, top);
            self.open_keynote_picker(at, crate::app::keynotes_ui::PickFor::Place);
        }
        // Linework on the paper itself: this sheet's own, tied to nothing in the model.
        for tool in crate::app::sheet_draw::PaperTool::ALL {
            let on = drawing == Some(tool);
            if place(
                ui,
                on,
                tool.label(),
                tool.key(),
                tool.tip(),
                Err(tool.icon().unwrap_or(ToolKind::Line)),
            ) && let Some(id) = self.current_sheet()
            {
                self.start_paper_draw(id, tool);
            }
        }
        self.symbol_button(ui, names, edge);
        self.table_button(ui, names, edge);
        let cloud = crate::app::sheet_draw::PaperTool::Cloud;
        if place(
            ui,
            drawing == Some(cloud),
            cloud.label(),
            "",
            cloud.tip(),
            Ok(cloud.glyph()),
        ) && let Some(id) = self.current_sheet()
        {
            self.start_paper_draw(id, cloud);
        }
        if place(
            ui,
            false,
            "Add view",
            "V",
            "Drag a rectangle round what the view shows, in the model; it goes in the Views \
             list, to drag onto a sheet",
            Ok(Glyph::AddView),
        ) && let Some(id) = self.current_sheet()
        {
            self.start_add_view(id);
        }
        if place(
            ui,
            calling_out,
            "Detail view",
            "Shift+V",
            "Circle or box part of a view on this sheet, then click where its enlarged detail goes. \
             The outline and its letter stay tied to the detail",
            Ok(Glyph::DetailView),
        ) && let Some(id) = self.current_sheet()
        {
            self.start_detail(id);
        }
        rail::back_group(ui, names, "Model");
        if place(
            ui,
            false,
            "Back to model",
            "",
            "Back to the model, to draw and edit",
            Ok(Glyph::Back),
        ) {
            self.show_sheet(None);
        }
        self.trace_rail(ui, names, edge);
    }

    /// Add view, from sheet `id`: the canvas shows the model with the View tool, to drag the
    /// view's crop; the view then goes in the Views list, picked, to drag onto a sheet (see
    /// [`Self::view_drawn`]). The canvas ends where it started: on that sheet if it was
    /// showing, else on the model.
    pub(crate) fn start_add_view(&mut self, id: SheetId) {
        // (From inside a view, the view is left for the model first.)
        self.end_entered(crate::app::enter_view::End::ToModel);
        self.drawing.add_view_back_to_sheet =
            self.drawing.view.sheet_preview && self.drawing.view.active_sheet == Some(id);
        self.drawing.view.sheet_preview = false;
        self.set_tool(ToolKind::View);
        self.drawing.add_view_on = Some(id);
    }

    /// A view was just drawn with the View tool, for Add view: it is in the Views list,
    /// picked, and on no sheet; a view goes on a sheet only when dragged there from the list.
    /// The canvas goes back to the sheet if Add view was started there; from the model it
    /// stays on the model. Returns true if it was for Add view.
    pub(crate) fn view_drawn(&mut self, view: ViewId) -> bool {
        let Some(sheet) = self.drawing.add_view_on.take() else {
            return false;
        };
        self.set_tool(ToolKind::Select);
        self.drawing.picked_view = Some(view);
        let name = self
            .drawing
            .editor
            .doc
            .view(view)
            .map_or_else(|| "The view".to_owned(), |v| v.title().to_owned());
        self.status_next = Some(format!(
            "{name} is in the Views list: drag it onto a sheet to place it"
        ));
        if std::mem::take(&mut self.drawing.add_view_back_to_sheet) {
            self.show_sheet(Some(sheet));
            self.drawing.picked_view = Some(view);
            self.show_panel(crate::dock::Panel::Sheets);
        }
        true
    }

    /// While a view for a sheet is being drawn: what to do, at the top of the canvas.
    pub(crate) fn paint_add_view_prompt(&self, painter: &egui::Painter, map: &ScreenMap) {
        let Some(id) = self.drawing.add_view_on else {
            return;
        };
        let dark = painter.ctx().theme() == egui::Theme::Dark;
        let accent = theme::accent(dark);
        if self.drawing.editor.doc.sheet(id).is_none() {
            return;
        }
        let text = "New view: drag a rectangle round what it shows · Esc cancels".to_owned();
        let n = theme::neutrals(dark);
        let galley =
            painter.layout_no_wrap(text, egui::FontId::proportional(theme::size::BODY), n.text);
        let rect = map.rect;
        let at = egui::pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 12.0);
        let back = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(12.0, 6.0));
        painter.rect_filled(back, theme::radius::MENU, n.raised);
        painter.rect_stroke(
            back,
            theme::radius::MENU,
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
        painter.galley(at, galley, n.text);
    }

    /// The Inspector while a sheet is shown: the picked view, or the sheet itself.
    pub(crate) fn sheet_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.current_sheet() else {
            return;
        };
        let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let mut typing = false;
        let mut view = None;
        let label = sheet_label(&sheet);
        let mut remove_view = false;
        let mut delete = false;
        let mut whole = false;
        let mut bring = None;
        // (Align or Space, from the rows several picked views, or a view and notes, have.)
        let mut lined_up = None;
        // (What the picked view's title menu chose: it, the action.)
        let mut view_action = None;
        let mut swap = None;
        let placed = self.drawing.editor.doc.placed_views(&sheet);
        let pick = if placed.is_empty() {
            SheetPick::Paper
        } else {
            self.drawing.view.sheet_pick
        };
        let several = self.picked_views(&sheet);
        // One of the sheet's own annotations: its own Inspector (it writes the sheet itself).
        if self.drawing.view.sheet_pick == SheetPick::Annotation {
            let n = self.picked_sheet_annotations().len();
            if n > 1 {
                self.sheet_annotations_inspector(ui, &label);
                return;
            }
            if self.picked_sheet_annotation().is_some() {
                self.sheet_annotation_inspector(ui, &label);
                return;
            }
            // (It went: an undo, or its geometry was deleted.)
            self.drawing.view.sheet_pick = SheetPick::Paper;
            self.drawing.view.sheet_annotation = None;
        }
        let pick = if pick == SheetPick::Annotation {
            SheetPick::Paper
        } else {
            pick
        };
        match pick {
            // Several views: what they are, and what can be done with them all.
            SheetPick::View if several.len() > 1 => {
                let names: Vec<&str> = several.iter().map(|i| placed[*i].title()).collect();
                crate::app::panels::title(
                    ui,
                    None,
                    &format!("{} views", several.len()),
                    &format!("On {label}"),
                );
                ui.label(egui::RichText::new(names.join(", ")).weak());
                ui.label(
                    egui::RichText::new(
                        "Drag one to move them all; the arrow keys nudge them. Shift-click \
                         one to leave it out.",
                    )
                    .small()
                    .weak(),
                );
                let mut theirs: Vec<_> = several.iter().map(|i| placed[*i].id).collect();
                theirs.sort();
                theirs.dedup();
                self.view_template_row(ui, &theirs);
                lined_up = self.sheet_align_rows(ui);
                ui.add_space(16.0);
                remove_view = theme::danger_button(ui, "Remove from sheet")
                    .on_hover_text("Take the picked views off this sheet (they stay in the model)")
                    .clicked();
                if theme::danger_button(ui, "Delete views\u{2026}")
                    .on_hover_text("Delete the picked views from the model and every sheet")
                    .clicked()
                {
                    self.drawing.confirm_delete_set = true;
                }
            }
            SheetPick::View => {
                let index = self.current_view(&sheet).min(placed.len() - 1);
                let v = &placed[index];
                // Where it is: this sheet, and the others that show it too.
                let doc = &self.drawing.editor.doc;
                let elsewhere: Vec<String> = doc
                    .sheets_showing(v.id)
                    .into_iter()
                    .filter(|s| *s != id)
                    .filter_map(|s| doc.sheet(s).map(sheet_label))
                    .collect();
                let detail = if elsewhere.is_empty() {
                    label.clone()
                } else {
                    format!("{label} · also on {}", elsewhere.join(", "))
                };
                // Its actions, in the title's menu (the one list every menu of a view
                // shows): the panel below is all settings.
                let actions = crate::app::sheets_ui::ViewActions {
                    templates: self.template_choices(&[v.id]),
                    frame: v.detail.is_none(),
                    turn: true,
                    detail: true,
                    zoom: true,
                    duplicate: true,
                    moves: doc
                        .sheets()
                        .filter(|(s, _)| *s != id)
                        .map(|(s, sh)| (s, sheet_label(sh)))
                        .collect(),
                    remove: true,
                    delete: Some(true),
                    ..Default::default()
                };
                let mut chose = None;
                crate::app::panels::title_with_actions(
                    ui,
                    crate::icons::Glyph::View,
                    v.title(),
                    &detail,
                    "View actions",
                    &mut |ui| {
                        if let Some(a) = crate::app::sheets_ui::view_actions(ui, &actions) {
                            chose = Some(a);
                        }
                    },
                );
                view_action = chose.map(|a| (v.id, a));
                typing |= self.views_section(ui, &sheet, &mut view, &mut swap);
                // (With notes picked too: line them up with it, space them with it.)
                lined_up = self.sheet_align_rows(ui);
                // The model's notes and dimensions this view shows, onto the sheet. They
                // are laid out for the annotation scale (#426): a view at another scale leaves
                // them off and offers to bring them on, where they are in the model.
                let count = self.view_annotation_count();
                let drawing_scale = self.drawing.editor.doc.draft_style().scale;
                let imperial = self.imperial();
                let laid_out = drift_core::sheets::scale_label(drawing_scale, imperial);
                let here = drift_core::sheets::scale_label(v.scale, imperial);
                let off_scale = self.view_off_scale(v);
                let crowds = (v.dimensions || v.notes)
                    && !drift_core::sheets::same_scale(v.scale, drawing_scale);
                if count > 0 {
                    use drift_edit::sheet_annotations::ToSheet;
                    ui.add_space(12.0);
                    theme::caps_header(ui, "Model annotations");
                    let text = if off_scale {
                        format!(
                            "The model's notes and dimensions are laid out for the \
                             annotation scale, {laid_out}; this view is {here}, so it leaves \
                             its {count} off. Bring them onto the sheet to make them its own, \
                             where they are in the model, to tidy for this view."
                        )
                    } else if crowds {
                        format!(
                            "This view shows {count} of the model's notes and dimensions, \
                             laid out for the annotation scale, {laid_out}. At {here} they may \
                             crowd or spread: on the sheet they become its own, where they are \
                             in the model, to tidy for this view, and off the other views."
                        )
                    } else {
                        format!(
                            "This view shows {count} of the model's notes and dimensions. On \
                             the sheet they become its own: placed for this sheet, and off \
                             the other views."
                        )
                    };
                    ui.label(egui::RichText::new(text).small().weak());
                    if off_scale {
                        if ui
                            .button("Bring onto sheet")
                            .on_hover_text(
                                "Each gets a copy that is this sheet's own, where it is in \
                                 the model (text and arrows at their paper size); the model \
                                 keeps its own",
                            )
                            .clicked()
                        {
                            bring = Some(ToSheet::Copy);
                        }
                    } else {
                        ui.horizontal(|ui| {
                            if ui
                                .button("Move onto sheet")
                                .on_hover_text(
                                    "Each becomes this sheet's own, where it is in the model, \
                                     and leaves the model. A dimension that drives the \
                                     geometry stays in the model and stops printing in this \
                                     view. Right-click one in the view to move it alone",
                                )
                                .clicked()
                            {
                                bring = Some(ToSheet::Move);
                            }
                            if ui
                                .button("Bring onto sheet")
                                .on_hover_text(
                                    "Each gets a copy that is this sheet's own; the model \
                                     keeps its own, which still prints in this view",
                                )
                                .clicked()
                            {
                                bring = Some(ToSheet::Copy);
                            }
                        });
                    }
                }
            }
            SheetPick::Paper | SheetPick::Annotation => {
                let views = placed.len();
                crate::app::panels::title(
                    ui,
                    None,
                    &label,
                    &format!("{views} view{}", if views == 1 { "" } else { "s" }),
                );
                // An empty sheet: how views get onto it, and one click for the whole drawing.
                if views == 0 {
                    ui.label(
                        egui::RichText::new(
                            "No views yet: drag one from the Views list in the Sheets panel, \
                             or press V to draw one round part of the model.",
                        )
                        .weak(),
                    );
                    if ui
                        .button("Add a view of the whole drawing")
                        .on_hover_text("A new view of everything drawn, filling the sheet")
                        .clicked()
                    {
                        whole = true;
                    }
                    ui.add_space(8.0);
                }
                // How it is set up, in a line; the settings are in the dialog (#662).
                ui.label(crate::app::sheet_setup::sheet_summary(&sheet));
                ui.add_space(2.0);
                if ui
                    .button("Sheet setup…")
                    .on_hover_text(
                        "The sheet's number and name, paper, plot style, title block and \
                         revisions",
                    )
                    .clicked()
                {
                    self.open_shown_sheet_setup(ui.ctx());
                }
                ui.add_space(16.0);
                let label = if sheet.viewports.is_empty() {
                    "Delete sheet"
                } else {
                    "Delete sheet\u{2026}"
                };
                delete = theme::danger_button(ui, label).clicked();
            }
        }
        self.update_sheet(id, sheet, view, typing);
        self.write_chosen_placement();
        // (After the sheet's own fields are written: this changes the sheet too.)
        if let Some(how) = bring {
            self.bring_view_annotations(how);
        }
        if let Some(command) = lined_up {
            let ctx = ui.ctx().clone();
            self.run_command(&ctx, command);
        }
        // (After the view's own edits are written: this changes which view the sheet shows.)
        if let Some(to) = swap
            && let Some(index) = self
                .drawing
                .editor
                .doc
                .sheet(id)
                .map(|s| self.current_view(s))
        {
            self.swap_placed_view(id, index, to);
        }
        if remove_view {
            self.remove_picked_views(id);
            self.drawing.view.sheet_pick = SheetPick::Paper;
        }
        if let Some((v, a)) = view_action {
            self.run_view_action(v, Some(id), a);
        }
        if whole {
            self.add_whole_view(id);
        }
        if delete {
            self.request_delete_sheet(id);
        }
        ui.add_space(10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_numbers_count_on() {
        assert_eq!(next_sheet_number(None), "A-101");
        assert_eq!(next_sheet_number(Some("A-101")), "A-102");
        assert_eq!(next_sheet_number(Some("S-09")), "S-10");
        assert_eq!(next_sheet_number(Some("DR-001")), "DR-002");
        assert_eq!(next_sheet_number(Some("Cover")), "Cover-2");
    }

    #[test]
    fn a_free_spot_is_clear_of_a_title_wherever_it_is() {
        let b = |x: f64, y: f64, w: f64, h: f64| Bounds {
            min: DVec2::new(x, y),
            max: DVec2::new(x + w, y + h),
        };
        let (area, size) = (b(0.0, 0.0, 300.0, 200.0), DVec2::new(80.0, 40.0));
        // Something across the sheet from 100 to 120 up.
        let taken = [b(0.0, 100.0, 300.0, 20.0)];
        let usual = free_spot(area, size, None, &taken, 6.0).unwrap();
        assert!(
            usual.y > 120.0,
            "over it, with room for a usual title: {usual:?}"
        );
        // A title 40 mm under its frame would be on it: the spot is where both are clear.
        let title = b(-40.0, -80.0, 30.0, 20.0);
        let at = free_spot(area, size, Some(title), &taken, 6.0);
        for part in at.iter().flat_map(|at| {
            [b(-40.0, -20.0, 80.0, 40.0), title].map(|p| Bounds {
                min: p.min + *at,
                max: p.max + *at,
            })
        }) {
            assert!(!part.intersects(&taken[0]) && area.contains(&part));
        }
        assert!(at.is_some_and(|at| at != usual), "{at:?}");
    }
}
