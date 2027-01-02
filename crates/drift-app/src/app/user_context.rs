//! `user_context`, the AI link's tool for what the user is doing in this window (#1066): what
//! they have picked, what they are looking at, the tool in hand, and what they changed since
//! the assistant last asked.
//!
//! What they changed is told from the undo steps, by their marks ([`StepMark`]): the steps as
//! they stood after an assistant's call ([`Seen`]) against those there at its next one. What
//! came between is the user's (or another assistant's, whose steps say so).

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{Bounds, EntityId, History, InstanceId, StepMark, StepThing};
use serde_json::{Map, Value, json};

use super::sheet_editor::{SheetPick, sheet_label};
use crate::agent::{self, ToolOutput};
use crate::*;

/// The tool's name.
pub(crate) const TOOL: &str = "user_context";
/// How assistants' undo steps are labelled, in front of what they did.
const ASSISTANT: &str = "Assistant: ";
/// The most ids of one kind listed (the rest are in the count).
const MOST_IDS: usize = 200;
/// The most picked curves described, not only named.
const MOST_DESCRIBED: usize = 30;
/// The most steps listed: the newest.
const MOST_STEPS: usize = 30;

/// The steps of one drawing as one assistant knows them.
#[derive(Default)]
pub(crate) struct Seen {
    /// The undo stack after its last call, with the steps' labels.
    steps: Vec<(StepMark, String)>,
    /// Steps made since it was last told, by id, and whether it knew of the step before (one
    /// that has grown since).
    done: BTreeMap<u64, bool>,
    /// Steps it knew of that were undone since it was last told.
    undone: BTreeMap<u64, String>,
    /// It has been told before: until then, changes are since its first call here.
    told: bool,
}

fn steps_of(history: &History) -> Vec<(StepMark, String)> {
    history
        .steps()
        .map(|tx| (tx.mark(), tx.label.clone()))
        .collect()
}

impl Seen {
    /// Its first look at a drawing: nothing there is news.
    pub(crate) fn new(history: &History) -> Self {
        Self {
            steps: steps_of(history),
            ..Self::default()
        }
    }

    /// Before a call: note what others did and undid since the last one. True if anything.
    pub(crate) fn catch_up(&mut self, history: &History) -> bool {
        let now = steps_of(history);
        let was: BTreeMap<u64, StepMark> = self.steps.iter().map(|(m, _)| (m.id, *m)).collect();
        let is: BTreeSet<u64> = now.iter().map(|(m, _)| m.id).collect();
        let mut any = false;
        for (mark, _) in &now {
            let before = was.get(&mark.id);
            if before == Some(mark) {
                continue;
            }
            any = true;
            // (Undone and redone since it was last told: as it was.)
            if self.undone.remove(&mark.id).is_none() {
                self.done.entry(mark.id).or_insert(before.is_some());
            }
        }
        for (mark, label) in std::mem::take(&mut self.steps) {
            if is.contains(&mark.id) || history.forgot(mark) {
                continue;
            }
            any = true;
            // (Made and undone since it was last told: it never knew.)
            if self.done.remove(&mark.id) != Some(false) {
                self.undone.insert(mark.id, label);
            }
        }
        self.steps = now;
        any
    }

    /// After its call: what that did is its own, and no news.
    pub(crate) fn settle(&mut self, history: &History) {
        self.steps = steps_of(history);
        for (mark, _) in &self.steps {
            self.undone.remove(&mark.id);
        }
    }

