//! Annotations shown larger than they print, zoomed far out (#426): which labels have no room
//! at that size and are drawn as a faint bar instead of text. Their lines and arrows stay, and
//! the bar picks as the text does. At print size none is, whatever overlaps: it
//! prints so.

use std::collections::HashMap;

use eframe::egui::{Pos2, Rect, Vec2, vec2};

use crate::annotations::{AnnoSpace, DimLayout, DimShape, Pushed};
use crate::notes::NoteLayout;

/// A diameter's or an angle's label may be this many times as long as what it measures before
/// it gives way.
const PAST_SPAN: f32 = 2.0;
/// The side of a cell labels are looked up by (points).
const CELL: f32 = 64.0;
/// How long and how high a bar is, as parts of its text; and the least of each (points).
const BAR: Vec2 = Vec2::new(0.4, 0.25);
const BAR_LEAST: Vec2 = Vec2::new(6.0, 2.5);

/// The bar standing for text `size` big, turned by `angle` about `center`: its corners.
pub fn bar(center: Pos2, size: Vec2, angle: f32) -> [Pos2; 4] {
    let half = (size * BAR).max(BAR_LEAST) / 2.0;
    let rot = eframe::egui::emath::Rot2::from_angle(angle);
    [
        vec2(-half.x, -half.y),
        vec2(half.x, -half.y),
        vec2(half.x, half.y),
        vec2(-half.x, half.y),
    ]
    .map(|v| center + rot * v)
}

/// A label as laid out on screen.
struct Label {
    rect: Rect,
    /// Which gives way: the one that ranks lower.
    rank: f32,
    /// Too long for what it measures.
    cramped: bool,
}

/// Which of `labels` give way to the others: of two on each other, the one that ranks lower.
/// (Half covered, a number could be read as another one.)
fn give_way(labels: &[Label]) -> Vec<bool> {
    let mut order: Vec<usize> = (0..labels.len())
        .filter(|&i| !labels[i].cramped && labels[i].rect.is_finite())
        .collect();
    order.sort_by(|&a, &b| labels[b].rank.total_cmp(&labels[a].rank));
    let mut out: Vec<bool> = labels.iter().map(|l| l.cramped).collect();
    let mut kept: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for i in order {
        let r = labels[i].rect;
        let cell = |v: f32| (v / CELL).floor() as i64;
        let cells = || {
            (cell(r.left())..=cell(r.right()))
                .flat_map(move |x| (cell(r.top())..=cell(r.bottom())).map(move |y| (x, y)))
        };
        out[i] = cells()
            .filter_map(|c| kept.get(&c))
            .flatten()
            .any(|&k| r.intersects(labels[k].rect));
        if !out[i] {
            for c in cells() {
                kept.entry(c).or_default().push(i);
            }
        }
    }
    out
}

/// How long what a dimension measures is on screen, if its text belongs along it (not a
/// radius's, nor one put to one side by hand).
fn span(d: &DimLayout) -> Option<f32> {
    match &d.shape {
        _ if d.off_line.is_some() => None,
        DimShape::Linear { d, .. } => Some(d[0].distance(d[1])),
        DimShape::Diameter { ends } => Some(ends[0].distance(ends[1])),
        DimShape::Angular { radius, sweep, .. } => Some(radius * sweep.abs()),
        DimShape::Radius { .. } => None,
    }
}

/// Mark the labels of `dims` and `notes`, laid out in `space`, that are drawn as bars. Notes
/// keep their text before dimensions do, and longer dimensions before shorter ones.
pub fn mark_bars(space: &AnnoSpace, dims: &mut [DimLayout], notes: &mut [NoteLayout]) {
    let print = space.print_ratio();
    if print >= 1.0 - 1e-4 {
        return;
    }
    let labels: Vec<Label> = dims
        .iter()
        .map(|d| {
            let span = span(d);
            Label {
                rect: d.text_rect,
                rank: span.unwrap_or(d.text_size.x),
                cramped: match d.pushed {
                    // Beside its dimension only for being enlarged: it would be read as the
                    // next one's.
                    Some(Pushed::ShownOnly) => true,
                    // (Shown at most half as big again as it prints, it stays: it is as
                    // cramped at print size, and must not go as the limit is reached.)
                    Some(Pushed::InPrint) => print < 1.0 / 1.5,
                    None => {
                        !matches!(d.shape, DimShape::Linear { .. })
                            && print < 1.0 / 1.5
                            && span.is_some_and(|s| d.text_size.x > s * PAST_SPAN)
                    }
                },
            }
        })
        .chain(notes.iter().map(|n| Label {
            rect: n.text.as_ref().map_or(Rect::NOTHING, |t| t.rect),
            rank: f32::INFINITY,
            cramped: false,
        }))
        .collect();
    let out = give_way(&labels);
    let (of_dims, of_notes) = out.split_at(dims.len());
    for (d, _) in dims.iter_mut().zip(of_dims).filter(|(_, bar)| **bar) {
        d.make_bar();
    }
    for (n, bar) in notes.iter_mut().zip(of_notes) {
        n.bar = *bar;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn label(x: f32, rank: f32) -> Label {
        Label {
            rect: Rect::from_center_size(pos2(x, 0.0), vec2(30.0, 10.0)),
            rank,
            cramped: false,
        }
    }

    #[test]
    fn the_shorter_of_two_labels_on_each_other_gives_way() {
        let labels = [label(0.0, 5.0), label(20.0, 50.0), label(200.0, 1.0)];
        assert_eq!(give_way(&labels), [true, false, false]);
    }

    #[test]
    fn a_label_giving_way_makes_room_for_the_next() {
        // The middle one gives way to the first, and so doesn't push out the third.
        let labels = [label(0.0, 9.0), label(20.0, 5.0), label(40.0, 1.0)];
        assert_eq!(give_way(&labels), [false, true, false]);
    }
}
