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
        let (views, notes) = picks;
        self.pick_views(id, &placed, views, current);
        self.pick_sheet_annotations(notes);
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
