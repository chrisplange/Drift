//! The last-resort guard around the drawing's interactive steps (#440): what the tool in hand
//! does with the pointer and the keys, and a command (from the palette, a menu or a key).
//! A bug there (a panic) must not close the window and lose the drawing. The step is ended,
//! the drawing put back exactly as it was before it, the tool put down, and the status line
//! says what went wrong. The panic is in `crash.log`, as every caught one is.
//!
//! The guard is `drift_platform::crash::catch`, as for imports and the assistant's calls
//! (#216). In the browser a panic aborts, so there it guards nothing.

use drift_edit::editor::Editor;
use drift_edit::tools::{Input, Tool, ToolKey, ToolKind};

use crate::DriftApp;
use crate::commands::{self, Command};

impl DriftApp {
    /// Let the tool in hand do `f` with the drawing's editor, guarded. `None` if it failed.
    pub(crate) fn with_tool<T>(
        &mut self,
        f: impl FnOnce(&mut dyn Tool, &mut Editor) -> T,
    ) -> Option<T> {
        let what = Self::tool_name(self.tool.kind());
        self.guarded(&what, |app| {
            let ed = &mut app.drawing.editor;
            let kept = app.drawing.coordinate_base.and_then(|d| d.base_axes(ed));
            app.tool.set_base_axes(kept);
            f(app.tool.as_mut(), ed)
        })
    }

    /// Hand `input` to the tool in hand, guarded.
    pub(crate) fn tool_input(&mut self, input: Input) {
        // A point clicked on is a guide source at once.
        let clicked = match &input {
            Input::Click(p, _) | Input::DragStart(p, _) => drift_edit::guides::source_under(p),
            _ => None,
        };
        self.with_tool(|tool, ed| tool.handle(input, ed));
        // (A row of sheet dimensions it just finished is picked: #782.)
        self.pick_sheet_row();
        if let Some(snap) = clicked
            && self.tool.is_busy()
        {
            self.drawing.guide_sources.add(snap);
        }
    }

    /// Abandon what the tool in hand is doing, guarded. False if there was nothing to cancel.
    /// (If cancelling failed, the tool is put down: there was something.)
    pub(crate) fn tool_cancel(&mut self) -> bool {
        let had = self.with_tool(|tool, ed| tool.cancel(ed)).unwrap_or(true);
        self.pick_sheet_row();
        had
    }

    /// Hand a modal key to the tool in hand, guarded, with the pointer where it is now (if
    /// over the canvas). False if the tool doesn't use the key, or it failed.
    pub(crate) fn tool_modal_key(&mut self, key: ToolKey) -> bool {
        let pointer = self.drawing.view.pointer;
        self.tool_modal_key_at(key, pointer)
    }

    /// [`DriftApp::tool_modal_key`] with the pointer at `pointer`.
    pub(crate) fn tool_modal_key_at(
        &mut self,
        key: ToolKey,
        pointer: Option<drift_edit::editor::Pointer>,
    ) -> bool {
        self.with_tool(|tool, ed| tool.key(key, pointer.as_ref(), ed))
            .unwrap_or(false)
    }

    /// Where something went wrong in the tool `kind`, for the status line (see
    /// [`DriftApp::guarded`]).
    fn tool_name(kind: ToolKind) -> String {
        format!("in the {} tool", kind.label())
    }

    /// Where something went wrong in `command`, for the status line (see
    /// [`DriftApp::guarded`]).
    pub(crate) fn command_name(command: Command) -> String {
        match command {
            Command::Tool(kind) => Self::tool_name(kind),
            _ => commands::spec(command).map_or_else(
                || "in that command".to_owned(),
                |s| format!("in {}", s.title.trim_end_matches('…')),
            ),
        }
    }

    /// Do `step`. If it panics: what it had begun is rolled back and the steps it had
    /// recorded taken off the undo history (unrecorded, so Redo can't bring them back), so the
    /// drawing and its history are as before it; the tool in hand is put down (the select
    /// tool takes over); and the status line says "Something went wrong `what`", so `what`
    /// says where: "in the Line tool", "in Select all", "while moving the note". `None` then.
    pub(crate) fn guarded<T>(
        &mut self,
        what: &str,
        step: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        self.guard(what, false, step)
    }

    /// [`DriftApp::guarded`] for Undo and Redo. They apply a step outside a transaction, so a
    /// panic part way through can leave it half applied, with nothing to roll back: the status
    /// line says the drawing may be partly changed.
    pub(crate) fn guarded_history<T>(
        &mut self,
        what: &str,
        step: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        self.guard(what, true, step)
    }

    fn guard<T>(
        &mut self,
        what: &str,
        applies_history: bool,
        step: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        let history = &self.drawing.editor.history;
        let before = (history.recorded(), history.undo_depth());
        match drift_platform::crash::catch(|| step(self)) {
            Ok(out) => Some(out),
            Err(_) => {
                self.recover_from_panic(what, before, applies_history);
                None
            }
        }
    }

    /// A step that began with `recorded` steps in the history, `depth` of them to undo,
    /// panicked: undo all of it, and say how that went.
    fn recover_from_panic(
        &mut self,
        what: &str,
        (recorded, depth): (u64, usize),
        applies_history: bool,
    ) {
        let ed = &mut self.drawing.editor;
        if ed.doc.in_transaction() {
            ed.doc.rollback();
        }
        // Steps it had committed before the panic: undone and forgotten. (Steps squashed
        // together count as one, so this is how many it added.)
        let added = ed.history.recorded().saturating_sub(recorded);
        if added > 0 {
            ed.history.discard_last(added as usize, &mut ed.doc);
        }
        // What it had to say is moot now.
        ed.out.notice = None;
        ed.out.info = None;
        ed.out.fill_changes.clear();
        ed.highlight.clear();
        ed.preview_hidden.clear();
        ed.chain_preview = None;
        ed.forget_chain_hover();
        ed.region_motion = None;
        ed.hovered = None;
        ed.reach = None;
        ed.hovered_fill = None;
        ed.pick_cycle.reset();
        // The tool is put down without asking it to cancel: it is in a state nobody
        // planned for, and the drawing is already back.
        self.tool = ToolKind::Select.create();
        self.drawing.typing = None;
        self.drawing.view.keynote_tool = None;
        self.drawing.guide_sources.clear();
        self.drawing.editor.sync();
        // Fewer steps to undo than before it: one it took off the history to amend (an
        // edit's fills following it, on a big drawing) was rolled back with it, and is gone.
        let lost = self.drawing.editor.history.undo_depth() < depth;
        let outcome = if applies_history {
            "the drawing may be partly changed, so check it"
        } else if lost {
            "your last edit was lost"
        } else {
            "your drawing is unchanged"
        };
        self.status_error_next = Some(format!(
            "Something went wrong {what}, so it was stopped; {outcome} (the details are in \
             Drift's crash log)"
        ));
    }
}

#[cfg(test)]
thread_local! {
    /// Tests: make this command panic part way through an edit, as a bug in it would.
    pub(crate) static PANIC_IN_COMMAND: std::cell::Cell<Option<Command>> =
        const { std::cell::Cell::new(None) };
    /// Tests: make a note's drag panic once it has moved the note.
    pub(crate) static PANIC_IN_NOTE_DRAG: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    /// Tests: make a dimension label's drag panic once it has moved the label.
    pub(crate) static PANIC_IN_DIMENSION_DRAG: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}
