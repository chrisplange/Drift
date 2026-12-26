//! Measure: a distance, angle or area shown and copied, never added to the drawing (#694).
//! As SketchUp's Tape Measure, AutoCAD's MEASUREGEOM and Rhino's Distance: two points (with
//! every snap), a point then a line or circle, or a click inside a closed area. The readout
//! stays until the next pick or Esc. On a sheet it gives the paper distance too.

use super::*;
use crate::measure::{self, Measurement};
use crate::sheet_annotations::SheetPort;

/// A pick: where in the model, and on a sheet where on the paper and through which view.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Picked {
    at: DVec2,
    paper: Option<(DVec2, Option<SheetPort>)>,
}

impl Picked {
    fn of(ed: &Editor, at: DVec2) -> Self {
        Picked {
            at,
            paper: ed.on_sheet.map(|on| (on.paper, on.viewport)),
        }
    }
}

/// What was measured, and on a sheet the paper's two ends.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    /// `None` on a sheet when the picks weren't made through one view: the model
    /// distance means nothing then.
    model: Option<Measurement>,
    paper: Option<(DVec2, DVec2)>,
    /// The readout, in the drawing's units as they were when it was measured.
    text: String,
}

#[derive(Default)]
pub struct MeasureTool {
    first: Option<Picked>,
    shown: Option<Shown>,
    /// The pointer on the paper, while a sheet is shown.
    paper_hover: Option<DVec2>,
}

impl MeasureTool {
    /// The readout of what was measured last, as shown and copied.
    pub fn readout(&self) -> Option<&str> {
        self.shown.as_ref().map(|s| s.text.as_str())
    }

    fn show(&mut self, model: Option<Measurement>, paper: Option<(DVec2, DVec2)>, ed: &Editor) {
        let units = ed.doc.units();
        let model_text = model.map(|m| m.readout(&units));
        let text = match (paper, model_text) {
            (Some((a, b)), Some(m)) => {
                format!("Paper {} · Model: {m}", units.format_readout(a.distance(b)))
            }
            (Some((a, b)), None) => format!("Paper {}", units.format_readout(a.distance(b))),
            (None, Some(m)) => m,
            (None, None) => return,
        };
        self.shown = Some(Shown { model, paper, text });
    }

    /// The line or circle a second pick at `p` measures to: what the pointer snapped onto
    /// along it (not a point of it, nor a tangent point: that is measured to as a point),
    /// else the curve under the pointer when nothing snapped.
    fn curve_at(ed: &Editor, p: &Pointer) -> Option<EntityId> {
        use drift_geom::SnapKind as S;
        let id = match p.snap {
            Some(s) if matches!(s.kind, S::OnCurve | S::Perpendicular) => s.entity?,
            Some(s) if s.kind != S::Grid => return None,
            _ => reference_at(ed, p)?,
        };
        ed.doc
            .get(id)
            .is_some_and(|e| !e.kind.is_point())
            .then_some(id)
    }

    /// Whether a first pick at `p` is in empty space (no geometry snapped or under it),
    /// where a click measures the area round it.
    fn in_the_open(ed: &Editor, p: &Pointer) -> bool {
        p.snap.is_none_or(|s| s.kind == drift_geom::SnapKind::Grid) && reference_at(ed, p).is_none()
    }

    fn pick(&mut self, p: &Pointer, ed: &mut Editor) {
        let picked = Picked::of(ed, p.pos());
        let Some(first) = self.first.take() else {
            self.shown = None;
            // Off every view on a sheet there is no model to find an area in.
            let in_model = picked.paper.is_none_or(|(_, port)| port.is_some());
            if in_model
                && Self::in_the_open(ed, p)
                && let Some(area) = measure::area_at(&ed.regions(), p.raw)
            {
                self.show(Some(area), None, ed);
                return;
            }
            self.first = Some(picked);
            return;
        };
        let model = Self::curve_at(ed, p)
            .and_then(|c| measure::to_curve(&ed.doc, first.at, c))
            .unwrap_or(Measurement::Points {
                from: first.at,
                to: picked.at,
            });
        let (model, paper) = match (first.paper, picked.paper) {
            (Some((a, pa)), Some((b, pb))) => {
                let same_view = pa.is_some() && pa == pb;
                (same_view.then_some(model), Some((a, b)))
            }
            _ => (Some(model), None),
        };
        self.show(model, paper, ed);
    }
}

