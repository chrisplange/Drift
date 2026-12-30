//! Section and elevation marks linked to model views: Make view from a mark, linking one in
//! its Inspector, and the marks a view is referenced by.

use drift_core::{Annotation, AnnotationId, Bounds, MarkRange, View, ViewId};
use drift_edit::model_marks::{ROOM, mark_name};
use glam::DVec2;

use crate::*;

/// How far `model` reaches from `from` along `dir`, at least and at most; `None` with no model.
fn reach(model: Bounds, from: DVec2, dir: DVec2) -> Option<(f64, f64)> {
    if model.is_empty() {
        return None;
    }
    let corners = [
        model.min,
        DVec2::new(model.max.x, model.min.y),
        model.max,
        DVec2::new(model.min.x, model.max.y),
    ];
    let d = corners.map(|p| (p - from).dot(dir));
    Some((
        d.iter().copied().fold(f64::INFINITY, f64::min),
        d.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ))
}

/// What an elevation mark at `at` sees looking at `angle` (degrees): the way its picture runs
/// (left to right) and the way it looks, how far the picture reaches each way along the
/// first, and how deep it goes. That is its `range` if it has one; else the model in front of
/// the mark, or a square of `fallback` with nothing there.
fn elevation_reach(
    at: DVec2,
    (angle, range): (f64, Option<MarkRange>),
    model: Bounds,
    fallback: f64,
) -> (DVec2, DVec2, (f64, f64), f64) {
    let look = DVec2::from_angle(angle.to_radians());
    let along = -look.perp();
    if let Some(r) = range {
        return (along, look, (r.left, r.right), r.depth);
    }
    let (across, depth) = match (reach(model, at, along), reach(model, at, look)) {
        (Some(across), Some((_, far))) if far > 1e-9 && across.1 > across.0 => (across, far),
        _ => ((-fallback * 0.5, fallback * 0.5), fallback),
    };
    (along, look, across, depth)
}

/// A part of what an elevation mark sees that is dragged by a grip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SightPart {
    /// The left end of its indicator line, and the right (as its picture has them).
    Left,
    Right,
    /// Its view range line: how far it sees.
    Far,
}

/// What one way of an elevation mark sees, as two lines in the drawing (world mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sight {
    /// Where the elevation is taken: through the mark, as wide as the view.
    pub at: [DVec2; 2],
    /// How far it sees: the same line at the far side of the view.
    pub far: [DVec2; 2],
    /// The same as a range from the mark, whether the mark keeps one or not.
    pub range: MarkRange,
}

/// The [`Sight`] of each way an elevation mark looks (none for other annotations): the same
/// reach [`mark_crop`] gives a view made from it.
pub(crate) fn sights(mark: &Annotation, model: Bounds, fallback: f64) -> Vec<Sight> {
    let Annotation::Elevation { at, .. } = mark else {
        return Vec::new();
    };
    mark.arms()
        .iter()
        .map(|arm| {
            let way = (arm.angle, arm.range);
            let (along, look, across, depth) = elevation_reach(*at, way, model, fallback);
            let ends = [*at + along * across.0, *at + along * across.1];
            Sight {
                at: ends,
                far: ends.map(|p| p + look * depth),
                range: MarkRange {
                    left: across.0,
                    right: across.1,
                    depth,
                },
            }
        })
        .collect()
}

