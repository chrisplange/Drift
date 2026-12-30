//! Section and elevation marks in the Inspector: where a cutting line jogs, and the other ways
//! an elevation looks.

use drift_core::{Annotation, Arm, DVec2, Document, MOST_CORNERS};
use eframe::egui;

use crate::app::note_ui::mark_fields;
use crate::app::placement_ui::{Placement, mark_set_rows};
use crate::theme;

/// How far a new jog steps to the side (paper mm).
const JOG_MM: f64 = 10.0;

/// The other ways an elevation can look, by quarter turns from its first.
const WAYS: [&str; 3] = ["Left", "Behind", "Right"];

/// Its rows. Returns another placement of the view it points at, if one was chosen, and which
/// of its ways that is for (a section has one).
pub(crate) fn section_rows(
    ui: &mut egui::Ui,
    doc: &Document,
    a: &mut Annotation,
) -> Option<(usize, Placement)> {
    let line = a.cutting_line();
    let Annotation::Section {
        a: from,
        b: to,
        via,
        label,
        sheet,
        flip,
        view,
        set,
    } = a
    else {
        return None;
    };
    theme::section(ui, "Mark");
    let chosen = mark_fields(ui, doc, label, sheet, view, set.port, "A").map(|at| (0, at));
    let imperial = !doc.units().length.is_metric();
    mark_set_rows(ui, set, doc.draft_style().scale, imperial);
    theme::row(ui, "Direction", |ui| {
        if ui
            .button("Flip")
            .on_hover_text("Look the other way across the cutting line")
            .clicked()
        {
            *flip = !*flip;
        }
        // It looks square to its first stretch: the last one is that, the other way round.
        let n = line.len();
        let turn = if n < 2 {
            0.0
        } else {
            let last = (line[n - 1] - line[n - 2]).normalize_or_zero();
            (line[1] - line[0]).normalize_or_zero().dot(last)
        };
        if ui
            .add_enabled(turn.abs() > 0.01, egui::Button::new("Swap ends"))
            .on_hover_text("Run the cutting line the other way (the flags stay)")
            .on_disabled_hover_text("Its ends run square to each other")
            .clicked()
        {
            std::mem::swap(from, to);
            via.reverse();
            *flip = *flip != (turn > 0.0);
        }
    });
    theme::row(ui, "Line", |ui| {
        if via.len() + 2 <= MOST_CORNERS
            && ui
                .button("Add jog")
                .on_hover_text("Step the cutting line to the side; drag its corners to place it")
                .clicked()
            && let Some(jogged) = jogged(&line, JOG_MM * doc.draft_style().scale)
        {
            *from = jogged[0];
            *to = jogged[jogged.len() - 1];
            *via = jogged[1..jogged.len() - 1].to_vec();
        }
        if !via.is_empty()
            && ui
                .button("Straighten")
                .on_hover_text("One straight line between its ends")
                .clicked()
        {
            via.clear();
        }
    });
    chosen
}

/// `line` with a step to the left in the middle of its longest stretch, no bigger than a
/// quarter of that, and all past it moved over with it.
fn jogged(line: &[DVec2], step: f64) -> Option<Vec<DVec2>> {
    let k = (0..line.len().checked_sub(1)?).max_by(|i, j| {
        let len = |k: usize| line[k].distance(line[k + 1]);
        len(*i).total_cmp(&len(*j))
    })?;
    let d = line[k + 1] - line[k];
    let by = d.normalize_or_zero().perp() * step.min(d.length() / 4.0);
    let middle = line[k] + d * 0.5;
    let mut out = line[..=k].to_vec();
    out.extend([middle, middle + by]);
    out.extend(line[k + 1..].iter().map(|p| *p + by));
    Some(out)
}

/// Which quarter turn from `first` (degrees) `angle` is nearest: 0 to 3.
fn quarter(first: f64, angle: f64) -> usize {
    ((angle - first).rem_euclid(360.0) / 90.0).round() as usize % 4
}

/// What a way of an elevation mark sees: all there is in front of it, until its lines are
/// dragged on the canvas; **See all** lets a range set so go.
fn range_row(ui: &mut egui::Ui, range: &mut Option<drift_core::MarkRange>) {
    theme::row(ui, "View range", |ui| {
        if range.is_some() {
            ui.label("Set");
            if ui.button("See all").clicked() {
                *range = None;
            }
        } else {
            ui.label("All in front");
        }
    });
}