impl Tool for MeasureTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Measure
    }

    fn hint(&self) -> String {
        if let Some(text) = self.readout() {
            let copy = if cfg!(target_os = "macos") {
                "⌘C"
            } else {
                "Ctrl+C"
            };
            return format!("{text} · {copy} copies · click to measure again");
        }
        if self.first.is_some() {
            return "Click a second point, or a line or circle for the distance to it · Esc \
                    cancels"
                .into();
        }
        "Click two points, a point then a line or circle, or inside a closed area: nothing is \
         added"
            .into()
    }

    fn is_busy(&self) -> bool {
        self.first.is_some()
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        if let Some(on) = ed.on_sheet {
            self.paper_hover = Some(on.paper);
        }
        if let Input::Click(p, _) = input {
            self.pick(&p, ed);
        }
    }

    /// A right-click cancels, as Esc does: the first pick, or the readout.
    fn secondary_click(&mut self, ed: &mut Editor) {
        self.cancel(ed);
    }

    fn cancel(&mut self, _ed: &mut Editor) -> bool {
        let had = self.first.is_some() || self.shown.is_some();
        self.first = None;
        self.shown = None;
        had
    }

    fn snap_from(&self) -> Option<DVec2> {
        self.first.map(|f| f.at)
    }

    fn measurement(&self, p: &Pointer) -> Option<String> {
        if let Some(first) = self.first {
            let live = Measurement::Points {
                from: first.at,
                to: p.pos(),
            };
            return Some(live.readout(&p.units));
        }
        self.readout().map(str::to_owned)
    }

    fn preview(&self, pointer: Option<&Pointer>) -> Vec<SketchItem> {
        let ends = match (self.first, pointer) {
            (Some(first), Some(p)) => Some((first.at, p.pos())),
            (Some(first), None) => Some((first.at, first.at)),
            (None, _) => self.measured().and_then(|m| m.ends()),
        };
        let Some((a, b)) = ends else {
            return Vec::new();
        };
        let mut items = vec![preview_vertex(a), preview_vertex(b)];
        if a != b {
            items.push(preview(Shape::Line { a, b }));
        }
        items
    }

    fn measured(&self) -> Option<Measurement> {
        self.shown.as_ref()?.model
    }

    fn overlay(&self) -> Option<Overlay> {
        match self.measured()? {
            Measurement::Area { at, .. } => Some(Overlay::Region { at }),
            _ => None,
        }
    }

    fn copy_text(&self, _ed: &Editor) -> Option<String> {
        self.readout().map(str::to_owned)
    }

    fn paper_line(&self) -> Option<(DVec2, DVec2)> {
        match self.first {
            Some(Picked {
                paper: Some((a, _)),
                ..
            }) => Some((a, self.paper_hover.unwrap_or(a))),
            Some(_) => None,
            None => self.shown.as_ref()?.paper,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet_annotations::OnSheet;
    use drift_core::{SheetId, ViewId};

    fn click(tool: &mut MeasureTool, ed: &mut Editor, model: DVec2, paper: DVec2, port: bool) {
        ed.on_sheet = Some(OnSheet {
            keynote: None,
            sheet: SheetId(1),
            viewport: port.then_some(SheetPort {
                index: 0,
                view: ViewId(1),
                at: DVec2::ZERO,
            }),
            paper,
        });
        let at = Pointer::new(model, 0.5);
        tool.handle(Input::Click(at, Modifiers::default()), ed);
        ed.on_sheet = None;
    }

    /// On a sheet, through one view at 1:50: the paper distance and the model's.
    #[test]
    fn on_a_sheet_it_gives_the_paper_and_the_model_distance() {
        let mut ed = Editor::default();
        let mut tool = MeasureTool::default();
        let rev = ed.doc.revision();
        click(
            &mut tool,
            &mut ed,
            DVec2::ZERO,
            DVec2::new(10.0, 10.0),
            true,
        );
        assert!(tool.is_busy());
        let (model, paper) = (DVec2::new(3000.0, 4000.0), DVec2::new(70.0, 90.0));
        click(&mut tool, &mut ed, model, paper, true);
        assert_eq!(tool.measured().and_then(|m| m.distance()), Some(5000.0));
        assert_eq!(tool.paper_line(), Some((DVec2::new(10.0, 10.0), paper)));
        let text = tool.readout().unwrap();
        assert!(
            text.starts_with("Paper 100") && text.contains("Model: Distance 5000"),
            "{text}"
        );
        assert_eq!(tool.copy_text(&ed).as_deref(), Some(text));
        // Off every view the model distance means nothing: the paper's alone.
        click(
            &mut tool,
            &mut ed,
            DVec2::ZERO,
            DVec2::new(10.0, 10.0),
            false,
        );
        click(&mut tool, &mut ed, model, paper, true);
        assert_eq!(tool.measured(), None);
        assert!(tool.readout().unwrap().starts_with("Paper 100"));
        assert!(tool.cancel(&mut ed) && tool.readout().is_none());
        assert_eq!(ed.doc.revision(), rev, "nothing was added");
    }
}
