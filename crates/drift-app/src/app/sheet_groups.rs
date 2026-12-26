//! Locking and grouping what is on a sheet: a locked thing stays where it is and on the
//! sheet, and a click on one of a group picks it all.

use std::collections::BTreeSet;

use drift_core::{Sheet, SheetAnnotation, SheetAnnotationId, SheetId, SheetItem};
use eframe::egui;

use crate::app::palette::Command;
use crate::*;

/// What is picked on a sheet: views (indices) and annotations.
pub(crate) type SheetPicks = (BTreeSet<usize>, BTreeSet<SheetAnnotationId>);

/// The things in `groups` of `sheet` that hold one of `picks`.
fn grouped_with(sheet: &Sheet, (views, notes): &SheetPicks) -> BTreeSet<SheetItem> {
    let views = views.iter().filter_map(|i| sheet.view_item(*i));
    views
        .chain(notes.iter().map(|a| SheetItem::Annotation(*a)))
        .filter_map(|i| sheet.group_of(i))
        .flatten()
        .copied()
        .collect()
}

/// Why one of a group isn't moved by itself.
pub(crate) const GROUPED: &str = "Grouped on this sheet: ungroup it to move it by itself";

impl DriftApp {
    /// The views and annotations picked on the sheet shown.
    pub(crate) fn sheet_picks(&self) -> SheetPicks {
        let views = self
            .current_sheet()
            .and_then(|id| self.drawing.editor.doc.sheet(id))
            .map(|sheet| self.picked_views(sheet))
            .unwrap_or_default();
        (views, self.picked_sheet_annotations())
    }

    /// After a click, a box or a press picked things on the sheet: whatever is grouped with
    /// them is picked too. `before` is what was picked, where the click added or took out:
    /// one taken out takes its group along.
    pub(crate) fn pick_whole_groups(&mut self, before: Option<&SheetPicks>) {
        let doc = &self.drawing.editor.doc;
        let Some((id, sheet)) = self.current_sheet().and_then(|s| Some((s, doc.sheet(s)?))) else {
            return;
        };
        if sheet.groups.is_empty() {
            return;
        }
        let now = self.sheet_picks();
        let mut picks = now.clone();
        let split = |items: BTreeSet<SheetItem>| -> SheetPicks {
            let mut out = SheetPicks::default();
            for i in items {
                match i {
                    SheetItem::View(p) => out.0.extend(sheet.port(p).map(|(i, _)| i)),
                    SheetItem::Annotation(a) => {
                        out.1.insert(a);
                    }
                }
            }
            out
        };
        if let Some((views, notes)) = before {
            let out = (
                views.difference(&now.0).copied().collect(),
                notes.difference(&now.1).copied().collect(),
            );
            let gone = split(grouped_with(sheet, &out));
            picks.0.retain(|i| !gone.0.contains(i));
            picks.1.retain(|a| !gone.1.contains(a));
        }
        let more = split(grouped_with(sheet, &picks));
        picks.0.extend(more.0);
        picks.1.extend(more.1);
        // (A cloud that isn't drawn isn't picked: it would be again at each look.)
        picks.1.retain(|a| {
            let a = sheet.annotations.get(a);
            a.is_some_and(|a| crate::sheet_clouds::is_drawn(doc, sheet, a))
        });
        if picks == now {
            return;
        }
        let placed = doc.placed_views(sheet);
        let current = self.drawing.view.sheet_view;
        let first = self
            .first_picked_note()
            .or(self.picked_sheet_annotation().map(|(_, a)| a));
        let (views, notes) = picks;
        if !(views.is_empty() && now.0.is_empty()) {
            self.pick_views(id, &placed, views, current);
        }
        self.pick_sheet_annotations(notes);
        self.keep_first_note(first);
    }

    /// Whether something picked on the sheet shown is in a group there.
    pub(crate) fn picked_in_group(&self) -> bool {
        let sheet = self
            .current_sheet()
            .and_then(|id| self.drawing.editor.doc.sheet(id));
        sheet.is_some_and(|s| !grouped_with(s, &self.sheet_picks()).is_empty())
    }

