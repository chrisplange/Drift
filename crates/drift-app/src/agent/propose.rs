//! Trying an assistant's calls on a copy of the drawing (#1068), to show what they would do
//! before the user says yes. That copy is what the drawing becomes if they do: the calls aren't
//! run again, so nothing can come out otherwise than it was shown.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{
    Bounds, DVec2, Document, EntityId, InstanceId, LayerId, Shape, StepThing, TextId, Transaction,
};
use drift_edit::editor::Editor;
use serde_json::{Value, json};

use super::{Live, Session, ToolOutput, files::ToWrite};

/// What a proposal is tried on, and with.
pub(crate) struct Trying<'a> {
    pub live: &'a Editor,
    pub path: Option<std::path::PathBuf>,
    pub root: Option<std::path::PathBuf>,
    pub ctx: eframe::egui::Context,
    /// What was picked when it was proposed, which a script's `selection` is.
    pub picks: &'a (BTreeSet<EntityId>, BTreeSet<InstanceId>),
}

/// What the calls would do.
pub(crate) struct Tried {
    /// The copy with it done, and that as the one undo step it is.
    pub editor: Editor,
    pub step: Transaction,
    /// The files it writes, and that in words, for the user to see.
    pub files: Vec<ToWrite>,
    pub writes: Vec<String>,
    /// The batch's answer: what each call would return.
    pub results: Value,
    /// A picture of the drawing with it done, if asked for.
    pub picture: Option<Vec<u8>>,
    /// What would be drawn that isn't now, or is elsewhere.
    pub new: Vec<Shape>,
    /// What would no longer be drawn.
    pub gone: Vec<Shape>,
    /// How many things would be added, changed and deleted, by kind.
    pub counts: [BTreeMap<&'static str, usize>; 3],
    /// Settings of the whole drawing change.
    pub settings: bool,
    /// Something changes that isn't among the [`counts`](Self::counts).
    pub other: bool,
    /// Some of it can't be seen in [`new`](Self::new) and [`gone`](Self::gone).
    pub unseen: bool,
}

/// Run `calls` on a copy of the drawing, as one batch. Nothing is written to files.
pub(crate) fn try_calls(on: Trying<'_>, calls: &Value, picture: bool) -> Result<Tried, String> {
    let mut s = Session::new();
    s.editor.try_on(on.live);
    s.path = on.path;
    if let Some(root) = on.root {
        s = s.with_root(root);
    }
    s.ctx = Some(on.ctx);
    // (As in the window: a script may take what is picked there.)
    s.live = Some(Live::default());
    s.trying = true;
    s.editor.selection = on.picks.0.clone();
    s.editor.selected_instances = on.picks.1.clone();
    // (Where the texts are now, for those that go.)
    let texts: BTreeMap<TextId, Bounds> = (on.live.doc.texts())
        .filter_map(|(id, _)| Some((id, s.editor.text_outline(id)?.bounds)))
        .collect();
    let before = s.editor.history.recorded();
    let out: ToolOutput = s.call("batch", &json!({ "calls": calls }));
    if out.is_error {
        let e = out.json["error"].as_str().map(str::to_owned);
        return Err(e.unwrap_or_else(|| out.json.to_string()));
    }
    // (Fills that follow an edit a moment later are part of it.)
    s.editor.settle_areas();
    let files = s.to_write.take().unwrap_or_default();
    let step = (s.editor.history.recorded() > before)
        .then(|| s.editor.history.take_last())
        .flatten();
    let Some(step) = step else {
        return Err(
            "these calls change nothing in the drawing: there is nothing to propose".into(),
        );
    };
    let (new, gone, moved) = differing(&on.live.doc, &s, &texts);
    let (counts, unseen) = counted(&s, &step, &moved);
    let (settings, other) = (step.touches_settings(), step.touches_other());
    // (Said once: a file's folder can be slow to ask.)
    let writes = files.iter().map(ToWrite::said).collect();
    let picture = picture
        .then(|| s.call("render", &json!({})).image)
        .flatten();
    Ok(Tried {
        editor: s.editor,
        step,
        files,
        writes,
        results: out.json["results"].clone(),
        picture,
        new,
        gone,
        counts,
        settings,
        other,
        unseen: unseen || settings || other,
    })
}

/// What `step` added, changed and deleted, without what walls, arrays and the like make of it;
/// a point only where it is on no curve, and the curves of one that `moved`. And whether some
/// of that isn't a thing the ghost shows.
fn counted(
    s: &Session,
    step: &Transaction,
    moved: &BTreeSet<EntityId>,
) -> ([BTreeMap<&'static str, usize>; 3], bool) {
    let mut counts = [const { BTreeMap::new() }; 3];
    let mut unseen = false;
    let mut made = s.editor.doc.generated_things();
    made.extend(step.generated());
    // (A dimension's place and its value are two changes to one thing.)
    let mut net: BTreeMap<StepThing, (bool, bool, bool)> = BTreeMap::new();
    for t in step.touched() {
        let n = net.entry(t.thing).or_insert((t.before, t.after, t.point));
        n.0 &= t.before;
        n.1 &= t.after;
    }
    for id in moved {
        net.entry(StepThing::Entity(*id))
            .or_insert((true, true, false));
    }
    let on_curves = s.editor.doc.referenced_points();
    let had_curves: BTreeSet<EntityId> = step.points_of_curves_before().collect();
    for (thing, (before, after, point)) in net {
        if made.contains(&thing) {
            continue;
        }
        if let StepThing::Entity(id) = thing
            && point
            && (on_curves.contains(&id) || had_curves.contains(&id))
        {
            continue;
        }
        unseen |= match thing {
            _ if point => true,
            StepThing::Entity(id) => {
                let hidden = after && !s.editor.doc.is_visible(id);
                hidden || (before && after && !moved.contains(&id))
            }
            StepThing::Wall(_) | StepThing::Opening(_) | StepThing::Array(_) => false,
            StepThing::Copy(_) | StepThing::Text(_) | StepThing::Block(_) => false,
            _ => true,
        };
        let kind = match thing {
            StepThing::Entity(_) if point => "point",
            StepThing::Entity(_) => "curve",
            StepThing::Constraint(id) => {
                let now = s.editor.doc.constraint(id);
                match now.is_some_and(|c| c.is_dimension()) {
                    true => "dimension",
                    false => "relation",
                }
            }
            StepThing::Variable(_) => "variable",
            StepThing::Wall(_) => "wall",
            StepThing::Opening(_) => "opening",
            StepThing::Fill(_) => "fill",
            StepThing::Text(_) => "text",
            StepThing::Copy(_) => "block copy",
            StepThing::Array(_) => "array",
            StepThing::Block(_) => "block",
            StepThing::Group(_) => "group",
            StepThing::Annotation(_) => "note",
            StepThing::Layer(_) => "layer",
            StepThing::Sheet(_) => "sheet",
            StepThing::View(_) => "view",
        };
        let which = match (before, after) {
            (false, true) => 0,
            (true, true) => 1,
            (true, false) => 2,
            (false, false) => continue,
        };
        *counts[which].entry(kind).or_default() += 1;
    }
    (counts, unseen)
}

/// A box as four lines: how a text is shown.
fn outline(b: Bounds) -> [Shape; 4] {
    let (a, c) = (b.min, b.max);
    let p = [a, DVec2::new(c.x, a.y), c, DVec2::new(a.x, c.y)];
    [0, 1, 2, 3].map(|k| Shape::Line {
        a: p[k],
        b: p[(k + 1) % 4],
    })
}

/// What shows in the drawing after that doesn't in the one before, or elsewhere; what no longer
/// shows; and the curves that are in both but elsewhere. `texts` is where texts were.
fn differing(
    before: &Document,
    after: &Session,
    texts: &BTreeMap<TextId, Bounds>,
) -> (Vec<Shape>, Vec<Shape>, BTreeSet<EntityId>) {
    let now = &after.editor.doc;
    let (mut new, mut gone, mut moved) = (Vec::new(), Vec::new(), BTreeSet::new());
    let shown = |doc: &Document, id: EntityId| doc.shape(id).filter(|_| doc.is_visible(id));
    for (id, _) in now.iter().filter(|(_, e)| !e.kind.is_point()) {
        let was = before.shape(id);
        if was.is_some() && was != now.shape(id) {
            moved.insert(id);
        }
        if let Some(shape) = shown(now, id).filter(|s| shown(before, id) != Some(*s)) {
            new.push(shape);
        }
    }
    for (id, _) in before.iter().filter(|(_, e)| !e.kind.is_point()) {
        if let Some(shape) = shown(before, id).filter(|_| shown(now, id).is_none()) {
            gone.push(shape);
        }
    }
    let on = |doc: &Document, layer: LayerId| doc.layer(layer).is_some_and(|l| l.visible);
    let copy = |doc: &Document, id: InstanceId| -> Vec<Shape> {
        if !doc.instance(id).is_some_and(|i| on(doc, i.layer)) {
            return Vec::new();
        }
        (doc.instance_items(id).iter())
            .map(|i| i.shape)
            .filter(|s| !matches!(s, Shape::Point(_)))
            .collect()
    };
    for (id, _) in now.instances() {
        let shapes = copy(now, id);
        if copy(before, id) != shapes {
            new.extend(shapes);
        }
    }
    for (id, _) in before.instances() {
        if copy(now, id).is_empty() {
            gone.extend(copy(before, id));
        }
    }
    let text = |doc: &Document, id: TextId| doc.text(id).filter(|t| on(doc, t.layer)).cloned();
    for (id, _) in now.texts() {
        if let Some(t) = text(now, id).filter(|t| text(before, id).as_ref() != Some(t)) {
            let o = after.editor.text_outline(id).map(|o| o.bounds);
            let at = Bounds {
                min: t.at,
                max: t.at,
            };
            new.extend(outline(o.filter(|b| !b.is_empty()).unwrap_or(at)));
        }
    }
    for (id, b) in texts.iter().filter(|(_, b)| !b.is_empty()) {
        if text(before, *id).is_some() && text(now, *id).is_none() {
            gone.extend(outline(*b));
        }
    }
    (new, gone, moved)
}