/// The crop (world mm) of a view made from a mark, or `None` for other annotations.
///
/// A section's runs along its cutting line and as deep as the model goes the way it looks
/// (between a fifth of the cut's length and its whole length; half of it with no model
/// there). An elevation's is its first way's range, if the mark sets one; else the model in
/// front of the mark, or a square of `fallback` with nothing there. A crop that isn't square
/// to the axes takes the box round it.
pub(crate) fn mark_crop(section: &Annotation, model: Bounds, fallback: f64) -> Option<Bounds> {
    let (origin, along, look, across, depth) = match section {
        Annotation::Section { a, flip, .. } => {
            let points = section.cutting_line();
            let along = (*points.get(1)? - *a).normalize_or_zero();
            let look = along.perp() * if *flip { -1.0 } else { 1.0 };
            // How far the line runs each way from `a`, along its first stretch and square to
            // it (a jogged one steps to the side).
            let span = |dir: DVec2| {
                let d = points.iter().map(|p| (*p - *a).dot(dir));
                d.fold((0.0_f64, 0.0_f64), |(lo, hi), v| (lo.min(v), hi.max(v)))
            };
            let (across, steps) = (span(along), span(look));
            let len = across.1 - across.0;
            if len < 1e-9 {
                return None;
            }
            // (From its nearest stretch, and past its furthest.)
            let from = *a + look * steps.0;
            let depth = reach(model, from, look)
                .map_or(len * 0.5, |(_, far)| far.clamp(len * 0.2, len))
                .max(steps.1 - steps.0 + len * 0.2);
            (from, along, look, across, depth)
        }
        Annotation::Elevation { at, angle, set, .. } => {
            let way = (*angle, set.range);
            let (along, look, across, depth) = elevation_reach(*at, way, model, fallback);
            (*at, along, look, across, depth)
        }
        _ => return None,
    };
    let mut crop = Bounds::from_point(origin + along * across.0);
    for p in [
        origin + along * across.1,
        origin + along * across.0 + look * depth,
        origin + along * across.1 + look * depth,
    ] {
        crop.include(p);
    }
    Some(crop)
}

impl DriftApp {
    /// What the picked elevation mark sees, each way it looks; nothing with none picked.
    pub(crate) fn picked_sights(&self) -> Vec<Sight> {
        let ed = &self.drawing.editor;
        let Some(mark @ Annotation::Elevation { .. }) =
            ed.selected_annotation.and_then(|id| ed.doc.annotation(id))
        else {
            return Vec::new();
        };
        let fallback = self.fit_bounds().size().max_element().max(1.0);
        sights(mark, ed.bounds(), fallback)
    }

    /// The grips of the picked elevation mark's lines, on screen: for each way it looks, the
    /// two ends of its indicator line and the middle of its view range line.
    pub(crate) fn sight_grips(
        &self,
        map: &crate::overlay::ScreenMap,
    ) -> Vec<(usize, SightPart, egui::Pos2)> {
        let sights = self.picked_sights().into_iter().enumerate();
        sights
            .flat_map(|(k, s)| {
                [
                    (k, SightPart::Left, s.at[0]),
                    (k, SightPart::Right, s.at[1]),
                    (k, SightPart::Far, s.far[0].midpoint(s.far[1])),
                ]
            })
            .map(|(k, part, p)| (k, part, map.to_screen(p)))
            .collect()
    }

    /// The picked elevation mark's indicator line (where it is taken, and how wide) and its
    /// view range (how far it sees: dashed, as are the sides between the two), with the grips
    /// that set them.
    pub(crate) fn paint_mark_sights(
        &self,
        painter: &egui::Painter,
        map: &crate::overlay::ScreenMap,
        dark: bool,
    ) {
        let accent = theme::accent(dark);
        for sight in self.picked_sights() {
            let at = sight.at.map(|p| map.to_screen(p));
            let far = sight.far.map(|p| map.to_screen(p));
            painter.line_segment(at, egui::Stroke::new(1.5, accent));
            let range = egui::Stroke::new(1.0, accent);
            crate::overlay::dashed(painter, &far, range, 6.0, 4.0);
            let side = egui::Stroke::new(1.0, accent.gamma_multiply(0.5));
            for k in 0..2 {
                crate::overlay::dashed(painter, &[at[k], far[k]], side, 2.0, 4.0);
            }
        }
        // Their grips: a drag sets how wide the way is, or how far it sees.
        for (_, _, at) in self.sight_grips(map) {
            let grip = egui::Rect::from_center_size(at, egui::Vec2::splat(7.0));
            painter.rect_filled(grip, 1.0, theme::neutrals(dark).panel);
            let edge = egui::Stroke::new(1.5, accent);
            painter.rect_stroke(grip, 1.0, edge, egui::StrokeKind::Middle);
        }
    }