    /// Whether view `index` of `sheet` stays where it is (see
    /// [`drift_core::Document::stays_on_sheet`]).
    pub(crate) fn view_stays(&self, sheet: &Sheet, index: usize) -> bool {
        let doc = &self.drawing.editor.doc;
        sheet
            .view_item(index)
            .is_some_and(|i| doc.stays_on_sheet(sheet, i))
    }

    /// Whether the crop view `index` of `sheet` shows stays: it does itself, or it shares its
    /// crop with another placement of the view on the sheet that does. (On other sheets a
    /// shared crop follows, as it always has: a placement with its own is out of reach.)
    pub(crate) fn crop_stays(&self, sheet: &Sheet, index: usize) -> bool {
        let shared = |p: &drift_core::Viewport| p.framing.is_none();
        self.view_stays(sheet, index)
            || sheet
                .viewports
                .get(index)
                .filter(|p| shared(p))
                .is_some_and(|p| {
                    let others = sheet.viewports.iter().enumerate();
                    let mut others = others.filter(|(_, o)| o.view == p.view && shared(o));
                    others.any(|(i, _)| self.view_stays(sheet, i))
                })
    }

    /// Say why the crop of view `index` stays (see [`Self::crop_stays`]), if it does.
    pub(crate) fn say_crop_stays(&mut self, id: SheetId, sheet: &Sheet, index: usize) -> bool {
        if self.say_stays(id, &([index].into(), BTreeSet::new())) {
            return true;
        }
        let stays = self.crop_stays(sheet, index);
        if stays {
            self.status_next =
                Some("It shares its crop with a locked view on this sheet".to_owned());
        }
        stays
    }

    /// `to`, what view `index` of `sheet` (sheet `id`) is to be, with what a lock holds as it
    /// is: its place, its title's, and at the same scale its crop. One of a group keeps its
    /// place alone, and one that shares its crop with a locked one its crop alone.
    pub(crate) fn kept_view(
        &mut self,
        id: SheetId,
        sheet: &Sheet,
        index: usize,
        mut to: drift_core::PlacedView,
    ) -> drift_core::PlacedView {
        let doc = &self.drawing.editor.doc;
        let Some(was) = doc.placed_views(sheet).get(index).cloned() else {
            return to;
        };
        let given = to.clone();
        let stays = self.view_stays(sheet, index);
        let item = sheet.view_item(index);
        let grouped = !stays && item.is_some_and(|i| sheet.group_of(i).is_some());
        if stays || grouped {
            to.frame.at = was.frame.at;
        }
        if stays {
            to.caption.offset = was.caption.offset;
            to.turn = was.turn;
            // (Letting go of its own crop would give it the view's.)
            to.own |= was.own;
        }
        if to.scale == was.scale && self.crop_stays(sheet, index) {
            (to.frame.size, to.center) = (was.frame.size, was.center);
        }
        // Made round, an oblong detail is as wide as it is long wherever it is on the sheet, in
        // a crop of its own or not: so not while one of them is locked.
        let placed = doc.placed_views(sheet);
        let mut locked = placed.iter().enumerate().filter(|(i, v)| {
            v.id == was.id && v.frame.size.x != v.frame.size.y && self.view_stays(sheet, *i)
        });
        if to.is_round() && !was.is_round() && locked.next().is_some() {
            to.detail.clone_from(&was.detail);
            to.frame.size = was.frame.size;
            self.status_next = Some("Locked on this sheet: right-click it to unlock".to_owned());
            return to;
        }
        if to != given {
            if grouped && to.frame.at != given.frame.at {
                self.status_next = Some(GROUPED.to_owned());
            } else {
                self.say_crop_stays(id, sheet, index);
            }
        }
        to
    }

    /// The words a locked note is to have again if it is emptied: the ones it had when it was
    /// last picked.
    pub(crate) fn remember_words(&mut self, id: SheetAnnotationId) {
        let doc = &self.drawing.editor.doc;
        let sheet = self.current_sheet();
        if let Some(SheetAnnotation::Note { text, style, .. }) =
            sheet.and_then(|s| doc.sheet_annotation(s, id))
            && !text.trim().is_empty()
        {
            self.drawing.view.note_words = Some((id, text.clone(), style.runs.clone()));
        }
    }

