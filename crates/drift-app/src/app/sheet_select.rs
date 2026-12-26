//! Several things picked on a sheet at once: its notes and dimensions, together and with its
//! views. Moving them, deleting them, and copying them (Copy, Cut, Paste and Shift+D): a
//! copied view is the same view placed again, with the notes and dimensions that belong to
//! it.

use std::collections::BTreeSet;

use drift_core::{Bounds, DVec2, PlacedView, Sheet, SheetAnnotation, SheetAnnotationId, SheetId};
use drift_edit::sheet_annotations::Now;
use drift_edit::sheet_copies::{SheetCopies, annotations_of_views, moved_whole};
use eframe::egui::{self, PointerButton};

use crate::annotations::{AnnotationColors, AnnotationState};
use crate::app::sheet_editor::SheetPick;
use crate::app::sheets_ui::{ViewGrip, contain_set, dragged_view};
use crate::sheet_notes::{self, SheetLayout, SheetShape};
use crate::*;

type Views = Option<(SheetId, BTreeSet<usize>)>;

/// What the Inspector shows of a sheet's pick: the kind, the view, the annotation, the views.
type PickKey = (SheetPick, usize, Option<SheetAnnotationId>, Views);

/// What the system clipboard gets for sheet copies with no words of their own (it gives no
/// Paste for an empty one). They mean something only on a sheet: the model's Paste leaves
/// them be.
pub(crate) const COPIED_DIMENSION: &str = "Drift sheet dimension";
pub(crate) const COPIED_LINE: &str = "Drift sheet line";
/// And for tables alone.
pub(crate) const COPIED_TABLE: &str = "Drift sheet table";
pub(crate) const COPIED_VIEW: &str = "Drift sheet view";

/// Annotations picked besides the one thing the Inspector shows, with what that was when
/// they were picked: once it is something else they no longer count.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AnnoSet {
    pub(crate) sheet: SheetId,
    with: PickKey,
    ids: BTreeSet<SheetAnnotationId>,
    /// The note among them that was picked first (of several picked at once, the oldest):
    /// what Align on sheet lines the others up with.
    first_note: Option<SheetAnnotationId>,
}

/// An annotation moving with others, as it was when the move began.
#[derive(Clone, Debug)]
pub(crate) struct AnnoMove {
    id: SheetAnnotationId,
    was: SheetAnnotation,
    /// How it was on its sheet then: a dimension's label, the scale a cloud is seen at.
    now: Now,
}

impl AnnoMove {
    /// Annotation `id` of `sheet` as it is now, to move with others.
    pub(crate) fn of(
        doc: &drift_core::Document,
        sheet: &Sheet,
        layouts: &[SheetLayout],
        id: SheetAnnotationId,
    ) -> Option<Self> {
        let was = sheet.annotations.get(&id)?.clone();
        let now = now_of(doc, sheet, &was, layouts.iter().find(|l| l.id == id));
        Some(AnnoMove { id, was, now })
    }

    pub(crate) fn id(&self) -> SheetAnnotationId {
        self.id
    }
}

/// Copies held by the pointer until a click puts them down. They aren't in the drawing yet.
#[derive(Clone, Debug)]
pub(crate) struct SheetGrab {
    sheet: SheetId,
    pub(crate) copies: SheetCopies,
    /// The paper point that goes to the pointer.
    from: DVec2,
    label: &'static str,
}

/// "1 view and 2 sheet annotations": what was copied or placed, counted.
fn counted(views: usize, annotations: usize) -> String {
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let v = format!("{views} view{}", s(views));
    let a = format!("{annotations} sheet annotation{}", s(annotations));
    match (views, annotations) {
        (0, _) => a,
        (_, 0) => v,
        _ => format!("{v} and {a}"),
    }
}

/// What moving `a`, laid out as `layout` on `sheet`, needs to know of how it is there.
pub(crate) fn now_of(
    doc: &drift_core::Document,
    sheet: &Sheet,
    a: &SheetAnnotation,
    layout: Option<&SheetLayout>,
) -> Now {
    let port = match a {
        SheetAnnotation::Cloud(c) => c.port,
        SheetAnnotation::Dimension { port, .. } => Some(*port),
        _ => None,
    };
    let view = port.and_then(|p| doc.port_view(sheet, p));
    Now {
        label: label_now(doc, a, layout),
        scale: view.as_ref().map(|v| v.scale),
        turn: view.map_or_else(Default::default, |v| v.turn),
    }
}

