//! Lining up what is picked on a sheet: its views and its notes, together. Edges or middles
//! put in line with the main pick's, and three or more spaced evenly between the outermost
//! two: once, one undo step each. (A sheet's dimensions line up by their own lines:
//! [`crate::app::dim_align`].)

use drift_core::{Bounds, DVec2, PlacedView, Sheet, SheetAnnotation, SheetAnnotationId, SheetId};
use drift_edit::distribute::Axis;
use drift_edit::sheet_copies::moved_whole;

use crate::app::sheet_editor::SheetPick;
use crate::app::sheet_select::note_views;
use crate::app::sheets_ui::{ViewGrip, contain_set, dragged_view};
use crate::app::view_align::{AlignTo, align_boxes, distribute_boxes};
use crate::commands::{Command, Even, When};
use crate::sheet_notes::SheetLayout;
use crate::*;

/// Something picked on a sheet that has a box on the paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    /// A view, by its place on the sheet.
    View(usize),
    /// A note, or a table.
    Note(SheetAnnotationId),
}

/// The fewest picks that can be lined up, and that can be spaced.
const FEWEST: (usize, usize) = (2, 3);
/// Why a view didn't go where it was sent.
pub(crate) const FIXED: &str = "What is locked or grouped stays where it is";
const HELD: &str = "a view can't leave the sheet's border, and one that fills the sheet stays";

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

/// Less than this on the paper is no move (mm): a thousandth of a micron.
const STILL: f64 = 1e-9;
/// How near, in screen pixels, a note's box is known: it is read back from where its text
/// was laid out on the screen, in single precision.
const NOTE_SLACK: f32 = 0.01;

/// `by` so far as a view with `frame` may go on `sheet`: one that fills the drawing area
/// stays (as it does under a drag), and any other stops at the border, as a drag and a
/// nudge stop it. Only along the axes it moves on (by more than `near`): a view lined up
/// across the page isn't pulled up or down it.
fn kept_on_sheet(sheet: &Sheet, frame: Bounds, by: DVec2, near: f64) -> DVec2 {
    if drift_draft::sheet::fills_drawing_area(sheet, frame) {
        return DVec2::ZERO;
    }
    let kept = contain_set(frame, sheet, by);
    DVec2::select(by.abs().cmpgt(DVec2::splat(near)), kept, DVec2::ZERO)
}

/// The sheet, what is picked on it with each one's box on the paper (the main pick first),
/// and how near on the paper counts as in place.
type Picked = (SheetId, Vec<(Item, Bounds)>, f64);

/// What a move of the picked things came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Moved {
    /// Something moved.
    any: bool,
    /// A view stopped short: at the sheet's border, or because it fills the sheet.
    held: bool,
    /// Something locked or grouped would have moved.
    fixed: bool,
}

