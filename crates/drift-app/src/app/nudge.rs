//! How far the arrow keys nudge the selection (#693). The grid's minor step follows the
//! zoom and is sized for walls, so moving a chair a little took zooming in first. As in
//! Illustrator (Keyboard Increment) and Figma, a set distance is the default: 1/16" in an
//! imperial drawing, 1 mm in a metric one, or a length of your own; Shift is ten of it.
//! "Grid step" keeps the old way.

use eframe::egui;

use crate::DriftApp;
use crate::theme;

/// The default nudge text in an imperial and in a metric drawing.
const DEFAULT_IMPERIAL: &str = "1/16\"";
const DEFAULT_METRIC: &str = "1 mm";

/// Whether the arrow keys nudge by a set distance (typed with its units; empty: the
/// drawing's default) or by the grid step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Nudge {
    #[default]
    Distance,
    Grid,
}

impl DriftApp {
    /// The length one arrow-key press moves the selection, in millimetres.
    pub(crate) fn nudge_step(&self) -> f64 {
        if self.nudge == Nudge::Grid {
            return self.grid().minor;
        }
        self.nudge_length(&self.nudge_text_or_default())
            .unwrap_or_else(|| self.grid().minor)
    }

    /// The typed nudge distance, or the drawing's default when none is typed.
    fn nudge_text_or_default(&self) -> String {
        if !self.nudge_text.trim().is_empty() {
            return self.nudge_text.clone();
        }
        if self.imperial() {
            DEFAULT_IMPERIAL
        } else {
            DEFAULT_METRIC
        }
        .to_owned()
    }

    /// `text` as a positive length in millimetres (a bare number is in the drawing's unit).
    pub(crate) fn nudge_length(&self, text: &str) -> Option<f64> {
        let none = |_: &str| None;
        let unit = self.drawing.editor.doc.units().length;
        match drift_core::expr::evaluate_input(text, drift_core::Kind::Length, unit, &none) {
            Ok(r) if r.value > 1e-9 && r.value.is_finite() => Some(r.value),
            _ => None,
        }
    }

    /// The saved form: "grid", or the typed length (empty for the default).
    pub(crate) fn nudge_pref(&self) -> String {
        match self.nudge {
            Nudge::Grid => "grid".to_owned(),
            Nudge::Distance => self.nudge_text.clone(),
        }
    }

    pub(crate) fn set_nudge_pref(&mut self, saved: &str) {
        if saved == "grid" {
            self.nudge = Nudge::Grid;
        } else {
            self.nudge = Nudge::Distance;
            saved.clone_into(&mut self.nudge_text);
        }
    }

    /// Preferences → Editing → Move: how far the arrow keys nudge.
    pub(crate) fn nudge_prefs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Arrow keys nudge by");
            let options = [
                (Nudge::Distance, "A set distance"),
                (Nudge::Grid, "Grid step"),
            ];
            if let Some(n) = theme::segmented(ui, self.nudge, &options) {
                self.nudge = n;
            }
        });
        if self.nudge == Nudge::Grid {
            ui.label(
                egui::RichText::new(
                    "One minor grid step, which follows the zoom; Shift moves ten.",
                )
                .weak(),
            );
            return;
        }
        let id = egui::Id::new("nudge_text");
        let mut text = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| self.nudge_text.clone());
        let default = if self.imperial() {
            DEFAULT_IMPERIAL
        } else {
            DEFAULT_METRIC
        };
        let mut bad = false;
        ui.horizontal(|ui| {
            ui.label("Distance");
            let r = crate::theme::field(
                ui,
                egui::TextEdit::singleline(&mut text)
                    .desired_width(80.0)
                    .hint_text(default),
            );
            if r.lost_focus() {
                if text.trim().is_empty() || self.nudge_length(&text).is_some() {
                    self.nudge_text = text.trim().to_owned();
                } else {
                    bad = true;
                }
                text.clone_from(&self.nudge_text);
            }
            r.on_hover_text(
                "A length with units (1/8\", 0.5 mm; a bare number is in the drawing's unit). \
                 Empty: 1/16\" in imperial drawings, 1 mm in metric ones. Shift moves ten",
            );
        });
        if bad {
            ui.label(egui::RichText::new("Not a length").weak());
        }
        ui.data_mut(|d| d.insert_temp(id, text));
    }
}