/// Where a dimension's label is now (paper mm from its anchor): placed, or where an unplaced
/// one goes.
pub(crate) fn label_now(
    doc: &drift_core::Document,
    a: &SheetAnnotation,
    layout: Option<&SheetLayout>,
) -> Option<DVec2> {
    match (a, layout) {
        (SheetAnnotation::Dimension { label: Some(l), .. }, _) => Some(*l),
        (SheetAnnotation::Dimension { .. }, Some(l)) => match &l.shape {
            SheetShape::Dimension(d) => {
                Some(l.space.default_offset(doc, &d.constraint) / l.space.world_per_paper)
            }
            SheetShape::Note(_) | SheetShape::Line(_) => None,
        },
        _ => None,
    }
}

/// The views a note's leaders point through, if every one of them points through a view (and
/// it has one), or the view a scale bar reads: it belongs to those views, and goes where they
/// all go. The one rule for a drag, a nudge and Align on sheet.
pub(crate) fn note_views(sheet: &Sheet, a: &SheetAnnotation) -> Option<Vec<usize>> {
    let leaders = match a {
        SheetAnnotation::Note { leaders, .. } => leaders,
        SheetAnnotation::Symbol {
            what: drift_core::PaperSymbol::ScaleBar { port, .. },
            ..
        } => return Some(vec![sheet.port(*port)?.0]),
        _ => return None,
    };
    let through = |l: &drift_core::SheetLeader| Some(sheet.port(l.port?)?.0);
    let views: Option<Vec<usize>> = leaders.iter().map(through).collect();
    views.filter(|v| !v.is_empty())
}

impl DriftApp {
    /// Every annotation picked on the sheet shown.
    pub(crate) fn picked_sheet_annotations(&self) -> BTreeSet<SheetAnnotationId> {
        let mut out: BTreeSet<_> = self
            .picked_sheet_annotation()
            .map(|(_, id)| id)
            .into_iter()
            .collect();
        if let Some(set) = &self.drawing.view.anno_set
            && Some(set.sheet) == self.current_sheet()
            && set.with == self.sheet_pick_key()
        {
            let doc = &self.drawing.editor.doc;
            out.extend(
                set.ids
                    .iter()
                    .filter(|id| doc.sheet_annotation(set.sheet, **id).is_some()),
            );
        }
        // (Nor a cloud hidden since: what isn't seen isn't moved or deleted.)
        let doc = &self.drawing.editor.doc;
        if let Some(sheet) = self.current_sheet().and_then(|s| doc.sheet(s)) {
            out.retain(|id| {
                let a = sheet.annotations.get(id);
                a.is_some_and(|a| crate::sheet_clouds::is_drawn(doc, sheet, a))
            });
        }
        out
    }

    fn sheet_pick_key(&self) -> PickKey {
        let v = &self.drawing.view;
        (
            v.sheet_pick,
            v.sheet_view,
            v.sheet_annotation,
            v.view_set.clone(),
        )
    }

    /// Pick exactly `ids`, with the views picked (if any are).
    pub(crate) fn pick_sheet_annotations(&mut self, ids: BTreeSet<SheetAnnotationId>) {
        // The note picked first stays the first while it is picked: else the one shown, if
        // it is a note, else the first of those picked now.
        let had = self.picked_sheet_annotations();
        let shown = self.picked_sheet_annotation().map(|(_, id)| id);
        let first_note = {
            let sheet = self.current_sheet();
            let doc = &self.drawing.editor.doc;
            let is_note = |id: &&SheetAnnotationId| {
                let a = sheet.and_then(|s| doc.sheet_annotation(s, **id));
                matches!(a, Some(SheetAnnotation::Note { .. }))
            };
            let still = |id: &&SheetAnnotationId| ids.contains(*id) && is_note(id);
            let first = self.first_picked_note();
            first
                .as_ref()
                .filter(still)
                .or_else(|| shown.as_ref().filter(still))
                .or_else(|| ids.iter().filter(|id| !had.contains(*id)).find(is_note))
                .or_else(|| ids.iter().find(is_note))
                .copied()
        };
        if self.drawing.view.sheet_pick != SheetPick::View {
            let keep = self
                .drawing
                .view
                .sheet_annotation
                .filter(|id| ids.contains(id))
                .or(ids.first().copied());
            self.pick_sheet_annotation(keep);
        }
        let Some(sheet) = self.current_sheet() else {
            return;
        };
        self.drawing.view.anno_set = (!ids.is_empty()).then(|| AnnoSet {
            sheet,
            with: self.sheet_pick_key(),
            ids,
            first_note,
        });
    }