    /// Make a model view from a section or elevation mark and link the mark to it, in one
    /// undo step; from an elevation that looks several ways, one for each way that has none.
    /// The last is picked in the Views list (not placed on a sheet), and returned.
    pub(crate) fn make_view_from_mark(&mut self, id: AnnotationId) -> Option<ViewId> {
        let a = self.drawing.editor.doc.annotation(id)?.clone();
        let fallback = self.fit_bounds().size().max_element().max(1.0);
        let model = self.drawing.editor.bounds();
        // Which ways, each as a mark of its own.
        let ways: Vec<(usize, Annotation)> = match &a {
            Annotation::Elevation { at, more, .. } if !more.is_empty() => a
                .arms()
                .into_iter()
                .enumerate()
                .filter(|(_, arm)| arm.view.is_none())
                .map(|(k, arm)| {
                    let mark = Annotation::Elevation {
                        set: drift_core::MarkSet {
                            range: arm.range,
                            ..Default::default()
                        },
                        at: *at,
                        angle: arm.angle,
                        label: arm.label,
                        sheet: arm.sheet,
                        view: None,
                        more: Vec::new(),
                    };
                    (k, mark)
                })
                .collect(),
            _ => vec![(0, a.clone())],
        };
        if ways.is_empty() {
            self.status_next = Some("Each way it looks has a view".into());
            return None;
        }
        // At the drawing scale when it fits, so the view prints what the canvas shows.
        let drawing_scale = self.drawing.editor.doc.draft_style().scale;
        let views = ways
            .iter()
            .map(|(k, mark)| {
                let crop = mark_crop(mark, model, fallback)?;
                let scale = drift_core::sheets::new_view_scale(
                    crop.size(),
                    ROOM,
                    self.imperial(),
                    drawing_scale,
                );
                let view = View::new(mark_name(mark, 0), crop, scale);
                Some((*k, view.annotated_for(drawing_scale)))
            })
            .collect::<Option<Vec<_>>>()?;
        let mut linked = a;
        let mut last = None;
        self.drawing.editor.doc.begin();
        for (k, view) in views {
            let made = self.drawing.editor.doc.add_view(view);
            last = Some(made);
            match &mut linked {
                Annotation::Elevation { more, .. } if k > 0 => {
                    if let Some(arm) = more.get_mut(k - 1) {
                        arm.view = last;
                    }
                }
                Annotation::Section { view, .. } | Annotation::Elevation { view, .. } => {
                    *view = last;
                }
                _ => {}
            }
        }
        let _ = self.drawing.editor.doc.set_annotation(id, linked);
        self.drawing.editor.commit("Make view");
        self.pick_view_alone(last?);
        self.show_views_list();
        last
    }

    /// Pick a mark in the model (from a view's Referenced by list).
    pub(crate) fn pick_mark(&mut self, id: AnnotationId) {
        self.show_sheet(None);
        self.drawing.editor.selection.clear();
        self.drawing.editor.selected_fills.clear();
        self.drawing.editor.selected_instances.clear();
        self.drawing.editor.annotation_picks.clear();
        self.drawing.selected_constraint = None;
        self.drawing.picked_view = None;
        self.drawing.editor.selected_annotation = Some(id);
        self.show_panel(crate::dock::Panel::Inspector);
    }