impl DriftApp {
    /// The views and notes picked on the sheet shown, the main pick first: the view clicked
    /// last, or with no view picked the note picked first.
    fn sheet_items(&self) -> Option<(SheetId, Vec<Item>)> {
        if !self.drawing.view.sheet_preview {
            return None;
        }
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        let is_note = |a: &SheetAnnotationId| {
            let a = sheet.annotations.get(a);
            matches!(
                a,
                Some(SheetAnnotation::Note { .. } | SheetAnnotation::Table(_))
            )
        };
        let views = self.picked_views(sheet);
        let current = (self.drawing.view.sheet_pick == SheetPick::View)
            .then(|| self.current_view(sheet))
            .filter(|i| views.contains(i));
        let shown = self
            .first_picked_note()
            .or(self.picked_sheet_annotation().map(|(_, a)| a));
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

    /// The picked views and notes with their boxes on the paper, the main pick first, and
    /// how near on the paper counts as in place: next to nothing between views, and what the
    /// screen can tell once a note is among them.
    fn sheet_item_boxes(&self, ctx: &egui::Context) -> Option<Picked> {
        let (id, items) = self.sheet_items()?;
        let doc = &self.drawing.editor.doc;
        let sheet = doc.sheet(id)?;
        let views = doc.placed_views(sheet);
        let layouts = self.sheet_layouts(ctx, sheet);
        let paper = self.paper_map(self.drawing.view.canvas_rect);
        let boxes: Vec<(Item, Bounds)> = items
            .into_iter()
            .filter_map(|item| {
                let b = match item {
                    Item::View(i) => views.get(i)?.frame.bounds(),
                    Item::Note(a) => match sheet.annotations.get(&a)? {
                        SheetAnnotation::Note { at, .. } => {
                            note_box(*at, layouts.iter().find(|l| l.id == a), &paper)
                        }
                        SheetAnnotation::Table(t) => {
                            let on = crate::sheet_notes::SheetFields::at(doc, sheet, id)
                                .with_facts(self.drawing.view.facts.clone());
                            crate::sheet_tables::boxes(&on, t).outer
                        }
                        SheetAnnotation::Dimension { .. }
                        | SheetAnnotation::Line { .. }
                        | SheetAnnotation::Region { .. }
                        | SheetAnnotation::Symbol { .. }
                        | SheetAnnotation::Cloud(_) => {
                            return None;
                        }
                    },
                };
                Some((item, b))
            })
            .collect();
        let pixel = paper.to_world(egui::pos2(1.0, 0.0)) - paper.to_world(egui::pos2(0.0, 0.0));
        let near = if boxes.iter().any(|(item, _)| matches!(item, Item::Note(_))) {
            (pixel.length() * f64::from(NOTE_SLACK)).max(STILL)
        } else {
            STILL
        };
        Some((id, boxes, near))
    }

    /// The picked views and notes to line up or space, `fewest` or more of them, with
    /// anything in hand given up first; else says why not.
    fn sheet_boxes_to_move(
        &mut self,
        ctx: &egui::Context,
        fewest: usize,
        when: When,
        now: f64,
    ) -> Option<Picked> {
        if self
            .sheet_items()
            .is_none_or(|(_, items)| items.len() < fewest)
        {
            self.set_status(when.reason().into(), true, now);
            return None;
        }
        // A view being dragged holds a step open, which this would end up in (and close
        // under the drag): the arrow keys wait for it likewise.
        if self.drawing.view.view_drag.is_some() {
            self.set_status("Let go of the view first".into(), true, now);
            return None;
        }
        // (A note being dragged, or a tool at work, is given up first: its step is open, and
        // the note goes back to where its box is measured.)
        self.abort_operation();
        let found = self
            .sheet_item_boxes(ctx)
            .filter(|(_, boxes, _)| boxes.len() >= fewest);
        if found.is_none() {
            self.set_status(when.reason().into(), true, now);
        }
        found
    }

    /// Move each of `items` on sheet `id` by its shift, as one undo step named `label`; less
    /// than `near` is no move. A view goes no further than a drag would take it
    /// ([`kept_on_sheet`]). A note that belongs to views that move (all its leaders point
    /// into them, and they all go the same way) and isn't picked itself goes along, as when
    /// they are dragged. `None` if the step was refused and undone.
    fn move_sheet_items(
        &mut self,
        id: SheetId,
        items: &[(Item, DVec2)],
        near: f64,
        label: &str,
    ) -> Option<Moved> {
        let moves = |by: &DVec2| by.abs().max_element() > near;
        let doc = &self.drawing.editor.doc;
        let Some(sheet) = doc.sheet(id) else {
            return Some(Moved::default());
        };
        let placed = doc.placed_views(sheet);
        // What is locked or grouped keeps its place, and so does a note that is.
        let fast = |item: Item| {
            let item = match item {
                Item::View(i) => sheet.view_item(i),
                Item::Note(a) => Some(drift_core::SheetItem::Annotation(a)),
            };
            item.is_some_and(|i| sheet.group_of(i).is_some() || doc.stays_on_sheet(sheet, i))
        };
        let mut fixed = false;
        let mut held = false;
        // How far each really goes.
        let shifts: Vec<(Item, DVec2)> = items
            .iter()
            .map(|(item, by)| {
                let by = match item {
                    _ if fast(*item) => {
                        fixed |= moves(by);
                        DVec2::ZERO
                    }
                    Item::View(i) => placed.get(*i).map_or(DVec2::ZERO, |v| {
                        let kept = kept_on_sheet(sheet, v.frame.bounds(), *by, near);
                        held |= moves(&(kept - *by));
                        kept
                    }),
                    Item::Note(_) => *by,
                };
                (*item, if moves(&by) { by } else { DVec2::ZERO })
            })
            .collect();
        let shift_of = |item: Item| shifts.iter().find(|(i, _)| *i == item).map(|(_, by)| *by);
        let views: Vec<(usize, PlacedView)> = shifts
            .iter()
            .filter(|(_, by)| *by != DVec2::ZERO)
            .filter_map(|(item, by)| match item {
                Item::View(i) => Some((*i, dragged_view(placed.get(*i)?, ViewGrip::Move, *by))),
                Item::Note(_) => None,
            })
            .collect();
        let notes: Vec<(SheetAnnotationId, SheetAnnotation)> = sheet
            .annotations
            .iter()
            .filter_map(|(a, was)| {
                let by = shift_of(Item::Note(*a))
                    .or_else(|| {
                        // (A scale bar goes with its view, locked or not; no other does.)
                        let item = drift_core::SheetItem::Annotation(*a);
                        let bar = matches!(was, SheetAnnotation::Symbol { .. })
                            && sheet.group_of(item).is_none();
                        let through =
                            note_views(sheet, was).filter(|_| bar || !fast(Item::Note(*a)))?;
                        let mut each = through.iter().map(|i| shift_of(Item::View(*i)));
                        let first = each.next()??;
                        each.all(|by| by.is_some_and(|by| !moves(&(by - first))))
                            .then_some(first)
                    })
                    .filter(moves)?;
                Some((*a, moved_whole(was, by, Default::default())))
            })
            .collect();
        if views.is_empty() && notes.is_empty() {
            return Some(Moved {
                any: false,
                held,
                fixed,
            });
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
        // (A step that is refused is undone, and the editor says why.)
        self.drawing.editor.commit(label).then_some(Moved {
            any: true,
            held,
            fixed,
        })
    }

    /// Put the picked views' and notes' edges (or middles) in line with the main pick's,
    /// which stays. One undo step; says what they were lined up with.
    pub(crate) fn align_on_sheet(&mut self, ctx: &egui::Context, how: AlignTo, now: f64) {
        let fewest = FEWEST.0;
        let Some((id, boxes, near)) =
            self.sheet_boxes_to_move(ctx, fewest, When::AlignableOnSheet, now)
        else {
            return;
        };
        let Some((anchor, _)) = boxes.first() else {
            return;
        };
        let only: Vec<Bounds> = boxes.iter().map(|(_, b)| *b).collect();
        let shifts = align_boxes(&only, 0, how);
        let items: Vec<(Item, DVec2)> = boxes.iter().map(|(i, _)| *i).zip(shifts).collect();
        let with = self.sheet_item_name(id, *anchor);
        let Some(moved) = self.move_sheet_items(id, &items, near, "Align on sheet") else {
            return;
        };
        let text = match (moved.any, moved.held) {
            _ if moved.fixed && !moved.any => FIXED.to_owned(),
            (true, false) if moved.fixed => format!("Lined up with {with}. {FIXED}"),
            (true, false) => format!("Lined up with {with}"),
            (true, true) => format!("Lined up with {with}, as far as the sheet's border allows"),
            (false, true) => format!("Can't line them up with {with}: {HELD}"),
            (false, false) => format!("Already in line with {with}"),
        };
        self.set_status(text, !moved.any && (moved.held || moved.fixed), now);
    }

    /// Space the picked views and notes evenly between the outermost two, across the page
    /// or down it, by their middles or with equal gaps. One undo step, or says why not.
    pub(crate) fn space_on_sheet(&mut self, ctx: &egui::Context, axis: Axis, even: Even, now: f64) {
        let fewest = FEWEST.1;
        let Some((id, boxes, near)) =
            self.sheet_boxes_to_move(ctx, fewest, When::SpaceableOnSheet, now)
        else {
            return;
        };
        let only: Vec<Bounds> = boxes.iter().map(|(_, b)| *b).collect();
        let shifts = match distribute_boxes(&only, axis, even) {
            Ok(shifts) => shifts,
            Err(why) => {
                self.set_status(why, true, now);
                return;
            }
        };
        let items: Vec<(Item, DVec2)> = boxes.iter().map(|(i, _)| *i).zip(shifts).collect();
        let Some(moved) = self.move_sheet_items(id, &items, near, "Space on sheet") else {
            return;
        };
        match (moved.any, moved.held) {
            _ if moved.fixed => self.set_status(FIXED.into(), !moved.any, now),
            (true, false) => {}
            (true, true) => {
                let text = "Spaced as far as the sheet's border allows";
                self.set_status(text.into(), false, now);
            }
            (false, true) => self.set_status(format!("Can't space them: {HELD}"), true, now),
            (false, false) => self.set_status("Already even".into(), false, now),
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
                Some(v) => format!("the view \u{201c}{}\u{201d}", v.title()),
                None => "the view".into(),
            },
            Item::Note(a) => match sheet.annotations.get(&a) {
                Some(SheetAnnotation::Note { text, .. }) if !text.trim().is_empty() => {
                    let line = text.trim().lines().next().unwrap_or_default();
                    format!("the note \u{201c}{}\u{201d}", theme::shortened(line, 24))
                }
                Some(SheetAnnotation::Table(_)) => "the table".into(),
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
                "The view clicked last stays (with only notes picked, the first one picked).",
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
                    "Gaps across",
                    "Equal gaps between them, from the leftmost to the rightmost",
                ),
                (
                    Axis::Vertical,
                    Even::Gaps,
                    "Gaps down",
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