    /// `first` is the note picked first of those picked now, if it is one of them.
    pub(crate) fn keep_first_note(&mut self, first: Option<SheetAnnotationId>) {
        let doc = &self.drawing.editor.doc;
        if let Some(set) = &mut self.drawing.view.anno_set
            && let Some(first) = first.filter(|a| set.ids.contains(a))
            && let Some(SheetAnnotation::Note { .. }) = doc.sheet_annotation(set.sheet, first)
        {
            set.first_note = Some(first);
        }
    }

    /// The note picked first of the annotations picked, while they are.
    pub(crate) fn first_picked_note(&self) -> Option<SheetAnnotationId> {
        let set = self.drawing.view.anno_set.as_ref()?;
        let picked = Some(set.sheet) == self.current_sheet() && set.with == self.sheet_pick_key();
        set.first_note.filter(|id| {
            picked
                && self
                    .drawing
                    .editor
                    .doc
                    .sheet_annotation(set.sheet, *id)
                    .is_some()
        })
    }

    /// Shift or Ctrl/⌘+click: in or out of what is picked.
    pub(crate) fn toggle_sheet_annotation(&mut self, id: SheetAnnotationId) {
        let mut ids = self.picked_sheet_annotations();
        if !ids.remove(&id) {
            ids.insert(id);
        }
        self.pick_sheet_annotations(ids);
    }

    /// The views picked on `sheet`, as they are.
    pub(crate) fn picked_placed(&self, sheet: &Sheet) -> Vec<(usize, PlacedView)> {
        let views = self.drawing.editor.doc.placed_views(sheet);
        self.picked_views(sheet)
            .into_iter()
            .filter_map(|i| Some((i, views.get(i)?.clone())))
            .collect()
    }

    /// The annotations that move as a move of `views` (and what is picked) begins: the picked
    /// ones, and notes whose leaders all point through `views` (they belong to those views,
    /// as in Onshape; any other note stays, as in Revit). A dimension or a cloud whose own view
    /// is among `views` follows it already, so it is left out.
    pub(crate) fn annotations_to_move(
        &self,
        sheet: &Sheet,
        layouts: &[SheetLayout],
        views: &[usize],
    ) -> Vec<AnnoMove> {
        let doc = &self.drawing.editor.doc;
        let mut ids = self.picked_sheet_annotations();
        ids.extend(sheet.annotations.iter().filter_map(|(id, a)| {
            match a {
                SheetAnnotation::Note { .. } | SheetAnnotation::Symbol { .. } => {
                    // (One grouped with other things goes where they do.)
                    note_views(sheet, a)
                        .filter(|_| {
                            let item = drift_core::SheetItem::Annotation(*id);
                            sheet.group_of(item).is_none()
                        })
                        .is_some_and(|through| through.iter().all(|i| views.contains(i)))
                        .then_some(*id)
                }
                SheetAnnotation::Dimension { .. }
                | SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Table(_)
                | SheetAnnotation::Cloud(_) => None,
            }
        }));
        ids.into_iter()
            .filter_map(|id| {
                let a = sheet.annotations.get(&id)?;
                let through = match a {
                    SheetAnnotation::Dimension { port, .. } => Some(*port),
                    SheetAnnotation::Cloud(c) => c.port,
                    _ => None,
                };
                let view = through.and_then(|p| sheet.port(p));
                // (What is locked, and an issued revision's cloud, stays where it is.)
                if view.is_some_and(|(i, _)| views.contains(&i)) {
                    return None;
                }
                // (A scale bar goes with the view it reads, as a dimension does, locked or not:
                // unless it is grouped, and goes where its group does.)
                let alone = sheet
                    .group_of(drift_core::SheetItem::Annotation(id))
                    .is_none();
                let reads = match a {
                    SheetAnnotation::Symbol { .. } => note_views(sheet, a),
                    _ => None,
                };
                let follows = alone && reads.is_some_and(|v| v.iter().all(|i| views.contains(i)));
                if !follows && self.annotation_stays(sheet, id) {
                    return None;
                }
                AnnoMove::of(doc, sheet, layouts, id)
            })
            .collect()
    }