    /// What was done since it was last told, which it now is.
    fn tell(&mut self, app: &DriftApp) -> Value {
        let doc = &app.drawing.editor.doc;
        let done = std::mem::take(&mut self.done);
        let undone = std::mem::take(&mut self.undone);
        let since = if std::mem::replace(&mut self.told, true) {
            "your last user_context"
        } else {
            "your first call on this drawing (what was done before it isn't told apart)"
        };
        let by = |label: &str| match label.strip_prefix(ASSISTANT) {
            Some(what) => json!({ "step": what, "by": "an assistant" }),
            None => json!({ "step": label, "by": "the user" }),
        };
        let steps: Vec<_> = (app.drawing.editor.history.steps())
            .filter(|tx| done.contains_key(&tx.mark().id))
            .collect();
        // Over all the steps: there before the first that touched it, there after the last.
        let mut net: BTreeMap<StepThing, (bool, bool, bool)> = BTreeMap::new();
        for t in steps.iter().flat_map(|tx| tx.touched()) {
            net.entry(t.thing)
                .and_modify(|n| n.1 = t.after)
                .or_insert((t.before, t.after, t.point));
        }
        let made = doc.generated_entities();
        let mut added = BTreeSet::new();
        let mut changed = BTreeSet::new();
        let mut deleted = BTreeSet::new();
        for (thing, (before, after, point)) in net {
            if matches!(thing, StepThing::Entity(id) if made.contains(&id)) {
                // (A wall's faces, an array's copies: they follow what makes them.)
                continue;
            }
            match (before, after, thing) {
                (false, false, _) => {}
                // A point is told by its curves, unless it has none.
                (_, true, StepThing::Entity(id)) if point => {
                    let curves: Vec<_> = (doc.users_of(id))
                        .filter(|c| !made.contains(c))
                        .map(StepThing::Entity)
                        .collect();
                    if !curves.is_empty() {
                        changed.extend(curves);
                    } else if before {
                        changed.insert(thing);
                    } else {
                        added.insert(thing);
                    }
                }
                (_, false, _) if point => {}
                (false, true, _) => {
                    added.insert(thing);
                }
                (true, true, _) => {
                    changed.insert(thing);
                }
                (true, false, _) => {
                    deleted.insert(thing);
                }
            }
        }
        changed.retain(|t| !added.contains(t));
        let mut out = Map::new();
        out.insert("since".into(), json!(since));
        let newest = steps.iter().rev().take(MOST_STEPS).rev();
        out.insert(
            "steps".into(),
            newest.map(|tx| by(&tx.label)).collect::<Vec<_>>().into(),
        );
        if steps.len() > MOST_STEPS {
            out.insert("steps_in_all".into(), json!(steps.len()));
        }
        for (name, things) in [
            ("added", &added),
            ("changed", &changed),
            ("deleted", &deleted),
        ] {
            if !things.is_empty() {
                out.insert(name.into(), by_kind(things));
            }
        }
        if !undone.is_empty() {
            let newest = undone.values().rev().take(MOST_STEPS).rev();
            out.insert(
                "undone".into(),
                newest.map(|label| by(label)).collect::<Vec<_>>().into(),
            );
        }
        Value::Object(out)
    }
}

/// `ids`, or the first of them and how many there are.
fn listed(ids: impl ExactSizeIterator<Item = String>) -> Value {
    let n = ids.len();
    if n <= MOST_IDS {
        return json!(ids.collect::<Vec<_>>());
    }
    json!({ "count": n, "first": ids.take(MOST_IDS).collect::<Vec<_>>() })
}

/// Things' ids under what they are (a wall's id and a view's look alike).
fn by_kind(things: &BTreeSet<StepThing>) -> Value {
    let mut kinds: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for thing in things {
        let (kind, id) = match thing {
            StepThing::Entity(id) => ("curves", id.to_string()),
            StepThing::Constraint(id) => ("constraints", id.to_string()),
            StepThing::Variable(id) => ("variables", id.to_string()),
            StepThing::Wall(id) => ("walls", id.to_string()),
            StepThing::Opening(id) => ("openings", id.to_string()),
            StepThing::Fill(id) => ("fills", id.to_string()),
            StepThing::Text(id) => ("texts", id.to_string()),
            StepThing::Copy(id) => ("block_copies", id.to_string()),
            StepThing::Block(id) => ("blocks", id.to_string()),
            StepThing::Group(id) => ("groups", id.to_string()),
            StepThing::Annotation(id) => ("annotations", id.to_string()),
            StepThing::Layer(id) => ("layers", id.to_string()),
            StepThing::Sheet(id) => ("sheets", id.to_string()),
            StepThing::View(id) => ("views", id.to_string()),
        };
        kinds.entry(kind).or_default().push(id);
    }
    kinds
        .into_iter()
        .map(|(kind, ids)| (kind.to_owned(), listed(ids.into_iter())))
        .collect::<Map<_, _>>()
        .into()
}

fn bounds_json(b: Bounds) -> Value {
    let round = |x: f64| (x * 1e3).round() / 1e3;
    json!([b.min.x, b.min.y, b.max.x, b.max.y].map(round))
}

/// The curves and block copies picked: what an assistant's call can leave picked.
pub(crate) type Picks = (BTreeSet<EntityId>, BTreeSet<InstanceId>);

impl DriftApp {
    pub(crate) fn picks(&self) -> Picks {
        let ed = &self.drawing.editor;
        (ed.selection.clone(), ed.selected_instances.clone())
    }

    /// The answer to [`TOOL`]. It changes nothing but what the assistant has been told.
    pub(crate) fn user_context(&self, seen: &mut Seen) -> ToolOutput {
        let mut json = json!({
            "selection": self.selection_context(),
            "view": self.view_context(),
            "tool": self.tool.kind().label(),
            "changes": seen.tell(self),
        });
        if let Some(editing) = self.editing_context() {
            json["editing"] = editing;
        }
        ToolOutput {
            json,
            image: None,
            is_error: false,
        }
    }

