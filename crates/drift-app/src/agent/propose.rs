//! Trying an assistant's calls on a copy of the drawing (#1068), to show what they would do
//! before the user says yes.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{Bounds, DVec2, Document, EntityId, InstanceId, Shape, StepThing};
use serde_json::{Value, json};

use super::{Live, Session, ToolOutput};

/// What a proposal is tried on, and with.
pub(crate) struct Trying<'a> {
    pub doc: &'a Document,
    pub prefs: &'a drift_edit::editor::EditPrefs,
    pub path: Option<std::path::PathBuf>,
    pub root: Option<std::path::PathBuf>,
    pub ctx: eframe::egui::Context,
    /// What was picked when it was proposed, which a script's `selection` is.
    pub picks: &'a (BTreeSet<EntityId>, BTreeSet<InstanceId>),
}

/// What the calls would do.
pub(crate) struct Tried {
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
}

/// Run `calls` on a copy of the drawing, as one batch. Nothing is written to files.
pub(crate) fn try_calls(on: Trying<'_>, calls: &Value, picture: bool) -> Result<Tried, String> {
    let mut s = Session::new();
    s.editor.doc = on.doc.clone();
    s.editor.prefs = on.prefs.clone();
    s.path = on.path;
    if let Some(root) = on.root {
        s = s.with_root(root);
    }
    s.ctx = Some(on.ctx);
    // (As in the window: a script may take what is picked there.)
    s.live = Some(Live::default());
    s.trying = true;
    s.editor.sync();
    s.editor.selection = on.picks.0.clone();
    s.editor.selected_instances = on.picks.1.clone();
    let before = s.editor.history.recorded();
    let out: ToolOutput = s.call("batch", &json!({ "calls": calls }));
    if out.is_error {
        let e = out.json["error"].as_str().map(str::to_owned);
        return Err(e.unwrap_or_else(|| out.json.to_string()));
    }
    if s.editor.history.recorded() == before {
        return Err(
            "these calls change nothing in the drawing: there is nothing to propose".into(),
        );
    }
    let counts = counted(&s);
    let (new, gone) = differing(on.doc, &s);
    let picture = picture
        .then(|| s.call("render", &json!({})).image)
        .flatten();
    Ok(Tried {
        results: out.json["results"].clone(),
        picture,
        new,
        gone,
        counts,
    })
}

/// What the last step added, changed and deleted, without what walls, arrays and the like
/// make of it, and points that curves are on.
fn counted(s: &Session) -> [BTreeMap<&'static str, usize>; 3] {
    let mut counts = [const { BTreeMap::new() }; 3];
    let Some(step) = s.editor.history.steps().last() else {
        return counts;
    };
    let mut made = s.editor.doc.generated_things();
    made.extend(step.generated());
    // (A dimension's place and its value are two changes to one thing.)
    let mut net: BTreeMap<StepThing, (bool, bool, bool)> = BTreeMap::new();
    for t in step.touched() {
        let n = net.entry(t.thing).or_insert((t.before, t.after, t.point));
        n.0 &= t.before;
        n.1 &= t.after;
    }
    for (thing, (before, after, point)) in net {
        if made.contains(&thing) || point {
            continue;
        }
        let kind = match thing {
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
    counts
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

/// What the drawing after has that the one before doesn't, and the other way round.
fn differing(before: &Document, after: &Session) -> (Vec<Shape>, Vec<Shape>) {
    let now = &after.editor.doc;
    let (mut new, mut gone) = (Vec::new(), Vec::new());
    let curves = |doc: &Document| -> Vec<(EntityId, Shape)> {
        (doc.iter().filter(|(_, e)| !e.kind.is_point()))
            .filter_map(|(id, _)| Some((id, doc.shape(id)?)))
            .collect()
    };
    for (id, shape) in curves(now) {
        if before.shape(id) != Some(shape) {
            new.push(shape);
        }
    }
    for (id, shape) in curves(before) {
        if !now.contains(id) {
            gone.push(shape);
        }
    }
    let copy = |doc: &Document, id: InstanceId| -> Vec<Shape> {
        (doc.instance_items(id).iter())
            .map(|i| i.shape)
            .filter(|s| !matches!(s, Shape::Point(_)))
            .collect()
    };
    for (id, _) in now.instances() {
        let shapes = copy(now, id);
        if before.instance(id).is_none() || copy(before, id) != shapes {
            new.extend(shapes);
        }
    }
    for (id, _) in before
        .instances()
        .filter(|(id, _)| now.instance(*id).is_none())
    {
        gone.extend(copy(before, id));
    }
    for (id, text) in now.texts().filter(|(id, t)| before.text(*id) != Some(*t)) {
        if let Some(o) = after
            .editor
            .text_outline(id)
            .filter(|o| !o.bounds.is_empty())
        {
            new.extend(outline(o.bounds));
        } else {
            new.extend(outline(Bounds {
                min: text.at,
                max: text.at,
            }));
        }
    }
    (new, gone)
}