    /// Put annotations and views `by` (paper mm) from where they were, in the open step.
    pub(crate) fn place_moved(
        &mut self,
        sheet: SheetId,
        annos: &[AnnoMove],
        views: &[(usize, PlacedView)],
        by: DVec2,
    ) {
        let doc = &mut self.drawing.editor.doc;
        for (i, was) in views {
            doc.set_placed_view(sheet, *i, &dragged_view(was, ViewGrip::Move, by));
        }
        for m in annos {
            // (Refused only past the furthest a paper number may be: it stays.)
            let _ = doc.set_sheet_annotation(sheet, m.id, moved_whole(&m.was, by, m.now));
        }
    }

    /// `by` so far as `views` stay inside the sheet's border.
    pub(crate) fn contained_move(sheet: &Sheet, views: &[(usize, PlacedView)], by: DVec2) -> DVec2 {
        if views.is_empty() {
            return by;
        }
        let frames: Bounds = views.iter().map(|(_, v)| v.frame.bounds()).collect();
        contain_set(frames, sheet, by)
    }

    /// Delete the picked annotations, and take the views picked with them off the sheet: one
    /// step. False if no annotation is picked.
    pub(crate) fn delete_picked_on_sheet(&mut self) -> bool {
        // (A leader picked on a grouped note goes by itself, as on any other.)
        if self.delete_leader_in_group() {
            return true;
        }
        self.pick_whole_groups(None);
        let ids = self.picked_sheet_annotations();
        let Some(id) = self.current_sheet().filter(|_| !ids.is_empty()) else {
            return false;
        };
        let Some(sheet) = self.drawing.editor.doc.sheet(id) else {
            return false;
        };
        let views = self.picked_views(sheet);
        if ids.len() == 1 && views.is_empty() {
            // A picked leader goes on its own; its note stays.
            if self.delete_picked_sheet_leader() {
                return true;
            }
            return self.delete_picked_sheet_annotation();
        }
        self.remove_from_sheet(id, &ids, &views, "Delete from sheet");
        true
    }

    /// The leader picked on a note, if all that is picked is that note and its group.
    fn delete_leader_in_group(&mut self) -> bool {
        let Some((note, k)) = self.drawing.view.sheet_leader else {
            return false;
        };
        let (views, notes) = self.sheet_picks();
        let doc = &self.drawing.editor.doc;
        let Some((id, sheet)) = self.current_sheet().and_then(|s| Some((s, doc.sheet(s)?))) else {
            return false;
        };
        let item = drift_core::SheetItem::Annotation;
        let Some(group) = sheet.group_of(item(note)) else {
            return false;
        };
        let has = match sheet.annotations.get(&note) {
            Some(SheetAnnotation::Note { leaders, .. }) => k < leaders.len(),
            _ => false,
        };
        let with = views
            .iter()
            .all(|i| sheet.view_item(*i).is_some_and(|v| group.contains(&v)))
            && notes.iter().all(|a| group.contains(&item(*a)));
        if !has || !with || !notes.contains(&note) {
            return false;
        }
        self.remove_sheet_leader(id, note, k);
        true
    }

    /// Delete the note, dimension or line picked, with all it is grouped with: what a Delete
    /// button is for (a leader picked on it goes with it).
    pub(crate) fn delete_picked_whole(&mut self) -> bool {
        self.drawing.view.sheet_leader = None;
        self.delete_picked_on_sheet()
    }

    /// Say it if one of `ids` on `sheet` stays there: it is locked, or a cloud of a revision
    /// that has been issued. Returns whether one does.
    pub(crate) fn say_locked(&mut self, sheet: SheetId, ids: &BTreeSet<SheetAnnotationId>) -> bool {
        self.say_stays(sheet, &(BTreeSet::new(), ids.clone()))
    }

