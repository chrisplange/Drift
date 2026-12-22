//! Tracing a sheet: another sheet's page ghosted on the paper under the one being laid out,
//! in one flat tint, and its views' frames to line this sheet's views up with, so a view
//! lands where its counterpart sits on the other sheet. Of the session only: nothing of it
//! is saved, printed or exported.

use drift_core::{PlacedView, Rgb, SheetId};
use drift_draft::page::{Drawing, Prim, on_paper};

use crate::app::sheet_editor::sheet_label;
use crate::*;

/// How strongly a traced sheet shows at first, and the faintest and strongest it gets.
pub(crate) const STRENGTH: f32 = 0.35;
const FAINTEST: f32 = 0.1;
const STRONGEST: f32 = 1.0;
/// The traced page's one colour, at full strength.
const TINT: Rgb = Rgb([24, 110, 232]);
/// A traced page's filled areas are this much of its lines' strength, so they don't blot
/// out what is drawn on them.
const FILLS: f64 = 0.25;

/// `page` with every `Insert` drawn out and everything in the trace's tint at `strength`:
/// lines and text at it, filled areas fainter. (Masks stay paper-white wherever they are
/// painted.)
fn tinted(page: &Drawing, strength: f32) -> Drawing {
    let mut d = page.exploded().into_owned();
    recolour(&mut d, strength);
    d
}

/// Put a page already [`tinted`] at another `strength`.
fn recolour(d: &mut Drawing, strength: f32) {
    let strength = f64::from(strength.clamp(0.0, 1.0));
    let (line, fill) = (on_paper(TINT, strength), on_paper(TINT, strength * FILLS));
    for item in &mut d.items {
        let filled = match &item.prim {
            Prim::Fill { .. } => true,
            Prim::Hatch(h) => h.pattern.is_none(),
            _ => false,
        };
        item.pen.color = if filled { fill } else { line };
        // (Its own opacity would thin the tint again.)
        if let Prim::Hatch(h) = &mut item.prim {
            h.opacity = 1.0;
        }
    }
}

/// What a sheet's menu offers about tracing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TraceOffer {
    /// Trace this sheet under the one shown.
    Trace,
    /// Stop tracing (this sheet is the one traced, or the one shown over a traced one).
    Stop,
}

impl DriftApp {
    /// The sheet traced under the one shown, if there is one: it still exists, and isn't the
    /// sheet shown itself (which would be traced under itself).
    pub(crate) fn traced_sheet(&self) -> Option<SheetId> {
        self.drawing.view.trace.filter(|t| {
            self.drawing.view.sheet_preview
                && self.drawing.editor.doc.sheet(*t).is_some()
                && self.current_sheet() != Some(*t)
        })
    }

    /// Whether a sheet is set to be traced (it shows while another sheet does).
    pub(crate) fn tracing(&self) -> bool {
        self.drawing
            .view
            .trace
            .is_some_and(|t| self.drawing.editor.doc.sheet(t).is_some())
    }

    /// What the menu of sheet `id` offers about tracing: to trace it, on any sheet but the
    /// one shown; to stop, on the sheet traced and on the one shown over it.
    pub(crate) fn trace_offer(&self, id: SheetId) -> Option<TraceOffer> {
        if !self.drawing.view.sheet_preview {
            return None;
        }
        let shown = self.current_sheet() == Some(id);
        if self.drawing.view.trace == Some(id) || (shown && self.traced_sheet().is_some()) {
            Some(TraceOffer::Stop)
        } else {
            (!shown).then_some(TraceOffer::Trace)
        }
    }

    /// Trace sheet `id` under the sheet shown.
    pub(crate) fn trace_sheet(&mut self, id: SheetId) {
        let Some(sheet) = self.drawing.editor.doc.sheet(id) else {
            return;
        };
        self.status_next = Some(format!(
            "Tracing {} under this sheet: views line up with its views",
            sheet_label(sheet)
        ));
        self.drawing.view.trace = Some(id);
    }

    /// Stop tracing.
    pub(crate) fn stop_tracing(&mut self) {
        self.drawing.view.trace = None;
        self.drawing.trace_cache = None;
    }

    /// The traced sheet's views, as placed on it: what a view dragged on the sheet shown
    /// can line up with.
    pub(crate) fn traced_views(&self) -> Vec<PlacedView> {
        let doc = &self.drawing.editor.doc;
        self.traced_sheet()
            .and_then(|t| doc.sheet(t))
            .map(|s| doc.placed_views(s))
            .unwrap_or_default()
    }

