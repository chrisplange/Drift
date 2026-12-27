//! The Align tool's bar: flush or parallel, and whether the whole shape moves or one side.

use crate::*;

impl DriftApp {
    pub(crate) fn align_tool_bar(&mut self, ui: &mut egui::Ui) {
        let Some(ask) = self.tool.align_ask() else {
            return;
        };
        if let Some(parallel) =
            app::context_ui::choice(ui, ask.parallel, &[(false, "Flush"), (true, "Parallel")])
        {
            ask.parallel = parallel;
        }
        theme::bar_caption(ui, "P");
        theme::bar_divider(ui);
        if let Some(side) =
            app::context_ui::choice(ui, ask.side, &[(false, "Whole"), (true, "Side")])
        {
            ask.side = side;
        }
        theme::bar_divider(ui);
        theme::bar_caption(ui, "Space flips");
    }
}