    /// Take annotations and views off `id` in one step, and unpick them.
    fn remove_from_sheet(
        &mut self,
        id: SheetId,
        ids: &BTreeSet<SheetAnnotationId>,
        views: &BTreeSet<usize>,
        label: &str,
    ) {
        self.say_stays(id, &(views.clone(), ids.clone()));
        let Some(sheet) = self.drawing.editor.doc.sheet(id) else {
            return;
        };
        // (What is locked stays, and an issued revision's clouds, but they go with a view that
        // goes.)
        let goes = |i: &usize| !self.view_stays(sheet, *i);
        let views: BTreeSet<usize> = views.iter().copied().filter(goes).collect();
        let goes = |a: &SheetAnnotationId| !self.annotation_stays(sheet, *a);
        let ids: Vec<SheetAnnotationId> = ids.iter().copied().filter(goes).collect();
        let ed = &mut self.drawing.editor;
        if ids.is_empty() && views.is_empty() {
            return;
        }
        ed.doc.begin();
        for a in &ids {
            ed.doc.remove_sheet_annotation(id, *a);
        }
        if let Some(mut s) = ed.doc.sheet(id).cloned()
            && !views.is_empty()
        {
            for i in views.iter().rev() {
                s.viewports.remove(*i);
            }
            ed.doc.set_sheet(id, s);
        }
        ed.commit(label);
        let v = &mut self.drawing.view;
        v.anno_set = None;
        v.sheet_annotation = None;
        if !views.is_empty() {
            v.view_set = None;
            v.sheet_view = 0;
        }
        if !views.is_empty() || v.sheet_pick == SheetPick::Annotation {
            v.sheet_pick = SheetPick::Paper;
        }
    }

    // ----- Copies ----------------------------------------------------------------------------