    fn selection_context(&self) -> Value {
        let ed = &self.drawing.editor;
        let doc = &ed.doc;
        let mut things = BTreeSet::new();
        things.extend(ed.selected_walls().into_iter().map(StepThing::Wall));
        things.extend(ed.selected_openings().into_iter().map(StepThing::Opening));
        things.extend(ed.selected_fills.iter().copied().map(StepThing::Fill));
        things.extend(ed.selected_texts.iter().copied().map(StepThing::Text));
        things.extend(ed.selected_instances.iter().copied().map(StepThing::Copy));
        let picked = ed.annotation_picks.iter().map(|r| match *r {
            drift_core::AnnotationRef::Dimension(id) => StepThing::Constraint(id),
            drift_core::AnnotationRef::Annotation(id) => StepThing::Annotation(id),
        });
        things.extend(picked);
        things.extend(ed.selected_annotation.map(StepThing::Annotation));
        things.extend(self.drawing.selected_constraint.map(StepThing::Constraint));
        let (points, curves): (Vec<EntityId>, Vec<EntityId>) = (ed.selection.iter().copied())
            .filter(|id| doc.contains(*id))
            .partition(|id| doc.get(*id).is_some_and(|e| e.kind.is_point()));
        let sheet = self.picked_on_sheet();
        if things.is_empty() && points.is_empty() && curves.is_empty() && sheet.is_none() {
            return json!("nothing");
        }
        let mut out = match by_kind(&things) {
            Value::Object(o) => o,
            _ => Map::new(),
        };
        if !curves.is_empty() {
            out.insert(
                "curves".into(),
                listed(curves.iter().map(ToString::to_string)),
            );
        }
        if !points.is_empty() {
            out.insert(
                "points".into(),
                listed(points.iter().map(ToString::to_string)),
            );
        }
        let few = (curves.iter().chain(&points))
            .copied()
            .take(MOST_DESCRIBED + 1)
            .collect::<Vec<_>>();
        if !few.is_empty() && few.len() <= MOST_DESCRIBED {
            out.insert("described".into(), agent::describe(doc, &few));
        }
        let mut bounds = Bounds::EMPTY;
        let shapes = ed.selection.iter().filter_map(|id| doc.shape(*id));
        let copies = ed
            .selected_instances
            .iter()
            .map(|id| ed.instance_bounds(*id));
        for b in shapes.map(|s| s.bounds()).chain(copies) {
            if !b.is_empty() {
                bounds.include(b.min);
                bounds.include(b.max);
            }
        }
        if !bounds.is_empty() {
            out.insert("bounds".into(), bounds_json(bounds));
        }
        if let Some(sheet) = sheet {
            out.insert("on_sheet".into(), sheet);
        }
        if (self.link.picked.as_ref())
            .is_some_and(|(on, p)| *on == self.drawing.id && *p == self.picks())
        {
            out.insert(
                "note".into(),
                json!("an assistant's call left this picked: the user hasn't picked anything else since"),
            );
        }
        Value::Object(out)
    }

    /// What is picked on the sheet shown, if one is and anything is.
    fn picked_on_sheet(&self) -> Option<Value> {
        if !self.drawing.view.sheet_preview {
            return None;
        }
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        let mut out = Map::new();
        if self.drawing.view.sheet_pick == SheetPick::View {
            let views: Vec<Value> = (self.picked_views(sheet).into_iter())
                .filter_map(|i| Some((i, sheet.viewports.get(i)?)))
                .map(|(i, v)| json!({ "view": v.view.to_string(), "index": i }))
                .collect();
            if !views.is_empty() {
                out.insert("views".into(), json!(views));
            }
        }
        let annotations = self.picked_sheet_annotations();
        if !annotations.is_empty() {
            out.insert(
                "annotations".into(),
                listed(annotations.iter().map(ToString::to_string)),
            );
        }
        (!out.is_empty()).then(|| {
            out.insert("sheet".into(), json!(id.to_string()));
            Value::Object(out)
        })
    }

    /// What the canvas shows: a sheet, or a part of the model.
    fn view_context(&self) -> Value {
        let named = |id: drift_core::SheetId| {
            let sheet = self.drawing.editor.doc.sheet(id);
            json!({ "id": id.to_string(), "name": sheet.map(sheet_label) })
        };
        if self.drawing.view.sheet_preview {
            return json!({ "shows": "a sheet", "sheet": self.current_sheet().map(named) });
        }
        let mut out = json!({ "shows": "the model" });
        let map = self.canvas_map();
        if map.rect.is_positive() && map.rect.is_finite() {
            // (All four corners: the canvas can be turned.)
            let mut region = Bounds::EMPTY;
            for corner in [
                map.rect.left_top(),
                map.rect.right_top(),
                map.rect.left_bottom(),
                map.rect.right_bottom(),
            ] {
                region.include(map.to_world(corner));
            }
            out["region"] = bounds_json(region);
        }
        if let Some(entered) = &self.drawing.view.entered_view {
            out["through_view"] = json!(entered.view.to_string());
            out["on_sheet"] = named(entered.sheet);
        }
        out
    }

    /// The block or group open for editing.
    fn editing_context(&self) -> Option<Value> {
        let ed = &self.drawing.editor;
        if let Some(edit) = &ed.block_edit {
            let name = ed.doc.block(edit.block).map(|b| b.name.clone());
            return Some(json!({ "block": edit.block.to_string(), "name": name }));
        }
        let id = ed.open_group?;
        let name = ed.doc.group(id).map(|g| g.name.clone());
        Some(json!({ "group": id.to_string(), "name": name }))
    }
}
