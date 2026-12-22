//! Lining up what is picked on a sheet: its views and its notes, together. Edges or middles
//! put in line with the main pick's, and three or more spaced evenly between the outermost
//! two: once, one undo step each. (A sheet's dimensions line up by their own lines:
//! [`crate::app::dim_align`].)

use drift_core::{Bounds, DVec2, PlacedView, Sheet, SheetAnnotation, SheetAnnotationId, SheetId};
use drift_edit::distribute::Axis;
use drift_edit::sheet_copies::moved_whole;

use crate::app::sheet_editor::SheetPick;
use crate::app::sheets_ui::{ViewGrip, dragged_view};
use crate::app::view_align::{AlignTo, align_boxes, distribute_boxes};
use crate::commands::{Command, Even, When};
use crate::sheet_notes::SheetLayout;
use crate::*;

/// Something picked on a sheet that has a box on the paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    /// A view, by its place on the sheet.
    View(usize),
    Note(SheetAnnotationId),
}

/// The fewest picks that can be lined up, and that can be spaced.
const FEWEST: (usize, usize) = (2, 3);

/// A note's box on the paper: its text as laid out (`layout`, on `paper`), or just where it
/// is while it has no text.
fn note_box(at: DVec2, layout: Option<&SheetLayout>, paper: &crate::overlay::ScreenMap) -> Bounds {
    match layout.and_then(SheetLayout::text_rect) {
        Some(rect) => {
            let mut b = Bounds::from_point(paper.to_world(rect.min));
            b.include(paper.to_world(rect.max));
            b
        }
        None => Bounds::from_point(at),
    }
}

/// The view all of a note's leaders point through, if they all point through one: the note
/// belongs to that view, and goes where it goes.
fn view_of_note(sheet: &Sheet, a: &SheetAnnotation) -> Option<usize> {
    let SheetAnnotation::Note { leaders, .. } = a else {
        return None;
    };
    let mut views = leaders
        .iter()
        .map(|l| l.port.and_then(|p| sheet.port(p)).map(|(i, _)| i));
    let first = views.next()??;
    views.all(|v| v == Some(first)).then_some(first)
}

impl DriftApp {
    /// The views and notes picked on the sheet shown, the main pick first: the view clicked
    /// last, or with no view picked the note the Inspector shows.
    fn sheet_items(&self) -> Option<(SheetId, Vec<Item>)> {
        if !self.drawing.view.sheet_preview {
            return None;
        }
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        let is_note = |a: &SheetAnnotationId| {
            matches!(sheet.annotations.get(a), Some(SheetAnnotation::Note { .. }))
        };
        let views = self.picked_views(sheet);
        let current = (self.drawing.view.sheet_pick == SheetPick::View)
            .then(|| self.current_view(sheet))
            .filter(|i| views.contains(i));
        let shown = self.picked_sheet_annotation().map(|(_, a)| a);
        let notes = self.picked_sheet_annotations();
        let items = current
            .into_iter()
            .chain(views.iter().copied().filter(|i| Some(*i) != current))
            .map(Item::View)
            .chain(
                shown
                    .into_iter()
                    .chain(notes.iter().copied().filter(|a| Some(*a) != shown))
                    .filter(is_note)
                    .map(Item::Note),
            )
            .collect();
        Some((id, items))
    }

    /// Whether what is picked on the sheet shown can be lined up (two or more views and
    /// notes), and spaced evenly (three or more).
    pub(crate) fn can_align_on_sheet(&self) -> (bool, bool) {
        let n = self.sheet_items().map_or(0, |(_, items)| items.len());
        (n >= FEWEST.0, n >= FEWEST.1)
    }

    /// The picked views and notes with their boxes on the paper, the main pick first.
    fn sheet_item_boxes(&self, ctx: &egui::Context) -> Option<(SheetId, Vec<(Item, Bounds)>)> {
        let (id, items) = self.sheet_items()?;
        let doc = &self.drawing.editor.doc;
        let sheet = doc.sheet(id)?;
        let views = doc.placed_views(sheet);
        let layouts = self.sheet_layouts(ctx, sheet);
        let paper = self.paper_map(self.drawing.view.canvas_rect);
        let boxes = items
            .into_iter()
            .filter_map(|item| {
                let b = match item {
                    Item::View(i) => views.get(i)?.frame.bounds(),
                    Item::Note(a) => match sheet.annotations.get(&a)? {
                        SheetAnnotation::Note { at, .. } => {
                            note_box(*at, layouts.iter().find(|l| l.id == a), &paper)
                        }
                        SheetAnnotation::Dimension { .. } => return None,
                    },
                };
                Some((item, b))
            })
            .collect();
        Some((id, boxes))
    }