    /// The annotations of `sheet` laid out where they show.
    pub(crate) fn sheet_layouts(&self, ctx: &egui::Context, sheet: &Sheet) -> Vec<SheetLayout> {
        let rect = self.drawing.view.canvas_rect;
        let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), rect);
        let on = sheet_notes::SheetFields::of(&self.drawing.editor.doc, sheet)
            .with_facts(self.drawing.view.facts.clone());
        sheet_notes::layout_sheet_annotations_typing(&painter, &on, &self.paper_map(rect), None)
    }

    /// Whether anything that Copy and Shift+D take is picked on the sheet shown: a view, a
    /// note or a dimension.
    pub(crate) fn picks_on_sheet(&self) -> bool {
        let views = self
            .current_sheet()
            .and_then(|id| self.drawing.editor.doc.sheet(id))
            .is_some_and(|sheet| !self.picked_views(sheet).is_empty());
        views || !self.picked_sheet_annotations().is_empty()
    }

    /// What Copy takes from the sheet shown: the picked views with the annotations that
    /// belong to them (as a move of them takes), and the picked annotations.
    fn copied_from_sheet(&self) -> Option<(SheetId, BTreeSet<usize>, BTreeSet<SheetAnnotationId>)> {
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        let views = self.picked_views(sheet);
        let mut ids = self.picked_sheet_annotations();
        let indices: Vec<usize> = views.iter().copied().collect();
        // (A note grouped with other things goes with them, not with its view, as when the
        // view is moved.)
        ids.extend(
            annotations_of_views(sheet, &indices)
                .into_iter()
                .filter(|a| {
                    let item = drift_core::SheetItem::Annotation(*a);
                    !matches!(sheet.annotations.get(a), Some(SheetAnnotation::Note { .. }))
                        || sheet.group_of(item).is_none()
                }),
        );
        (!views.is_empty() || !ids.is_empty()).then_some((id, views, ids))
    }

    fn sheet_copies(&self, ctx: &egui::Context) -> Option<SheetCopies> {
        let (id, views, ids) = self.copied_from_sheet()?;
        let doc = &self.drawing.editor.doc;
        let sheet = doc.sheet(id)?;
        let layouts = self.sheet_layouts(ctx, sheet);
        // (In the order they are drawn, which the copies keep.)
        let order = sheet.drawing_order();
        let items = order.iter().filter(|a| ids.contains(a)).filter_map(|a| {
            let mut x = sheet.annotations.get(a)?.clone();
            let now = label_now(doc, &x, layouts.iter().find(|l| l.id == *a));
            if let SheetAnnotation::Dimension { label, .. } = &mut x {
                *label = now;
            }
            Some(x)
        });
        let views: Vec<usize> = views.into_iter().collect();
        let from: Vec<SheetAnnotationId> =
            order.iter().copied().filter(|a| ids.contains(a)).collect();
        let copies = self.drawing.editor.copy_from_sheet(id, &views, items)?;
        Some(copies.grouped_as(sheet, &views, &from))
    }

    /// Copy (or cut) the picked views, notes and dimensions of the sheet shown. Their ties are
    /// to this drawing, so they stay in it; the system clipboard gets the notes' words.
    pub(crate) fn copy_on_sheet(&mut self, ctx: &egui::Context, cut: bool) {
        let now = ctx.input(|i| i.time);
        self.pick_whole_groups(None);
        let Some((copies, (id, views, ids))) = self.sheet_copies(ctx).zip(self.copied_from_sheet())
        else {
            let text = "Pick views, notes, tables or lines on the sheet to copy";
            self.set_status(text.into(), false, now);
            return;
        };
        let words: Vec<String> = ids
            .iter()
            .filter_map(
                |a| match self.drawing.editor.doc.sheet_annotation(id, *a)? {
                    SheetAnnotation::Note { text, .. } if !text.trim().is_empty() => {
                        Some(text.clone())
                    }
                    _ => None,
                },
            )
            .collect();
        let lines_only = !ids.is_empty()
            && ids.iter().all(|a| {
                matches!(
                    self.drawing.editor.doc.sheet_annotation(id, *a),
                    Some(
                        SheetAnnotation::Line { .. }
                            | SheetAnnotation::Region { .. }
                            | SheetAnnotation::Symbol { .. }
                            | SheetAnnotation::Table(_)
                            | SheetAnnotation::Cloud(_)
                    )
                )
            });
        let tables_only = !ids.is_empty()
            && ids.iter().all(|a| {
                let a = self.drawing.editor.doc.sheet_annotation(id, *a);
                matches!(a, Some(SheetAnnotation::Table(_)))
            });
        let text = if !words.is_empty() {
            words.join("\n")
        } else if tables_only && copies.views() == 0 {
            COPIED_TABLE.to_owned()
        } else if lines_only && copies.views() == 0 {
            COPIED_LINE.to_owned()
        } else if copies.annotations() > 0 {
            COPIED_DIMENSION.to_owned()
        } else {
            COPIED_VIEW.to_owned()
        };
        ctx.copy_text(text.clone());
        let what = counted(copies.views(), copies.annotations());
        self.drawing.view.sheet_clipboard = Some((copies, text));
        if cut {
            self.remove_from_sheet(id, &ids, &views, "Cut from sheet");
        }
        let verb = if cut { "Cut" } else { "Copied" };
        self.set_status(format!("{verb} {what}"), false, now);
    }

    /// Paste what was copied on a sheet: held by the pointer until a click puts it down, or
    /// at once, where it was copied from (`in_place`). `text` is what the system clipboard
    /// holds, when that is known: if something else was copied since, nothing is pasted.
    pub(crate) fn paste_on_sheet(
        &mut self,
        ctx: &egui::Context,
        text: Option<&str>,
        in_place: bool,
    ) {
        let now = ctx.input(|i| i.time);
        let plain = |s: &str| s.replace("\r\n", "\n");
        let held = self.drawing.view.sheet_clipboard.clone();
        let Some((copies, _)) =
            held.filter(|(_, held)| text.is_none_or(|t| plain(t) == plain(held)))
        else {
            let text = "Nothing copied from a sheet to paste";
            self.set_status(text.into(), false, now);
            return;
        };
        self.abort_operation();
        self.ensure_select_tool();
        if in_place {
            self.put_sheet_copies(ctx, &copies, DVec2::ZERO, "Paste");
        } else {
            self.start_sheet_grab(ctx, copies, "Paste", None);
        }
    }

    /// Shift+D on a sheet: the picked views, notes and dimensions again, held by the pointer.
    /// (A view is placed again, as it is: Duplicate in its menu makes a view of its own.)
    pub(crate) fn duplicate_on_sheet(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.pick_whole_groups(None);
        let Some(copies) = self.sheet_copies(ctx) else {
            let text = "Pick views, notes, tables or lines on the sheet to duplicate";
            self.set_status(text.into(), false, now);
            return;
        };
        self.abort_operation();
        self.ensure_select_tool();
        let at = self.paper_pointer(ctx);
        self.start_sheet_grab(ctx, copies, "Duplicate", at);
    }

    /// The pointer on the paper, while it is over the canvas.
    fn paper_pointer(&self, ctx: &egui::Context) -> Option<DVec2> {
        let rect = self.drawing.view.canvas_rect;
        let at = ctx.pointer_latest_pos().filter(|p| rect.contains(*p))?;
        Some(self.paper_map(rect).to_world(at))
    }

    /// Hold `copies` on the pointer, `from` (or their middle) at it.
    fn start_sheet_grab(
        &mut self,
        ctx: &egui::Context,
        copies: SheetCopies,
        label: &'static str,
        from: Option<DVec2>,
    ) {
        let Some(sheet) = self.current_sheet() else {
            return;
        };
        let Some(fitted) =
            self.drawing
                .editor
                .fit_sheet_copies(&copies, sheet, DVec2::ZERO, self.sheet_reach())
        else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if fitted.items.is_empty() && fitted.views.is_empty() {
            // (No view was fitted: any that was copied has gone, and its dimensions with it.)
            let text = match copies.views() {
                0 if copies.lost_block(&self.drawing.editor.doc) => {
                    "Not pasted: the copied block is no longer in the drawing"
                }
                0 => "Not pasted: this sheet doesn't show their view",
                1 => "Not pasted: the copied view is no longer in the drawing",
                _ => "Not pasted: the copied views are no longer in the drawing",
            };
            self.set_status(text.into(), true, now);
            return;
        }
        let rect = self.drawing.view.canvas_rect;
        let map = self.paper_map(rect);
        let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), rect);
        let facts = self.drawing.finished_for_preview();
        let facts = facts.sheet_facts(sheet, &fitted.sheet, &copies.legends());
        let from = from.unwrap_or_else(|| {
            let doc = &self.drawing.editor.doc;
            let on = sheet_notes::SheetFields::at(doc, &fitted.sheet, sheet).with_facts(facts);
            let b: Bounds = fitted
                .items
                .iter()
                .filter_map(|a| {
                    let id = SheetAnnotationId(0);
                    sheet_notes::layout_sheet_annotation(&painter, &on, &map, id, a)?.pick_rect()
                })
                .map(|r| {
                    let at = map.to_world(r.center());
                    Bounds { min: at, max: at }
                })
                .chain([self.drawing.editor.copied_frames(&copies)])
                .collect();
            if b.is_empty() {
                map.camera.center
            } else {
                (b.min + b.max) * 0.5
            }
        });
        self.drawing.view.sheet_grab = Some(SheetGrab {
            sheet,
            copies,
            from,
            label,
        });
        let text = format!("{label}: click to place · Esc cancels");
        self.set_status(text, false, now);
    }

    /// `by` so far as the copied views of `copies` stay inside the border of `sheet`: what is
    /// copied keeps its arrangement, slid in together (annotations alone go anywhere).
    fn contained_copies(&self, copies: &SheetCopies, sheet: SheetId, by: DVec2) -> DVec2 {
        let ed = &self.drawing.editor;
        let frames = ed.copied_frames(copies);
        match ed.doc.sheet(sheet) {
            Some(s) if !frames.is_empty() => contain_set(frames, s, by),
            _ => by,
        }
    }

    /// Put copies on the sheet shown, and pick them.
    fn put_sheet_copies(
        &mut self,
        ctx: &egui::Context,
        copies: &SheetCopies,
        by: DVec2,
        label: &str,
    ) {
        let now = ctx.input(|i| i.time);
        let Some(sheet) = self.current_sheet() else {
            return;
        };
        let by = self.contained_copies(copies, sheet, by);
        let reach = self.sheet_reach();
        match self
            .drawing
            .editor
            .add_sheet_copies(sheet, copies, by, reach, label)
        {
            Ok(made) => {
                let n = made.annotations.len();
                let (left, gone) = (copies.annotations() - n, copies.views() - made.views.len());
                let mut text = if made.is_empty() {
                    "Nothing placed".to_owned()
                } else {
                    format!("{} placed", counted(made.views.len(), n))
                };
                if left > 0 && gone > 0 {
                    // (Most likely those on the views that went.)
                    text.push_str(&format!(" · {left} left out"));
                } else if left > 0 && copies.lost_block(&self.drawing.editor.doc) {
                    text.push_str(&format!(
                        " · {left} left out (a copied block is no longer in the drawing)"
                    ));
                } else if left > 0 {
                    text.push_str(&format!(
                        " · {left} left out (this sheet doesn't show their view)"
                    ));
                }
                if gone > 0 {
                    let s = if gone == 1 { "" } else { "s" };
                    text.push_str(&format!(" · {gone} view{s} no longer in the drawing"));
                }
                if !made.is_empty() {
                    self.pick_sheet_annotation(None);
                    if let Some(s) = self.drawing.editor.doc.sheet(sheet)
                        && let Some(last) = made.views.last()
                    {
                        let views = self.drawing.editor.doc.placed_views(s);
                        self.pick_views(sheet, &views, made.views.iter().copied().collect(), *last);
                    }
                    self.pick_sheet_annotations(made.annotations.into_iter().collect());
                }
                self.set_status(text, false, now);
            }
            Err(e) => self.set_status(format!("Can't place that: {e}"), true, now),
        }
    }

    /// While copies are held: a click puts them down, a right-click lets them go. True while
    /// they are held, so the pointer does nothing else.
    pub(crate) fn sheet_grab_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
    ) -> bool {
        let Some(grab) = self.drawing.view.sheet_grab.clone() else {
            return false;
        };
        let down = response.clicked_by(PointerButton::Primary)
            || response.drag_stopped_by(PointerButton::Primary);
        if grab.sheet != id || response.clicked_by(PointerButton::Secondary) {
            self.drawing.view.sheet_grab = None;
        } else if down && let Some(pos) = response.interact_pointer_pos() {
            self.drawing.view.sheet_grab = None;
            let by = self.paper_map(rect).to_world(pos) - grab.from;
            self.put_sheet_copies(ui.ctx(), &grab.copies, by, grab.label);
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        true
    }

    /// Copy, cut, paste and duplicate on a sheet, by their keys.
    pub(crate) fn sheet_edit_keys(&mut self, ctx: &egui::Context) {
        let (mut copy, mut cut, mut paste) = (false, false, None);
        let shift = ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Copy => copy = true,
                    egui::Event::Cut => cut = true,
                    egui::Event::Paste(text) => paste = Some(text.clone()),
                    _ => {}
                }
            }
            i.modifiers.shift
        });
        if copy && self.copy_measurement(ctx) {
            // (The Measure tool's readout, as text.)
        } else if copy || cut {
            self.copy_on_sheet(ctx, cut);
        }
        if let Some(text) = paste {
            self.paste_on_sheet(ctx, Some(&text), shift);
        }
        if ctx.input(|i| crate::keymap::pressed_released(i, "edit.duplicate").0) {
            self.duplicate_on_sheet(ctx);
        }
    }

    /// The held copies, where a click would put them.
    pub(crate) fn paint_sheet_grab(&self, painter: &egui::Painter, rect: egui::Rect, dark: bool) {
        let Some(grab) = &self.drawing.view.sheet_grab else {
            return;
        };
        let Some(at) = self.paper_pointer(painter.ctx()) else {
            return;
        };
        let ed = &self.drawing.editor;
        let by = self.contained_copies(&grab.copies, grab.sheet, at - grab.from);
        let Some(fitted) = ed.fit_sheet_copies(&grab.copies, grab.sheet, by, self.sheet_reach())
        else {
            return;
        };
        let map = self.paper_map(rect);
        let colors = AnnotationColors::new(dark);
        let views = ed.doc.placed_views(&fitted.sheet);
        for v in fitted.views.iter().filter_map(|i| views.get(*i)) {
            let b = v.frame.bounds();
            let frame = egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max));
            let stroke = egui::Stroke::new(1.5, theme::accent(dark));
            painter.rect_stroke(frame, 0.0, stroke, egui::StrokeKind::Middle);
        }
        // (The sheet they are held over, whose place a note's `{sheet}` reads.)
        let on = sheet_notes::SheetFields::at(&ed.doc, &fitted.sheet, grab.sheet)
            .with_facts(self.drawing.view.facts.clone());
        for a in &fitted.items {
            let id = SheetAnnotationId(0);
            if let Some(l) = sheet_notes::layout_sheet_annotation(painter, &on, &map, id, a) {
                l.paint(painter, AnnotationState::Preview, &colors);
            }
        }
    }
}
