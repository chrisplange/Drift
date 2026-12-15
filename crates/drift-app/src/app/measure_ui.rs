//! The Measure tool's part in the app (#694): Copy takes its readout, and on a sheet its
//! line is drawn on the paper.

use eframe::egui;

use crate::overlay::ScreenMap;
use crate::*;

impl DriftApp {
    /// Copy with the Measure tool's readout shown: the readout goes on the clipboard as
    /// text, in place of the selection. Returns whether it did.
    pub(crate) fn copy_measurement(&mut self, ctx: &egui::Context) -> bool {
        let Some(text) = self.tool.copy_text(&self.drawing.editor) else {
            return false;
        };
        ctx.copy_text(text.clone());
        let now = ctx.input(|i| i.time);
        self.set_status(format!("Copied: {text}"), false, now);
        true
    }

    /// The Measure tool's line on the sheet's paper, with its ends.
    pub(crate) fn paint_paper_line(&self, painter: &egui::Painter, map: &ScreenMap, dark: bool) {
        let Some((a, b)) = self.tool.paper_line() else {
            return;
        };
        let accent = theme::accent(dark);
        let (a, b) = (map.to_screen(a), map.to_screen(b));
        painter.line_segment([a, b], egui::Stroke::new(1.5, accent));
        for at in [a, b] {
            painter.circle_filled(at, 3.0, accent);
        }
    }
}
