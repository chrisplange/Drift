//! The Align tool's bar (flush or parallel, and whether the whole shape moves or one side),
//! and lining up what is picked, once.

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

    /// Put what is picked flush with the line picked last, or parallel to it, leaving no
    /// relation: the quick bar's and the canvas menu's Once.
    pub(crate) fn align_picked(&mut self, parallel: bool, now: f64) {
        use drift_edit::align::{Aligned, Ask};
        let ed = &mut self.drawing.editor;
        let Some((reference, targets)) = ed.picked_to_align() else {
            return;
        };
        let ask = Ask {
            parallel,
            ..Ask::default()
        };
        match ed.align_all(&reference, &targets, ask) {
            Ok(Aligned::Moved) => {}
            Ok(Aligned::Already) => {
                let how = if parallel { "parallel" } else { "flush" };
                self.set_status(format!("Already {how}"), false, now);
            }
            Err(refused) => self.set_status(refused.why, true, now),
        }
    }
}
