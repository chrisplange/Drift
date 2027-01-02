//! `user_context`, the AI link's tool for what the user is doing in this window (#1066): what
//! they have picked, what they are looking at, the tool in hand, and what they changed since
//! the assistant last asked.
//!
//! What they changed is told from the undo steps, by their marks ([`StepMark`]): the steps as
//! they stood after an assistant's call ([`Seen`]) against those there at its next one. What
//! came between is the user's (or another assistant's, whose steps say so).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use drift_core::{Bounds, EntityId, History, StepMark, StepThing};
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

/// The most undone steps kept to be told.
const MOST_UNDONE: usize = 500;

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
    /// The steps its own calls made, to tell them from another assistant's.
    own: BTreeSet<u64>,
    /// Something was done or undone that no reply has mentioned yet.
    unhinted: bool,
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

    /// Before a call: note what others did and undid since the last one.
    pub(crate) fn catch_up(&mut self, history: &History) {
        let now = steps_of(history);
        let was: BTreeMap<u64, StepMark> = self.steps.iter().map(|(m, _)| (m.id, *m)).collect();
        let is: BTreeSet<u64> = now.iter().map(|(m, _)| m.id).collect();
        for (mark, _) in &now {
            let before = was.get(&mark.id);
            if before == Some(mark) {
                continue;
            }
            // (Undone and redone since it was last told: as it was.)
            if self.undone.remove(&mark.id).is_none() {
                self.done.entry(mark.id).or_insert(before.is_some());
                self.unhinted = true;
            }
        }
        for (mark, label) in std::mem::take(&mut self.steps) {
            if is.contains(&mark.id) || history.forgot(mark) {
                continue;
            }
            // (Made and undone since it was last told: it never knew.)
            if self.done.remove(&mark.id) != Some(false) {
                self.undone.insert(mark.id, label);
                self.unhinted = true;
            }
        }
        self.done.retain(|id, _| is.contains(id));
        while self.undone.len() > MOST_UNDONE {
            self.undone.pop_first();
        }
        self.steps = now;
    }

    /// After its call: what that did is its own, and no news.
    pub(crate) fn settle(&mut self, history: &History) {
        let before: BTreeSet<u64> = self.steps.iter().map(|(m, _)| m.id).collect();
        self.steps = steps_of(history);
        for (mark, _) in &self.steps {
            self.undone.remove(&mark.id);
            if !before.contains(&mark.id) {
                self.own.insert(mark.id);
            }
        }
        // (The undo stack holds no more than this.)
        while self.own.len() > History::MAX_STEPS {
            self.own.pop_first();
        }
    }

    /// Whether its next reply should say that there is news: once for each.
    pub(crate) fn hint(&mut self) -> bool {
        std::mem::take(&mut self.unhinted) && !(self.done.is_empty() && self.undone.is_empty())
    }

    /// What was done since it was last told, which it now is.
    fn tell(&mut self, app: &DriftApp) -> Value {
        let doc = &app.drawing.editor.doc;
        let done = std::mem::take(&mut self.done);
        let undone = std::mem::take(&mut self.undone);
        self.unhinted = false;
        let since = if std::mem::replace(&mut self.told, true) {
            "your last user_context"
        } else {
            "your first call on this drawing (what was done before it isn't told apart)"
        };
        let by = |id: u64, label: &str| match label.strip_prefix(ASSISTANT) {
            Some(what) if self.own.contains(&id) => json!({ "step": what, "by": "you" }),
            Some(what) => json!({ "step": what, "by": "another assistant" }),
            None => json!({ "step": label, "by": "the user" }),
        };
        let steps: Vec<_> = (app.drawing.editor.history.steps())
            .filter_map(|tx| Some((tx, *done.get(&tx.mark().id)?)))
            .collect();
        // Over all the steps: there before the first that touched it, there after the last.
        // (What a step it knew of added, it may have been told: that is changed by now.)
        let mut net: BTreeMap<StepThing, (bool, bool, bool)> = BTreeMap::new();
        // What walls, arrays and the like make follows them, and isn't told.
        let mut made = HashSet::new();
        let mut had_curves = HashSet::new();
        if !steps.is_empty() {
            made = doc.generated_things();
        }
        for (tx, known) in &steps {
            made.extend(tx.generated());
            had_curves.extend(tx.points_of_curves_before());
            for t in tx.touched() {
                net.entry(t.thing).and_modify(|n| n.1 = t.after).or_insert((
                    t.before || *known,
                    t.after,
                    t.point,
                ));
            }
        }
        // A point is told by its curves, unless it has none. (One pass over the drawing, not
        // one for each point.)
        let points: HashSet<EntityId> = net
            .iter()
            .filter_map(|(thing, (_, after, point))| match thing {
                StepThing::Entity(id) if *point && *after => Some(*id),
                _ => None,
            })
            .collect();
        let mut on_curves = HashSet::new();
        let mut reshaped = BTreeSet::new();
        if !points.is_empty() {
            for (id, e) in doc.iter().filter(|(_, e)| !e.kind.is_point()) {
                let mut any = false;
                for p in e.kind.points().filter(|p| points.contains(p)) {
                    on_curves.insert(p);
                    any = true;
                }
                if any && !made.contains(&StepThing::Entity(id)) {
                    reshaped.insert(StepThing::Entity(id));
                }
            }
        }
        let mut lone = BTreeSet::new();
        let [mut added, mut changed, mut deleted] = [const { BTreeSet::new() }; 3];
        for (thing, (before, after, point)) in net {
            if made.contains(&thing) {
                continue;
            }
            if let StepThing::Entity(id) = thing
                && point
            {
                if on_curves.contains(&id) || (!after && had_curves.contains(&id)) {
                    continue;
                }
                lone.insert(id);
            }
            // (An assistant may have deleted it, or brought it back, since.)
            match (before, after, doc.has_thing(thing)) {
                (false, true, true) => added.insert(thing),
                (true, true, true) => changed.insert(thing),
                (true, false, false) => deleted.insert(thing),
                _ => false,
            };
        }
        changed.extend(reshaped.difference(&added));
        let mut out = Map::new();
        out.insert("since".into(), json!(since));
        let newest = steps.iter().rev().take(MOST_STEPS).rev();
        let newest = newest.map(|(tx, known)| {
            let mut step = by(tx.mark().id, &tx.label);
            if *known {
                step["continued"] = json!(true);
            }
            step
        });
        out.insert("steps".into(), newest.collect::<Vec<_>>().into());
        if steps.len() > MOST_STEPS {
            out.insert("steps_in_all".into(), json!(steps.len()));
        }
        for (name, things) in [
            ("added", &added),
            ("changed", &changed),
            ("deleted", &deleted),
        ] {
            if !things.is_empty() {
                out.insert(name.into(), by_kind(things, &lone).into());
            }
        }
        if !undone.is_empty() {
            let newest = undone.iter().rev().take(MOST_STEPS).rev();
            let newest = newest.map(|(id, label)| by(*id, label));
            out.insert("undone".into(), newest.collect::<Vec<_>>().into());
        }
        if undone.len() > MOST_STEPS {
            out.insert("undone_in_all".into(), json!(undone.len()));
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

/// Things' ids under what they are (a wall's id and a view's look alike); the entities among
/// `points` are points, the others curves.
fn by_kind(things: &BTreeSet<StepThing>, points: &BTreeSet<EntityId>) -> Map<String, Value> {
    let mut kinds: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for thing in things {
        let (kind, id) = match thing {
            StepThing::Entity(id) if points.contains(id) => ("points", id.to_string()),
            StepThing::Entity(id) => ("curves", id.to_string()),
            StepThing::Constraint(id) => ("constraints", id.to_string()),
            StepThing::Variable(id) => ("variables", id.to_string()),
            StepThing::Wall(id) => ("walls", id.to_string()),
            StepThing::Opening(id) => ("openings", id.to_string()),
            StepThing::Fill(id) => ("fills", id.to_string()),
            StepThing::Text(id) => ("texts", id.to_string()),
            StepThing::Copy(id) => ("block_copies", id.to_string()),
            StepThing::Array(id) => ("arrays", id.to_string()),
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
        .collect()
}

fn round(x: f64) -> f64 {
    (x * 1e3).round() / 1e3
}

fn bounds_json(b: Bounds) -> Value {
    json!([b.min.x, b.min.y, b.max.x, b.max.y].map(round))
}

/// Everything picked in a drawing that `user_context` tells of.
#[derive(PartialEq)]
pub(crate) struct Picks {
    entities: BTreeSet<EntityId>,
    others: OtherPicks,
}

/// What can be picked besides curves and points, of which there are few.
#[derive(PartialEq)]
struct OtherPicks {
    copies: BTreeSet<drift_core::InstanceId>,
    fills: BTreeSet<drift_core::FillId>,
    texts: BTreeSet<drift_core::TextId>,
    midpoints: BTreeSet<EntityId>,
    notes: Vec<drift_core::AnnotationRef>,
    annotation: Option<drift_core::AnnotationId>,
    constraint: Option<drift_core::ConstraintId>,
    area: Option<DVec2>,
    room: Option<drift_core::RoomId>,
    picture: Option<drift_core::UnderlayId>,
    sheet: Option<Value>,
}

impl DriftApp {
    pub(crate) fn picks(&self) -> Picks {
        Picks {
            entities: self.drawing.editor.selection.clone(),
            others: self.other_picks(),
        }
    }

    /// Whether `picks` is what is picked now.
    pub(crate) fn picks_are(&self, picks: &Picks) -> bool {
        self.drawing.editor.selection == picks.entities && self.other_picks() == picks.others
    }

    fn other_picks(&self) -> OtherPicks {
        let ed = &self.drawing.editor;
        OtherPicks {
            copies: ed.selected_instances.clone(),
            fills: ed.selected_fills.clone(),
            texts: ed.selected_texts.clone(),
            midpoints: ed.selected_midpoints.clone(),
            notes: ed.annotation_picks.clone(),
            annotation: ed.selected_annotation,
            constraint: self.drawing.selected_constraint,
            area: ed.selected_region,
            room: ed.selected_room,
            picture: ed.selected_underlay,
            sheet: self.picked_on_sheet(),
        }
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
        let picks = self.other_picks();
        let mut things: BTreeSet<StepThing> = BTreeSet::new();
        things.extend(ed.selected_walls().into_iter().map(StepThing::Wall));
        things.extend(ed.selected_openings().into_iter().map(StepThing::Opening));
        things.extend(ed.selection.iter().copied().map(StepThing::Entity));
        things.extend(picks.fills.into_iter().map(StepThing::Fill));
        things.extend(picks.texts.into_iter().map(StepThing::Text));
        things.extend(picks.copies.into_iter().map(StepThing::Copy));
        things.extend(picks.notes.into_iter().map(|r| match r {
            drift_core::AnnotationRef::Dimension(id) => StepThing::Constraint(id),
            drift_core::AnnotationRef::Annotation(id) => StepThing::Annotation(id),
        }));
        things.extend(picks.annotation.map(StepThing::Annotation));
        things.extend(picks.constraint.map(StepThing::Constraint));
        // (Some picks outlast what they were of.)
        things.retain(|t| doc.has_thing(*t));
        let (points, curves): (Vec<EntityId>, Vec<EntityId>) = (ed.selection.iter().copied())
            .filter(|id| doc.contains(*id))
            .partition(|id| doc.get(*id).is_some_and(|e| e.kind.is_point()));
        let mut out = by_kind(&things, &points.iter().copied().collect());
        let lines: Vec<_> = (picks.midpoints.iter().filter(|id| doc.contains(**id))).collect();
        if !lines.is_empty() {
            let ids = lines.iter().map(ToString::to_string);
            out.insert("midpoints_of".into(), listed(ids));
        }
        if let Some(at) = picks.area {
            // (An area has no id: a point in it is what add_fill goes by.)
            out.insert("area".into(), json!({ "at": [round(at.x), round(at.y)] }));
        }
        if let Some((id, room)) = picks.room.and_then(|id| Some((id, doc.room(id)?))) {
            out.insert(
                "room".into(),
                json!({ "id": id.to_string(), "name": room.name, "number": room.number,
                    "at": [round(room.at.x), round(room.at.y)] }),
            );
        }
        if let Some((id, u)) = picks.picture.and_then(|id| Some((id, doc.underlay(id)?))) {
            out.insert(
                "underlay".into(),
                json!({ "id": id.to_string(), "name": u.name }),
            );
        }
        if let Some(sheet) = picks.sheet {
            out.insert("on_sheet".into(), sheet);
        }
        if out.is_empty() {
            return json!("nothing");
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
        if let Some((on, picks)) = &self.link.picked
            && *on == self.drawing.id
            && self.picks_are(picks)
        {
            out.insert(
                "note".into(),
                json!(
                    "this is what an assistant's call left picked: the user hasn't picked \
                     anything else since, so it may not be what they mean"
                ),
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
