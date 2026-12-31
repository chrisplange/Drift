//! The Inspector's skeleton: what every inspector is made of, in the order every one shows
//! it, drawn in one place so each kind of thing supplies only its own sections.
//!
//! Top to bottom an inspector reads:
//!
//! 1. the **head**: what is picked (the kind's icon, a name and a line of detail), then the
//!    Layer row right under it (#300), there when what is picked is on a layer;
//! 2. the kind's **own sections**, each of which folds;
//! 3. the **foot**: Arrange, Array, the kind's own actions, and Delete, in that order, each
//!    only where the kind asks for it.
//!
//! [`DriftApp::inspector`] walks [`KINDS`] and shows the first whose selection it is. A kind
//! is a function that returns false at once when the selection isn't its own; otherwise it
//! draws its head through the [`Skeleton`] it is handed ([`Skeleton::head`], or
//! [`Skeleton::title`] for what has no layer), then its sections, and says what its foot
//! holds ([`Skeleton::foot`]). The skeleton draws the foot. A kind that has just done away
//! with what was picked (exploded it, say) returns true without a foot.
//!
//! On a sheet the Inspector is the sheet editor's (`sheet_editor::sheet_inspector`).

use crate::*;

/// What an inspector's foot holds, in the order it is drawn.
#[derive(Default)]
pub(crate) struct Foot {
    /// The Arrange section: the four steps up and down the stack.
    pub arrange: bool,
    /// The Array section (an array of what is picked).
    pub array: bool,
    /// The kind's own actions: buttons under the sections.
    pub actions: Option<fn(&mut DriftApp, &mut egui::Ui)>,
    /// Delete, for the kinds the bar over the canvas has no bin for (the Delete key does it
    /// everywhere): what the button deletes.
    pub delete: Option<Delete>,
}

/// What an inspector's Delete button deletes.
pub(crate) enum Delete {
    /// What is picked.
    Selection,
    /// A text.
    Text(drift_core::TextId),
    /// What is picked, and these curves with it (a shape's outline, with its fill).
    With(Vec<drift_core::EntityId>),
    /// Openings: their walls close up.
    Openings(Vec<drift_core::OpeningId>),
    /// A dimension.
    Dimension(drift_core::ConstraintId),
}

/// One inspector as it is drawn: its head goes through here, and its foot is kept until its
/// sections are done.
#[derive(Default)]
pub(crate) struct Skeleton {
    headed: bool,
    foot: Foot,
}

impl Skeleton {
    /// The head of a thing on a layer: its title, then its Layer row.
    pub(crate) fn head(
        &mut self,
        app: &mut DriftApp,
        ui: &mut egui::Ui,
        icon: Option<ToolKind>,
        name: &str,
        detail: &str,
    ) {
        self.title(ui, icon, name, detail);
        app.inspector_layer_row(ui);
    }

    /// The head of what has no layer of its own (a tool's settings, a dimension, a room):
    /// its title alone.
    pub(crate) fn title(
        &mut self,
        ui: &mut egui::Ui,
        icon: Option<ToolKind>,
        name: &str,
        detail: &str,
    ) {
        debug_assert!(!self.headed, "an inspector has one head");
        self.headed = true;
        app::panels::title(ui, icon, name, detail);
    }

    /// What the foot holds: said once the kind's sections are drawn.
    pub(crate) fn foot(&mut self, foot: Foot) {
        self.foot = foot;
    }
}

/// A kind of inspector: draws it and returns true when the selection is its own.
type Kind = fn(&mut DriftApp, &mut egui::Ui, &mut Skeleton) -> bool;

/// Every inspector of the model, in the order they are tried: the first whose selection it
/// is shows. The last takes whatever is left (curves, a region, nothing).
const KINDS: [(&str, Kind); 15] = [
    ("fill tool", DriftApp::fill_tool_inspector),
    ("room", DriftApp::room_inspector),
    ("opening", DriftApp::opening_inspector),
    ("wall", DriftApp::wall_inspector),
    ("offset", DriftApp::offset_inspector),
    ("sweep", DriftApp::sweep_inspector),
    ("array", DriftApp::array_inspector),
    ("mixed", DriftApp::mixed_inspector),
    ("annotation", DriftApp::annotation_inspector),
    ("text", DriftApp::text_inspector),
    ("block copy", DriftApp::instance_inspector),
    ("shape", DriftApp::shape_inspector),
    ("fill", DriftApp::fill_inspector),
    ("dimension", DriftApp::dimension_inspector),
    ("curves", DriftApp::curves_inspector),
];

impl DriftApp {
    /// The Inspector's contents.
    pub(crate) fn inspector(&mut self, ui: &mut egui::Ui) {
        // On a sheet, the Inspector shows what is picked there.
        if self.drawing.view.sheet_preview {
            self.sheet_inspector(ui);
            return;
        }
        self.block_edit_banner(ui);
        self.walls_from_lines_report(ui);
        let mut skeleton = Skeleton::default();
        let shown = KINDS
            .iter()
            .find(|(_, kind)| kind(self, ui, &mut skeleton))
            .map(|(name, _)| *name);
        debug_assert!(shown.is_some(), "the last kind takes what is left");
        let foot = std::mem::take(&mut skeleton.foot);
        if foot.arrange && theme::fold_header(ui, "inspector_arrange", "Arrange", true) {
            self.arrange_icons(ui);
        }
        if foot.array {
            self.array_panel(ui, ui.input(|i| i.time));
        }
        if let Some(actions) = foot.actions {
            actions(self, ui);
        }
        if let Some(what) = foot.delete {
            ui.add_space(12.0);
            if theme::danger_button(ui, "Delete").clicked() {
                let ed = &mut self.drawing.editor;
                match what {
                    Delete::Selection => ed.delete_selection(),
                    Delete::Text(id) => ed.remove_text(id),
                    Delete::With(curves) => {
                        ed.selection.extend(curves);
                        ed.delete_selection();
                    }
                    Delete::Openings(openings) => {
                        ed.delete_openings(&openings);
                    }
                    Delete::Dimension(id) => ed.remove_constraint(id),
                }
            }
        }
        ui.add_space(10.0);
    }
}
