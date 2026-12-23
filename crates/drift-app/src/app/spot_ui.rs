//! Levels, coordinates and slopes in the Inspector, and picking the point one is measured from.

use drift_core::{Anchor, Annotation, AnnotationId, Document, Shape, SlopeFormat, SpotKind};
use eframe::egui::{self, PointerButton};

use crate::overlay::ScreenMap;
use crate::*;

/// The rows of a spot marker `a`: what it reads, from where, and the text round it. True when
/// the point it measures from is to be picked.
pub(crate) fn spot_rows(
    ui: &mut egui::Ui,
    doc: &Document,
    a: &mut Annotation,
    style: &drift_core::DraftStyle,
) -> bool {
    let said = notes::spot_text(doc, a, style);
    let Annotation::Spot {
        at,
        what,
        label,
        prefix,
        suffix,
        text,
    } = a
    else {
        return false;
    };
    if let Some(said) = said {
        ui.label(said);
    }
    theme::section(ui, "Reads");
    let on_line = matches!(at, Anchor::Curve { curve, .. }
        if matches!(doc.shape(*curve), Some(Shape::Line { .. })));
    let kinds = [
        (SpotKind::Level { datum: what.from() }, "Level"),
        (SpotKind::Coordinates { base: what.from() }, "X, Y"),
        (
            SpotKind::Slope {
                show: SlopeFormat::Ratio,
            },
            "Slope",
        ),
    ];
    let now = kinds
        .iter()
        .position(|(k, _)| std::mem::discriminant(k) == std::mem::discriminant(what))
        .unwrap_or(0);
    // (Only a line has a slope.)
    let offered: Vec<(usize, &str)> = kinds
        .iter()
        .enumerate()
        .take(if on_line { 3 } else { 2 })
        .map(|(k, (_, name))| (k, *name))
        .collect();
    if let Some(k) = theme::segmented(ui, now, &offered)
        && k != now
    {
        *what = kinds[k].0;
        if matches!(what, SpotKind::Level { .. }) {
            label.y = 0.0;
        }
    }
    let mut pick = false;
    match what {
        SpotKind::Slope { show } => {
            theme::row(ui, "Written", |ui| {
                let ways = SlopeFormat::ALL.map(|f| (f, f.label()));
                if let Some(f) = theme::segmented(ui, *show, &ways) {
                    *show = f;
                }
            });
        }
        SpotKind::Level { .. } | SpotKind::Coordinates { .. } => {
            theme::row(ui, "From", |ui| {
                pick = ui
                    .button(match what.from() {
                        Some(_) => "A point",
                        None => "Origin",
                    })
                    .on_hover_text("Click, then pick the point to measure from")
                    .clicked();
                if what.from().is_some()
                    && ui
                        .button("Origin")
                        .on_hover_text("Measure from the drawing's origin")
                        .clicked()
                {
                    *what = what.measured_from(None);
                }
            });
        }
    }
    theme::section(ui, "Text");
    for (name, words, hint) in [
        ("Prefix", prefix, "FFL"),
        ("Suffix", suffix, "TYP"),
        ("Instead", text, "The value"),
    ] {
        theme::row(ui, name, |ui| {
            let field = theme::field(
                ui,
                egui::TextEdit::singleline(words)
                    .hint_text(hint)
                    .desired_width(ui.available_width()),
            );
            if name == "Instead" {
                field.on_hover_text("Written in place of the value");
            }
        });
    }
    pick
}

impl DriftApp {
    /// The next click picks the point the marker `id` measures from.
    pub(crate) fn pick_measured_from(&mut self, ui: &egui::Ui, id: AnnotationId) {
        self.drawing.picking_from = Some(id);
        let now = ui.input(|i| i.time);
        self.set_status(
            "Click the point to measure from · Esc to stop".into(),
            false,
            now,
        );
    }

    /// A click while the point a marker measures from is being picked. True if it was used.
    pub(crate) fn measured_from_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        map: &ScreenMap,
        pos: Option<egui::Pos2>,
    ) -> bool {
        // (It is given up once something else is picked.)
        let picked = self.drawing.editor.selected_annotation;
        self.drawing.picking_from = self.drawing.picking_from.filter(|id| picked == Some(*id));
        let Some(id) = self.drawing.picking_from else {
            return false;
        };
        if pos.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let clicked = response.clicked_by(PointerButton::Primary);
        let Some(at) = pos.filter(|_| clicked) else {
            // (It keeps the pointer meanwhile: nothing else lights up or is dragged.)
            return pos.is_some();
        };
        self.guarded("while picking the point to measure from", |app| {
            let Anchor::Point(point) = app.leader_anchor(map, at) else {
                app.status_next = Some("Click a point".into());
                return;
            };
            app.drawing.picking_from = None;
            let ed = &mut app.drawing.editor;
            if let Some(Annotation::Spot {
                at,
                what,
                label,
                prefix,
                suffix,
                text,
            }) = ed.doc.annotation(id).cloned()
            {
                let moved = Annotation::Spot {
                    at,
                    what: what.measured_from(Some(point)),
                    label,
                    prefix,
                    suffix,
                    text,
                };
                ed.doc.begin();
                if ed.doc.set_annotation(id, moved).is_err() {
                    app.status_next = Some("Click a point".into());
                }
                app.drawing.editor.commit("Measured from");
            }
        });
        true
    }
}
