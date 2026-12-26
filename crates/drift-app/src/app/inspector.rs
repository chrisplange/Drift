//! The parts every Inspector is made of, drawn in one place so each kind of thing supplies
//! only what is its own: the head (what is picked, and its Layer row right under it), the
//! Arrange section, and Delete at the foot.
//!
//! An inspector reads, top to bottom: the head, the kind's own sections (each folds), then
//! Arrange, and Delete where the bar over the canvas has no bin for the kind.

use crate::*;

impl DriftApp {
    /// An inspector's head: its title (the kind's icon, what is picked, and a line of
    /// detail), then the Layer row every inspector shows first (#300). The row is there
    /// only when what is picked is on a layer.
    pub(crate) fn inspector_head(
        &mut self,
        ui: &mut egui::Ui,
        icon: Option<ToolKind>,
        name: &str,
        detail: &str,
    ) {
        app::panels::title(ui, icon, name, detail);
        self.inspector_layer_row(ui);
    }

    /// The Arrange section: the four steps up and down the stack. One section for every
    /// kind, so folding it for one folds it for all.
    pub(crate) fn inspector_arrange(&mut self, ui: &mut egui::Ui) {
        if theme::fold_header(ui, "inspector_arrange", "Arrange", true) {
            self.arrange_icons(ui);
        }
    }
}

/// Delete, at an inspector's foot: whether it was clicked. For the kinds the bar over the
/// canvas has no bin for (the Delete key does it everywhere).
pub(crate) fn delete(ui: &mut egui::Ui) -> bool {
    ui.add_space(12.0);
    theme::danger_button(ui, "Delete").clicked()
}