    /// Move each of `items` on sheet `id` by its shift, as one undo step named `label`. A
    /// note that belongs to a view that moves (all its leaders point into it) and isn't
    /// picked itself goes along, as when the view is dragged. False if nothing had to move.
    fn move_sheet_items(&mut self, id: SheetId, items: &[(Item, DVec2)], label: &str) -> bool {
        // (Less than this on the paper is no move: a thousandth of a micron.)
        let moves = |by: &DVec2| by.abs().max_element() > 1e-9;
        let doc = &self.drawing.editor.doc;
        let Some(sheet) = doc.sheet(id) else {
            return false;
        };
        let placed = doc.placed_views(sheet);
        let views: Vec<(usize, PlacedView)> = items
            .iter()
            .filter(|(_, by)| moves(by))
            .filter_map(|(item, by)| match item {
                Item::View(i) => Some((*i, dragged_view(placed.get(*i)?, ViewGrip::Move, *by))),
                Item::Note(_) => None,
            })
            .collect();
        let shift_of = |item: Item| items.iter().find(|(i, _)| *i == item).map(|(_, by)| *by);
        let notes: Vec<(SheetAnnotationId, SheetAnnotation)> = sheet
            .annotations
            .iter()
            .filter_map(|(a, was)| {
                let by = shift_of(Item::Note(*a))
                    .or_else(|| shift_of(Item::View(view_of_note(sheet, was)?)))
                    .filter(moves)?;
                Some((*a, moved_whole(was, by, None)))
            })
            .collect();
        if views.is_empty() && notes.is_empty() {
            return false;
        }
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        for (i, view) in &views {
            doc.set_placed_view(id, *i, view);
        }
        for (a, note) in notes {
            // (Refused only past the furthest a paper number may be: it stays.)
            let _ = doc.set_sheet_annotation(id, a, note);
        }
        self.drawing.editor.commit(label);
        true
    }

    /// Put the picked views' and notes' edges (or middles) in line with the main pick's,
    /// which stays. One undo step; says what they were lined up with.
    pub(crate) fn align_on_sheet(&mut self, ctx: &egui::Context, how: AlignTo, now: f64) {
        let Some((id, boxes)) = self
            .sheet_item_boxes(ctx)
            .filter(|(_, b)| b.len() >= FEWEST.0)
        else {
            self.set_status(When::AlignableOnSheet.reason().into(), true, now);
            return;
        };
        // (A move in hand is given up first: its transaction is still open.)
        self.abort_operation();
        let only: Vec<Bounds> = boxes.iter().map(|(_, b)| *b).collect();
        let shifts = align_boxes(&only, 0, how);
        let items: Vec<(Item, DVec2)> = boxes.iter().map(|(i, _)| *i).zip(shifts).collect();
        let with = self.sheet_item_name(id, boxes[0].0);
        let text = if self.move_sheet_items(id, &items, "Align on sheet") {
            format!("Lined up with {with}")
        } else {
            format!("Already in line with {with}")
        };
        self.set_status(text, false, now);
    }

    /// Space the picked views and notes evenly between the outermost two, across the page
    /// or down it, by their middles or with equal gaps. One undo step, or says why not.
    pub(crate) fn space_on_sheet(&mut self, ctx: &egui::Context, axis: Axis, even: Even, now: f64) {
        let Some((id, boxes)) = self
            .sheet_item_boxes(ctx)
            .filter(|(_, b)| b.len() >= FEWEST.1)
        else {
            self.set_status(When::SpaceableOnSheet.reason().into(), true, now);
            return;
        };
        self.abort_operation();
        let only: Vec<Bounds> = boxes.iter().map(|(_, b)| *b).collect();
        let Some(shifts) = distribute_boxes(&only, axis, even) else {
            let why = "Can't space them: with equal gaps they would pass each other. Space \
                       their centers instead";
            self.set_status(why.into(), true, now);
            return;
        };
        let items: Vec<(Item, DVec2)> = boxes.iter().map(|(i, _)| *i).zip(shifts).collect();
        if !self.move_sheet_items(id, &items, "Space on sheet") {
            self.set_status("Already even".into(), false, now);
        }
    }

