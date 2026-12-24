//! Typing into a field as one undo step (#604).
//!
//! A run of edits from one field, about one thing, joins one undo step: the keystrokes of a
//! name typed, or the frames of a value dragged. The run ends when that field loses the
//! keyboard (or the drag ends), when another step is made or undone in between, or when the
//! edit is about something else, so typing a second view's name straight after the first's
//! is a step of its own.

use crate::DriftApp;
use eframe::egui;

/// The run of typing that the last undo step came from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FieldTyping {
    /// What it is about: the thing (and, where one widget edits several, the field).
    key: String,
    /// The undo history as that step left it: a step made or undone since ends the run.
    depth: usize,
    recorded: u64,
    /// The widget with the keyboard or being dragged when the run began; `None` until the
    /// next frame reads it. When it no longer has either, the run is over.
    widget: Option<Option<egui::Id>>,
}

impl DriftApp {
    /// Whether a change of `key` made now joins the run of typing that made the last undo step,
    /// `label`.
    pub(crate) fn typing_goes_on(&self, label: &str, key: &str) -> bool {
        let history = &self.drawing.editor.history;
        self.drawing.field_typing.as_ref().is_some_and(|t| {
            t.key == key
                && t.depth == history.undo_depth()
                && t.recorded == history.recorded()
                && history.undo_label() == Some(label)
        })
    }

    /// Close the open step as `label`. With `key` (what is being typed or dragged), it joins
    /// the last undo step when that came from the same run of typing about the same thing.
    pub(crate) fn commit_typing(&mut self, label: &str, key: Option<&str>) {
        let continuing = key.is_some_and(|key| self.typing_goes_on(label, key));
        let ed = &mut self.drawing.editor;
        let tx = ed.doc.commit(label);
        if continuing {
            ed.history.merge_into_last(tx);
        } else {
            ed.history.push(tx);
        }
        ed.sync();
        self.drawing.field_typing = key.map(|key| FieldTyping {
            key: key.to_owned(),
            depth: ed.history.undo_depth(),
            recorded: ed.history.recorded(),
            widget: match &self.drawing.field_typing {
                Some(t) if continuing => t.widget,
                _ => None,
            },
        });
    }

    /// Once a frame, before the panels: a run of typing whose field no longer has the
    /// keyboard (or isn't being dragged) is over, so coming back to it starts a new step.
    pub(crate) fn end_stale_typing(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.drawing.field_typing else {
            return;
        };
        let now = ctx.memory(|m| m.focused()).or_else(|| ctx.dragged_id());
        match t.widget {
            None => match now {
                Some(id) => t.widget = Some(Some(id)),
                // A one-off change (a button, a preset): nothing to join.
                None => self.drawing.field_typing = None,
            },
            Some(was) if was != now => self.drawing.field_typing = None,
            Some(_) => {}
        }
    }
}