/// As [`section_rows`], for an elevation.
pub(crate) fn elevation_rows(
    ui: &mut egui::Ui,
    doc: &Document,
    a: &mut Annotation,
) -> Option<(usize, Placement)> {
    let Annotation::Elevation {
        angle,
        label,
        sheet,
        view,
        more,
        set,
        ..
    } = a
    else {
        return None;
    };
    theme::section(ui, "Mark");
    let mut chosen = mark_fields(ui, doc, label, sheet, view, set.port, "1").map(|at| (0, at));
    let imperial = !doc.units().length.is_metric();
    mark_set_rows(ui, set, doc.draft_style().scale, imperial);
    range_row(ui, &mut set.range);
    let was = *angle;
    theme::row(ui, "Facing", |ui| {
        theme::drag(
            ui,
            egui::DragValue::new(angle)
                .speed(1.0)
                .range(-360.0..=360.0)
                .suffix("°"),
        );
    });
    if let Some(k) = theme::preset_row(ui, &["→", "↑", "←", "↓"]) {
        *angle = 90.0 * k as f64;
    }
    // (The whole mark turns.)
    for arm in more.iter_mut() {
        arm.angle = (arm.angle + *angle - was).rem_euclid(360.0);
    }
    theme::row(ui, "Also looks", |ui| {
        for (k, name) in WAYS.into_iter().enumerate() {
            let turn = k + 1;
            let mut on = more.iter().any(|arm| quarter(*angle, arm.angle) == turn);
            let room = on || more.len() < drift_core::MOST_ARMS;
            let ticked = ui.add_enabled_ui(room, |ui| theme::checkbox(ui, &mut on, name));
            if ticked.inner.changed() {
                more.retain(|arm| quarter(*angle, arm.angle) != turn);
                if on {
                    more.push(Arm {
                        angle: (*angle + 90.0 * turn as f64).rem_euclid(360.0),
                        label: drift_edit::labels::next_mark_label(doc, false),
                        sheet: String::new(),
                        view: None,
                        port: None,
                        range: None,
                    });
                    more.sort_by_key(|arm| quarter(*angle, arm.angle));
                }
            }
        }
    });
    let first = *angle;
    let mut gone = None;
    for (k, arm) in more.iter_mut().enumerate() {
        let turn = quarter(first, arm.angle);
        let way = turn.checked_sub(1).and_then(|w| WAYS.get(w));
        theme::section(ui, way.unwrap_or(&"Another way"));
        ui.push_id(("arm", k), |ui| {
            let (label, sheet) = (&mut arm.label, &mut arm.sheet);
            let at = mark_fields(ui, doc, label, sheet, &mut arm.view, arm.port, "2");
            chosen = at.map(|at| (k + 1, at)).or(chosen);
            range_row(ui, &mut arm.range);
            // (Another program's file can have one no tick stands for.)
            if way.is_none() && ui.button("Remove").clicked() {
                gone = Some(k);
            }
        });
    }
    if let Some(k) = gone {
        more.remove(k);
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jog_steps_the_rest_of_the_line_over() {
        let v = DVec2::new;
        assert_eq!(
            jogged(&[v(0.0, 0.0), v(100.0, 0.0)], 10.0),
            Some(vec![
                v(0.0, 0.0),
                v(50.0, 0.0),
                v(50.0, 10.0),
                v(100.0, 10.0)
            ])
        );
        // No more than a quarter of a short stretch.
        let short = jogged(&[v(0.0, 0.0), v(8.0, 0.0)], 10.0).unwrap();
        assert_eq!(short[2], v(4.0, 2.0));
        assert_eq!(jogged(&[v(1.0, 1.0)], 10.0), None);
    }

    #[test]
    fn ways_are_told_apart_by_quarter_turns() {
        assert_eq!(
            [0.0, 90.0, 180.0, 270.0].map(|a| quarter(0.0, a)),
            [0, 1, 2, 3]
        );
        assert_eq!(
            [10.0, 100.0, -80.0, 350.0].map(|a| quarter(10.0, a)),
            [0, 1, 3, 0]
        );
    }
}