    /// Give note `id` of `sheet`, left without any, its words again. `typed`: emptied by the
    /// last step, which is taken back; else it is a step of its own.
    pub(crate) fn give_words_back(&mut self, sheet: SheetId, id: SheetAnnotationId, typed: bool) {
        let ed = &mut self.drawing.editor;
        if typed {
            ed.history.discard_last(1, &mut ed.doc);
            ed.sync();
        }
        let Some(mut a) = ed.doc.sheet_annotation(sheet, id).cloned() else {
            return;
        };
        let words = self.drawing.view.note_words.clone();
        if let SheetAnnotation::Note { text, style, .. } = &mut a
            && text.trim().is_empty()
            && let Some((_, words, runs)) = words.filter(|(of, ..)| *of == id)
        {
            *text = words;
            style.runs = runs;
            let _ = ed.set_sheet_annotation(sheet, id, a, "Sheet note");
        }
    }

    /// Whether annotation `a` of `sheet` does.
    pub(crate) fn annotation_stays(&self, sheet: &Sheet, a: SheetAnnotationId) -> bool {
        let doc = &self.drawing.editor.doc;
        doc.stays_on_sheet(sheet, SheetItem::Annotation(a))
    }

    /// Say it if one of `picks` on `sheet` stays where it is, and why. Returns whether one
    /// does.
    pub(crate) fn say_stays(&mut self, id: SheetId, picks: &SheetPicks) -> bool {
        let doc = &self.drawing.editor.doc;
        let Some(sheet) = doc.sheet(id) else {
            return false;
        };
        let (views, notes) = picks;
        let items = views
            .iter()
            .filter_map(|i| sheet.view_item(*i))
            .chain(notes.iter().map(|a| SheetItem::Annotation(*a)));
        let mut staying = items.filter(|i| doc.stays_on_sheet(sheet, *i)).peekable();
        if staying.peek().is_none() {
            return false;
        }
        if staying.any(|i| sheet.is_locked(i)) {
            self.status_next = Some("Locked on this sheet: right-click it to unlock".to_owned());
            return true;
        }
        // (Then a cloud among them, or in a group of theirs, is of an issued revision.)
        let mut all = grouped_with(sheet, picks);
        all.extend(notes.iter().map(|a| SheetItem::Annotation(*a)));
        let issue = all.iter().find_map(|i| match i {
            SheetItem::Annotation(a) => doc.cloud_locked(sheet.annotations.get(a)?),
            SheetItem::View(_) => None,
        });
        let rev = issue.map(|i| i.rev.trim().to_owned()).unwrap_or_default();
        self.status_next = Some(format!("Revision {rev} is issued"));
        true
    }

    /// `to`, what annotation `id` is to be, where it is now if it stays there: its text and
    /// looks can be changed, and its place can't.
    pub(crate) fn kept_in_place(
        &mut self,
        sheet: SheetId,
        id: SheetAnnotationId,
        mut to: SheetAnnotation,
    ) -> SheetAnnotation {
        let doc = &self.drawing.editor.doc;
        let Some(s) = doc.sheet(sheet) else {
            return to;
        };
        let was = s.annotations.get(&id);
        let stays = doc.stays_on_sheet(s, SheetItem::Annotation(id));
        let moved = stays && was.is_some_and(|was| to.stay_where(was));
        // (One of a group isn't moved by itself either; its size and leaders are its own.)
        if !stays && s.group_of(SheetItem::Annotation(id)).is_some() {
            let held = match (was, &mut to) {
                (Some(SheetAnnotation::Note { at: was, .. }), SheetAnnotation::Note { at, .. }) => {
                    std::mem::replace(at, *was) != *was
                }
                (Some(SheetAnnotation::Table(was)), SheetAnnotation::Table(t)) => {
                    std::mem::replace(&mut t.at, was.at) != was.at
                }
                _ => false,
            };
            if held {
                self.status_next = Some(GROUPED.to_owned());
            }
            return to;
        }
        if moved {
            self.say_stays(sheet, &(BTreeSet::new(), [id].into()));
        }
        to
    }