    /// What a picked view or note is called, in a sentence.
    fn sheet_item_name(&self, id: SheetId, item: Item) -> String {
        let doc = &self.drawing.editor.doc;
        let Some(sheet) = doc.sheet(id) else {
            return String::new();
        };
        match item {
            Item::View(i) => match doc.placed_views(sheet).get(i) {
                Some(v) => format!("view {} {}", i + 1, v.title()),
                None => "the view".into(),
            },
            Item::Note(a) => match sheet.annotations.get(&a) {
                Some(SheetAnnotation::Note { text, .. }) if !text.trim().is_empty() => {
                    let line = text.trim().lines().next().unwrap_or_default();
                    format!("the note \u{201c}{}\u{201d}", theme::shortened(line, 24))
                }
                _ => "the note".into(),
            },
        }
    }

    /// Align on sheet and Space on sheet, as two submenus.
    pub(crate) fn sheet_align_menus(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Align on sheet", |ui| {
            let items: Vec<Option<Command>> = AlignTo::FRAMES
                .iter()
                .enumerate()
                .flat_map(|(k, (how, ..))| {
                    // (Across the page, then up and down it.)
                    let rule = (k == 3).then_some(None);
                    rule.into_iter().chain([Some(Command::AlignOnSheet(*how))])
                })
                .collect();
            self.command_items(ui, &items);
        });
        ui.menu_button("Space on sheet", |ui| {
            let even = |axis, even| Some(Command::SpaceOnSheet(axis, even));
            self.command_items(
                ui,
                &[
                    even(Axis::Horizontal, Even::Centers),
                    even(Axis::Vertical, Even::Centers),
                    None,
                    even(Axis::Horizontal, Even::Gaps),
                    even(Axis::Vertical, Even::Gaps),
                ],
            );
        });
    }

    /// The Inspector's rows for several things picked on a sheet: line them up, space them.
    /// The command a click chose, for running once the Inspector has written what it shows.
    pub(crate) fn sheet_align_rows(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        let (align, space) = self.can_align_on_sheet();
        if !align {
            return None;
        }
        let mut chose = None;
        ui.add_space(12.0);
        theme::caps_header(ui, "Align");
        ui.horizontal_wrapped(|ui| {
            for (how, label, hint) in AlignTo::FRAMES {
                if ui
                    .add(egui::Button::new(label).small())
                    .on_hover_text(hint)
                    .clicked()
                {
                    chose = Some(Command::AlignOnSheet(how));
                }
            }
        });
        ui.label(
            egui::RichText::new(
                "The view clicked last stays (with only notes picked, the first one).",
            )
            .small()
            .weak(),
        );
        ui.add_space(8.0);
        theme::caps_header(ui, "Space evenly");
        ui.horizontal_wrapped(|ui| {
            for (axis, even, label, hint) in [
                (
                    Axis::Horizontal,
                    Even::Gaps,
                    "Across",
                    "Equal gaps between them, from the leftmost to the rightmost",
                ),
                (
                    Axis::Vertical,
                    Even::Gaps,
                    "Down",
                    "Equal gaps between them, from the topmost to the bottommost",
                ),
                (
                    Axis::Horizontal,
                    Even::Centers,
                    "Centers across",
                    "Their middles evenly apart, from the leftmost to the rightmost",
                ),
                (
                    Axis::Vertical,
                    Even::Centers,
                    "Centers down",
                    "Their middles evenly apart, from the topmost to the bottommost",
                ),
            ] {
                if ui
                    .add_enabled(space, egui::Button::new(label).small())
                    .on_hover_text(hint)
                    .on_disabled_hover_text(When::SpaceableOnSheet.reason())
                    .clicked()
                {
                    chose = Some(Command::SpaceOnSheet(axis, even));
                }
            }
        });
        chose
    }
}