    /// The marks that point at a view, as rows that pick them in the model; nothing when none
    /// do.
    pub(crate) fn referenced_by(&mut self, ui: &mut egui::Ui, view: ViewId) {
        let doc = &self.drawing.editor.doc;
        let marks: Vec<(AnnotationId, String)> = doc
            .marks_of_view(view)
            .into_iter()
            .filter_map(|id| {
                let a = doc.annotation(id)?;
                // (Of an elevation that looks several ways, the way that points at it.)
                let way = a.arms().iter().position(|arm| arm.view == Some(view));
                Some((id, format!("{} mark", mark_name(a, way.unwrap_or(0)))))
            })
            .collect();
        // (Shown only when something points at it: an empty row says nothing.)
        if marks.is_empty() {
            return;
        }
        theme::row(ui, "Referenced by", |ui| {
            ui.vertical(|ui| {
                for (id, text) in marks {
                    if ui
                        .link(text)
                        .on_hover_text("Pick the mark in the model")
                        .clicked()
                    {
                        self.pick_mark(id);
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(min: [f64; 2], max: [f64; 2]) -> Bounds {
        Bounds {
            min: DVec2::from_array(min),
            max: DVec2::from_array(max),
        }
    }

    fn section(a: [f64; 2], b: [f64; 2], flip: bool) -> Annotation {
        Annotation::Section {
            set: Default::default(),
            via: Vec::new(),
            a: DVec2::from_array(a),
            b: DVec2::from_array(b),
            label: "A".into(),
            sheet: String::new(),
            flip,
            view: None,
        }
    }

    #[test]
    fn a_section_crops_along_its_cut_as_deep_as_the_model() {
        let model = bounds([0.0, 0.0], [1000.0, 600.0]);
        // Cut across at y = 200, looking up (left of a → b): the model goes 400 further.
        let up = mark_crop(
            &section([-100.0, 200.0], [1100.0, 200.0], false),
            model,
            1.0,
        );
        assert_eq!(up, Some(bounds([-100.0, 200.0], [1100.0, 600.0])));
        // Flipped, it looks down: 200 deep, still at least a fifth of the cut.
        let down = mark_crop(&section([-100.0, 200.0], [1100.0, 200.0], true), model, 1.0);
        assert_eq!(down, Some(bounds([-100.0, -40.0], [1100.0, 200.0])));
        // With no model, half the cut's length.
        let bare = mark_crop(
            &section([0.0, 0.0], [0.0, 100.0], false),
            Bounds::EMPTY,
            1.0,
        );
        assert_eq!(bare, Some(bounds([-50.0, 0.0], [0.0, 100.0])));
    }

    #[test]
    fn an_elevation_mark_sees_the_model_in_front_of_it_each_way_it_looks() {
        let model = bounds([0.0, 0.0], [1000.0, 600.0]);
        let arm = |angle: f64| drift_core::Arm {
            angle,
            label: "2".into(),
            sheet: String::new(),
            view: None,
            port: None,
            range: None,
        };
        // Inside the model, looking up and to the right.
        let mark = Annotation::Elevation {
            set: Default::default(),
            more: vec![arm(0.0)],
            at: DVec2::new(400.0, 200.0),
            angle: 90.0,
            label: "1".into(),
            sheet: String::new(),
            view: None,
        };
        let got = sights(&mark, model, 1.0);
        let want = [
            // Up: the model's width through the mark, and its far side.
            (
                [[0.0, 200.0], [1000.0, 200.0]],
                [[0.0, 600.0], [1000.0, 600.0]],
            ),
            // Right: its height, the picture's left being the model's top.
            (
                [[400.0, 600.0], [400.0, 0.0]],
                [[1000.0, 600.0], [1000.0, 0.0]],
            ),
        ];
        assert_eq!(got.len(), want.len());
        for (sight, (at, far)) in got.iter().zip(want) {
            for k in 0..2 {
                assert!(
                    sight.at[k].distance(DVec2::from_array(at[k])) < 1e-9,
                    "{sight:?}"
                );
                assert!(
                    sight.far[k].distance(DVec2::from_array(far[k])) < 1e-9,
                    "{sight:?}"
                );
            }
        }
        // With no model: a square of the fallback in front of it.
        let bare = sights(&mark, Bounds::EMPTY, 100.0);
        assert!(bare[0].at[0].distance(DVec2::new(350.0, 200.0)) < 1e-9);
        assert!(bare[0].far[1].distance(DVec2::new(450.0, 300.0)) < 1e-9);
        // Other marks have none.
        assert!(sights(&section([0.0, 0.0], [10.0, 0.0], false), model, 1.0).is_empty());
    }

    #[test]
    fn an_elevation_mark_with_a_range_sees_that_and_its_view_is_cropped_to_it() {
        let model = bounds([0.0, 0.0], [1000.0, 600.0]);
        let range = MarkRange {
            left: -100.0,
            right: 300.0,
            depth: 250.0,
        };
        // Looking right from inside the model: its picture's right is down the page.
        let mark = Annotation::Elevation {
            set: drift_core::MarkSet {
                range: Some(range),
                ..Default::default()
            },
            more: Vec::new(),
            at: DVec2::new(400.0, 200.0),
            angle: 0.0,
            label: "1".into(),
            sheet: String::new(),
            view: None,
        };
        let [sight] = sights(&mark, model, 1.0)[..] else {
            panic!("one way");
        };
        assert_eq!(sight.range, range);
        let want = [
            [400.0, 300.0],
            [400.0, -100.0],
            [650.0, 300.0],
            [650.0, -100.0],
        ];
        for (got, want) in sight.at.iter().chain(&sight.far).zip(want) {
            assert!(got.distance(DVec2::from_array(want)) < 1e-9, "{sight:?}");
        }
        let crop = mark_crop(&mark, model, 1.0).expect("a crop");
        let want = bounds([400.0, -100.0], [650.0, 300.0]);
        assert!(crop.min.distance(want.min) < 1e-9 && crop.max.distance(want.max) < 1e-9);
    }

    #[test]
    fn an_elevation_crops_the_model_in_front_of_it() {
        let model = bounds([0.0, 0.0], [1000.0, 600.0]);
        let mark = |at: [f64; 2], angle: f64| Annotation::Elevation {
            set: Default::default(),
            more: Vec::new(),
            at: DVec2::from_array(at),
            angle,
            label: "1".into(),
            sheet: String::new(),
            view: None,
        };
        let close = |got: Option<Bounds>, want: Bounds| {
            let got = got.expect("a crop");
            assert!(
                got.min.distance(want.min) < 1e-9 && got.max.distance(want.max) < 1e-9,
                "{got:?}"
            );
        };
        // Looking up from below the model: all of its width, up to its far side.
        close(
            mark_crop(&mark([500.0, -200.0], 90.0), model, 1.0),
            bounds([0.0, -200.0], [1000.0, 600.0]),
        );
        // Looking away from it: a square of the fallback.
        close(
            mark_crop(&mark([500.0, -200.0], 270.0), model, 100.0),
            bounds([450.0, -300.0], [550.0, -200.0]),
        );
        assert_eq!(mark_name(&mark([0.0, 0.0], 0.0), 0), "Elevation 1");
    }

    #[test]
    fn a_jogged_sections_view_takes_all_of_its_line() {
        let model = bounds([0.0, 0.0], [100.0, 80.0]);
        for flip in [false, true] {
            let mark = Annotation::Section {
                set: Default::default(),
                a: DVec2::new(-10.0, 30.0),
                b: DVec2::new(110.0, 50.0),
                via: vec![DVec2::new(50.0, 30.0), DVec2::new(50.0, 50.0)],
                label: "A".into(),
                sheet: String::new(),
                flip,
                view: None,
            };
            let crop = mark_crop(&mark, model, 10.0).expect("a crop");
            assert_eq!((crop.min.x, crop.max.x), (-10.0, 110.0));
            // Both stretches, and the model the way it looks.
            let want = if flip { (0.0, 50.0) } else { (30.0, 80.0) };
            assert!(
                (crop.min.y - want.0).abs() < 1e-9 && (crop.max.y - want.1).abs() < 1e-9,
                "{crop:?}"
            );
        }
    }
}