    /// Build the traced sheet's page in its tint, if the document, the sheet traced or the
    /// strength has changed since it was last built; let go of it when nothing is traced.
    pub(crate) fn refresh_trace_cache(&mut self, painter: &egui::Painter) {
        let Some(id) = self.traced_sheet() else {
            // (A traced sheet that is gone is traced no longer; one that is merely the
            // sheet shown comes back under the next sheet.)
            if !self.tracing() {
                self.drawing.view.trace = None;
            }
            self.drawing.trace_cache = None;
            return;
        };
        let revision = self.drawing.editor.doc.revision();
        let strength = self.drawing.view.trace_strength;
        match &mut self.drawing.trace_cache {
            Some((r, s, at, _)) if *r == revision && *s == id && *at == strength => {}
            Some((r, s, at, d)) if *r == revision && *s == id => {
                recolour(d, strength);
                *at = strength;
            }
            _ => {
                let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
                    return;
                };
                let page = self.sheet_page(painter, id, &sheet);
                self.drawing.trace_cache = Some((revision, id, strength, tinted(&page, strength)));
            }
        }
    }

    /// The traced page on the paper, under the page shown.
    pub(crate) fn paint_trace(
        &self,
        painter: &egui::Painter,
        to_screen: impl Fn(DVec2) -> egui::Pos2,
        zoom: f32,
    ) {
        if let Some((_, _, _, d)) = &self.drawing.trace_cache {
            crate::output::paint_drawing(painter, d, to_screen, zoom);
        }
    }

    /// The traced sheet in the sheet rail: with `names`, a chip with its number and a close
    /// button over a slider for how strongly it shows; as a tile, the same in a menu.
    pub(crate) fn trace_rail(&mut self, ui: &mut egui::Ui, names: bool, edge: f32) {
        use crate::app::rail;
        let Some(sheet) = self
            .traced_sheet()
            .and_then(|t| self.drawing.editor.doc.sheet(t))
        else {
            return;
        };
        let label = sheet_label(sheet);
        let number = match sheet.fields.number.trim() {
            "" => sheet.name.clone(),
            n => n.to_owned(),
        };
        if names {
            ui.add_space(7.0);
            let color = theme::neutrals(ui.visuals().dark_mode).secondary;
            theme::caps_header_in(ui, "Tracing", color);
            ui.add_space(2.0);
            self.trace_controls(ui, &number, &label);
            return;
        }
        rail::group_line(ui);
        let size = egui::vec2(rail::TILE_WIDTH, rail::TILE);
        let name = format!("Tracing {number}");
        let tile = icons::tool_tile(ui, size, true, &name, |p, r, c| {
            icons::glyph(p, r.shrink(1.0), icons::Glyph::Eye, c);
        });
        rail::tip_beside(&tile, edge, |ui| {
            theme::command_tip(
                ui,
                &name,
                "",
                "This sheet is ghosted under the one shown. Click for how strongly it shows, \
                 or to stop",
            );
        });
        egui::Popup::menu(&tile)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(150.0);
                self.trace_controls(ui, &number, &label);
            });
    }

    /// The chip (the traced sheet's `number`, and a close button that stops tracing) and the
    /// strength slider. `label` is the sheet in full.
    fn trace_controls(&mut self, ui: &mut egui::Ui, number: &str, label: &str) {
        let dark = ui.visuals().dark_mode;
        let mut stop = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let room = ui.available_width() - 24.0;
            let chip = ui
                .allocate_ui(egui::vec2(room.max(20.0), 22.0), |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(number)
                                .color(theme::accent(dark))
                                .strong(),
                        )
                        .truncate(),
                    )
                })
                .inner;
            chip.on_hover_text(format!("{label} is traced under this sheet"));
            let close = theme::close_button(ui);
            close.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Stop tracing")
            });
            stop = close.clicked();
        });
        let mut strength = self.drawing.view.trace_strength;
        let width = ui.spacing().slider_width;
        ui.spacing_mut().slider_width = ui.available_width().max(60.0);
        let slider = theme::slider_bare(
            ui,
            egui::Slider::new(&mut strength, FAINTEST..=STRONGEST)
                .text("Trace strength")
                .step_by(0.05),
        );
        ui.spacing_mut().slider_width = width;
        let at = (strength - FAINTEST) / (STRONGEST - FAINTEST);
        theme::paint_slider(ui, &slider, at);
        slider.on_hover_text("How strongly the traced sheet shows");
        self.drawing.view.trace_strength = strength.clamp(FAINTEST, STRONGEST);
        if stop {
            self.stop_tracing();
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_draft::page::Pen;

    #[test]
    fn a_traced_page_is_one_tint_with_fainter_fills() {
        let mut page = Drawing::new(DVec2::new(100.0, 100.0));
        let red = Pen::new(0.25).with_color(Rgb([200, 0, 0]));
        page.line("0", red, DVec2::ZERO, DVec2::new(10.0, 0.0));
        page.filled_rect("0", Pen::new(0.0), DVec2::ZERO, DVec2::new(5.0, 5.0));
        let mut d = tinted(&page, 1.0);
        assert_eq!(d.items[0].pen.color, TINT);
        assert_eq!(d.items[1].pen.color, on_paper(TINT, FILLS));
        // Fainter: nearer the paper's white, and still one colour for the lines.
        recolour(&mut d, 0.2);
        assert_eq!(d.items[0].pen.color, on_paper(TINT, 0.2));
        assert!(d.items[0].pen.color.0[0] > TINT.0[0]);
        // The page it was made from is as it was.
        assert_eq!(page.items[0].pen.color, Rgb([200, 0, 0]));
    }
}