    /// What is picked on the sheet shown, to lock or group.
    fn picked_items(&self) -> Option<(SheetId, &Sheet, SheetPicks)> {
        if !self.drawing.view.sheet_preview {
            return None;
        }
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        let picks = self.sheet_picks();
        (!picks.0.is_empty() || !picks.1.is_empty()).then_some((id, sheet, picks))
    }

    /// Whether what is picked on the sheet can be grouped, ungrouped, locked and unlocked.
    pub(crate) fn sheet_holds(&self) -> [bool; 4] {
        let Some((_, sheet, picks)) = self.picked_items() else {
            return [false; 4];
        };
        let count = picks.0.len() + picks.1.len();
        let views = picks.0.iter().map(|i| sheet.view_item(*i));
        let items: Vec<Option<SheetItem>> = views
            .chain(picks.1.iter().map(|a| Some(SheetItem::Annotation(*a))))
            .collect();
        let locked = |i: &Option<SheetItem>| i.is_some_and(|i| sheet.is_locked(i));
        // (All of one group already are one.)
        let one = items.first().copied().flatten();
        let one = one.and_then(|i| sheet.group_of(i));
        let is_one =
            one.is_some_and(|g| g.len() == count && items.iter().flatten().all(|i| g.contains(i)));
        [
            count > 1 && !is_one,
            items.iter().flatten().any(|i| sheet.group_of(*i).is_some()),
            !items.iter().all(locked),
            items.iter().any(locked),
        ]
    }

    /// Do `to` with the things picked on the sheet shown, as one undo step.
    fn on_picked_items(&mut self, label: &str, to: impl Fn(&mut Sheet, BTreeSet<SheetItem>)) {
        self.pick_whole_groups(None);
        let Some((id, _, (views, notes))) = self.picked_items() else {
            return;
        };
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        // (A view of an older file has no id until something needs one.)
        let views = views
            .iter()
            .filter_map(|i| doc.tie_viewport(id, *i))
            .map(SheetItem::View);
        let items = views.collect::<Vec<_>>().into_iter();
        let items = items.chain(notes.into_iter().map(SheetItem::Annotation));
        if let Some(mut sheet) = doc.sheet(id).cloned() {
            to(&mut sheet, items.collect());
            doc.set_sheet(id, sheet);
        }
        self.drawing.editor.commit(label);
    }

    /// Group what is picked on the sheet shown.
    pub(crate) fn group_on_sheet(&mut self) {
        self.on_picked_items("Group on sheet", |sheet, items| sheet.group(items));
    }

    /// Take the groups picked on it apart.
    pub(crate) fn ungroup_on_sheet(&mut self) {
        self.on_picked_items("Ungroup on sheet", |sheet, items| sheet.ungroup(&items));
    }

    /// Lock what is picked on it, or unlock it.
    pub(crate) fn lock_on_sheet(&mut self, lock: bool) {
        let label = if lock {
            "Lock on sheet"
        } else {
            "Unlock on sheet"
        };
        self.on_picked_items(label, |sheet, items| {
            if lock {
                sheet.locked.extend(items);
                return;
            }
            // (With all they are grouped with, whether it can be picked now or not: one that
            // stayed locked would hold them still.)
            let with: BTreeSet<SheetItem> = items
                .iter()
                .filter_map(|i| sheet.group_of(*i))
                .flatten()
                .chain(&items)
                .copied()
                .collect();
            sheet.locked.retain(|i| !with.contains(i));
        });
    }

    /// Group, Ungroup, Lock and Unlock in a sheet's right-click menu: those that would do
    /// something.
    pub(crate) fn hold_menu(&mut self, ui: &mut egui::Ui) {
        let commands = [
            Command::Group,
            Command::Ungroup,
            Command::LockOnSheet(true),
            Command::LockOnSheet(false),
        ];
        let holds = self.sheet_holds();
        if !holds.contains(&true) {
            return;
        }
        ui.separator();
        for (command, holds) in commands.into_iter().zip(holds) {
            if holds {
                self.command_item(ui, command);
            }
        }
    }
}
