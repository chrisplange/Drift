//! One-shot messages from an editor to the UI.

use drift_core::{Constraint, ConstraintId, DVec2, EntityId};

/// What an edit or a tool left for the UI to act on once: the UI takes each when it handles
/// it; a client without a UI reads `notice` and ignores the rest.
#[derive(Default)]
pub struct Outbox {
    /// A message for the UI explaining a refused edit, or something that went wrong: shown as
    /// an error.
    pub notice: Option<String>,
    /// A message for the UI that only says what a done edit did (relations it took off, what
    /// went with it): shown plainly, not as an error (see [`Outbox::inform`]).
    pub info: Option<String>,
    /// Geometry the last commit put far off (see [`drift_core::FAR_MM`]), for the UI to
    /// warn about: an import lists it in its report, anything else says so in the status bar.
    pub far_off: Vec<EntityId>,
    /// A dimension just created by a tool, whose value the UI should let the user type.
    pub pending_edit: Option<ConstraintId>,
    /// A dimension refused because it would over-define the sketch, with its label placement:
    /// the UI offers to add it as a driven (reference) dimension instead.
    pub pending_driven: Option<(Constraint, Option<DVec2>)>,
    /// A swap just made (#244): the dimension it made driving and the history's
    /// [`recorded`](drift_core::History::recorded) count after it, so the value then typed
    /// into it can undo with it (see [`Editor::join_swap`](super::Editor::join_swap)).
    pub joins_swap: Option<(ConstraintId, u64)>,
    /// A box selection just made, for the app to pick the dimensions and annotations in it
    /// (they are laid out on screen).
    pub box_pick: Option<crate::picks::BoxPick>,
    /// A note just placed by a tool, whose text the UI should let the user type.
    pub pending_note_edit: Option<drift_core::AnnotationId>,
    /// A sheet note just placed by a tool (#432), whose text the UI should let the user type.
    pub pending_sheet_note_edit: Option<drift_core::SheetAnnotationId>,
    /// A sheet annotation just made by a tool, for the UI to pick.
    pub new_sheet_annotation: Option<drift_core::SheetAnnotationId>,
    /// A row of a sheet's dimensions just finished (#782), for the UI to pick together.
    pub sheet_row: Option<(drift_core::SheetId, Vec<drift_core::SheetAnnotationId>)>,
    /// A view just drawn with the View tool, for the UI to pick.
    pub new_view: Option<drift_core::ViewId>,
    /// The tool in hand is done (Base point has its one pick, Align was ended): the app goes
    /// back to the select tool.
    pub tool_done: bool,
    /// What edits did to fills beyond following their outlines, until taken (by the
    /// assistant's results; the app clears it).
    pub fill_changes: Vec<crate::fills::FillChange>,
    /// A click or box of the select tool that picked nothing while the Selection filter was
    /// narrowed, with the kinds it would have picked without the filter (the app adds the
    /// annotations, which it lays out, and says so).
    pub filtered_out: Option<FilteredOut>,
    /// What Walls from lines did last.
    pub from_lines: Option<crate::walls_from_lines::FromLinesReport>,
    /// A move of picked geometry that ended where it began, though the pointer went
    /// somewhere: the app explains what holds it (#513).
    pub stuck: Option<Stuck>,
}

/// A move that didn't move what it was moving (see [`Outbox::stuck`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Stuck {
    /// What was moved: points and curves.
    pub ids: Vec<EntityId>,
    /// Their defining points, which move as one.
    pub points: Vec<EntityId>,
    /// The way the pointer went.
    pub direction: DVec2,
}

/// What a select click or box would have picked but for the Selection filter (see
/// [`Outbox::filtered_out`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FilteredOut {
    /// The kinds it hit that the filter leaves out (empty when it hit no geometry, text,
    /// copy, fill or area: the app may still find annotations there).
    pub kinds: Vec<crate::editor::PickKind>,
    /// Where: the box, or for a click the point (a box of no size).
    pub rect: drift_core::Bounds,
    /// A box (dragged right to left: crossing), not a click.
    pub boxed: bool,
    pub crossing: bool,
}

impl Outbox {
    /// Say what a done edit did, plainly (`notice` stays for refusals and failures).
    pub fn inform(&mut self, text: impl Into<String>) {
        self.info = Some(text.into());
    }

    /// Whether a message is waiting already, of either kind.
    pub fn has_message(&self) -> bool {
        self.notice.is_some() || self.info.is_some()
    }
}
