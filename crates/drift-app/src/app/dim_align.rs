//! Keeping dimensions tidy. A label being dragged snaps so its dimension line is level with
//! another's (a dashed guide shows which; Ctrl places freely), and several picked dimensions
//! can be aligned on one line or spaced evenly.
//!
//! A linear dimension's line runs through its label point (anchor + placement), square to
//! what it measures. Dimensions measuring along the same direction line up when their label
//! points are level across that direction.
//!
//! A sheet's own dimensions do the same on the paper (#432): each one's anchor is seen
//! through its viewport and its label is kept in paper mm, so those of different views line
//! up with each other as they print.

use std::collections::BTreeSet;

use drift_core::{
    Constraint, ConstraintId, DVec2, Document, Sheet, SheetAnnotation, SheetAnnotationId, SheetId,
};

use crate::annotations::AnnoSpace;
use crate::*;

/// How close (screen points) a dragged dimension's line comes to another's before it snaps.
const SNAP_PT: f64 = 6.0;

pub(crate) use drift_edit::dimension_rows::measure_dir;

fn parallel(u: DVec2, v: DVec2) -> bool {
    u.perp_dot(v).abs() <= 1e-6
}

/// A dimension's label point (where its line runs through) and its measuring direction.
fn label_and_dir(
    doc: &Document,
    id: ConstraintId,
    c: &Constraint,
    space: &AnnoSpace,
) -> Option<(DVec2, DVec2)> {
    let u = measure_dir(doc, c)?;
    let anchor = drift_edit::labels::dimension_anchor(doc, c)?;
    let offset = space
        .placement(doc, id)
        .unwrap_or_else(|| space.default_offset(doc, c));
    Some((anchor + offset, u))
}

/// Where a dimension's line sits across its measuring direction `u`.
fn level(label: DVec2, u: DVec2) -> f64 {
    label.dot(u.perp())
}

/// A linear dimension's line as placed, in one space (the model's world mm, or the paper's):
/// its label point, its measuring direction and its anchor.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DimLine<K> {
    pub key: K,
    pub label: DVec2,
    pub u: DVec2,
    pub anchor: DVec2,
}

/// Snap a label offset `offset` from `anchor` (a dimension measuring along `u`) so its line
/// is level with the nearest of `others` (label point, direction) parallel to it within
/// [`SNAP_PT`] on screen, at `scale` points per unit: the offset to use, and a guide from
/// its label to the other's.
pub(crate) fn snap_offset(
    anchor: DVec2,
    offset: DVec2,
    u: DVec2,
    others: impl Iterator<Item = (DVec2, DVec2)>,
    scale: f64,
) -> (DVec2, Option<[DVec2; 2]>) {
    let ours = level(anchor + offset, u);
    let best = others
        .filter(|(_, v)| parallel(u, *v))
        .map(|(label, _)| (label, level(label, u) - ours))
        .filter(|(_, shift)| shift.abs() * scale <= SNAP_PT)
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
    match best {
        Some((label, shift)) => {
            let offset = offset + u.perp() * shift;
            (offset, Some([anchor + offset, label]))
        }
        None => (offset, None),
    }
}

/// Snap a dragged dimension's label offset (world mm) so its line is level with the nearest
/// parallel dimension's within [`SNAP_PT`] on screen: the offset to use, and a guide from its
/// label to the other's (world).
pub(crate) fn snap_label(
    doc: &Document,
    id: ConstraintId,
    c: &Constraint,
    offset: DVec2,
    space: &AnnoSpace,
) -> (DVec2, Option<[DVec2; 2]>) {
    let (Some(u), Some(anchor)) = (
        measure_dir(doc, c),
        drift_edit::labels::dimension_anchor(doc, c),
    ) else {
        return (offset, None);
    };
    let others = doc
        .constraints()
        .filter(|(other, d)| *other != id && d.is_dimension())
        .filter_map(|(other, d)| label_and_dir(doc, other, d, space));
    snap_offset(anchor, offset, u, others, space.screen_scale())
}

/// `lines` parallel to the first (the rest are left out).
fn parallel_to_first<K>(lines: impl IntoIterator<Item = DimLine<K>>) -> Vec<DimLine<K>> {
    let mut out: Vec<DimLine<K>> = Vec::new();
    for l in lines {
        if out.first().is_none_or(|f| parallel(f.u, l.u)) {
            out.push(l);
        }
    }
    out
}

/// The new label offsets that put `lines` (parallel) level with the first.
pub(crate) fn align_lines<K: Copy>(lines: &[DimLine<K>]) -> Vec<(K, DVec2)> {
    let Some(first) = lines.first() else {
        return Vec::new();
    };
    let (target, u) = (level(first.label, first.u), first.u);
    lines
        .iter()
        .skip(1)
        .map(|l| {
            (
                l.key,
                l.label + u.perp() * (target - level(l.label, u)) - l.anchor,
            )
        })
        .collect()
}

/// The new label offsets that space `lines` (parallel) evenly across their direction,
/// keeping the two outermost where they are and the order they're in.
pub(crate) fn space_lines<K: Copy>(lines: &[DimLine<K>]) -> Vec<(K, DVec2)> {
    if lines.len() < 3 {
        return Vec::new();
    }
    let u = lines[0].u;
    let mut lines = lines.to_vec();
    lines.sort_by(|a, b| level(a.label, u).total_cmp(&level(b.label, u)));
    let (lo, hi) = (
        level(lines[0].label, u),
        level(lines[lines.len() - 1].label, u),
    );
    let step = (hi - lo) / (lines.len() - 1) as f64;
    lines
        .iter()
        .enumerate()
        .map(|(k, l)| {
            let target = lo + step * k as f64;
            (
                l.key,
                l.label + u.perp() * (target - level(l.label, u)) - l.anchor,
            )
        })
        .collect()
}

/// The new label offsets that put `ids` level with the first (those not parallel to it are
/// left alone).
pub(crate) fn aligned(
    doc: &Document,
    ids: &[ConstraintId],
    space: &AnnoSpace,
) -> Vec<(ConstraintId, DVec2)> {
    align_lines(&placed_parallel(doc, ids, space))
}

/// The new label offsets that space `ids` evenly across their direction, keeping the two
/// outermost where they are and the order they're in.
pub(crate) fn spaced(
    doc: &Document,
    ids: &[ConstraintId],
    space: &AnnoSpace,
) -> Vec<(ConstraintId, DVec2)> {
    space_lines(&placed_parallel(doc, ids, space))
}

/// The picked linear dimensions parallel to the first.
fn placed_parallel(
    doc: &Document,
    ids: &[ConstraintId],
    space: &AnnoSpace,
) -> Vec<DimLine<ConstraintId>> {
    parallel_to_first(ids.iter().filter_map(|&id| {
        let c = doc.constraint(id)?;
        let (label, u) = label_and_dir(doc, id, c, space)?;
        let anchor = drift_edit::labels::dimension_anchor(doc, c)?;
        Some(DimLine {
            key: id,
            label,
            u,
            anchor,
        })
    }))
}

/// A sheet dimension's line on the paper (paper mm): its anchor seen through its viewport,
/// its label point (where an unplaced one goes, if it isn't placed), and its direction.
/// `paper` is the sheet as shown (for where an unplaced label goes).
pub(crate) fn sheet_dim_line(
    doc: &Document,
    sheet: &Sheet,
    id: SheetAnnotationId,
    label: Option<DVec2>,
    paper: &crate::overlay::ScreenMap,
) -> Option<DimLine<SheetAnnotationId>> {
    let SheetAnnotation::Dimension {
        port,
        measure,
        label: placed,
        ..
    } = sheet.annotations.get(&id)?
    else {
        return None;
    };
    let view = doc.port_view(sheet, *port)?;
    let u = view.paper_way(measure_dir(doc, measure)?);
    let anchor = view.to_paper(drift_edit::labels::dimension_anchor(doc, measure)?);
    let offset = match label.or(*placed) {
        Some(l) => l,
        None => {
            let space = crate::sheet_notes::port_space(paper, &view);
            let c = crate::sheet_notes::measured(doc, measure)?;
            space.default_offset(doc, &c) / space.world_per_paper
        }
    };
    Some(DimLine {
        key: id,
        label: anchor + view.paper_way(offset),
        u,
        anchor,
    })
}

/// The way `v` on the paper runs in the view dimension `id` measures through: its label is kept so.
fn label_way(doc: &Document, sheet: &Sheet, id: SheetAnnotationId, v: DVec2) -> DVec2 {
    let port = match sheet.annotations.get(&id) {
        Some(SheetAnnotation::Dimension { port, .. }) => doc.port_view(sheet, *port),
        _ => None,
    };
    port.map_or(v, |p| p.model_way(v))
}

/// Snap a sheet dimension's label `offset` (paper mm from its anchor, along the model's axes) while it is dragged:
/// level with the nearest parallel dimension of the sheet within [`SNAP_PT`] on screen
/// (not one of `with`: those move with it). The offset to use, and a guide (paper) from
/// its label to the other's.
pub(crate) fn snap_sheet_label(
    doc: &Document,
    sheet: &Sheet,
    id: SheetAnnotationId,
    with: &[SheetAnnotationId],
    offset: DVec2,
    paper: &crate::overlay::ScreenMap,
) -> (DVec2, Option<[DVec2; 2]>) {
    let Some(ours) = sheet_dim_line(doc, sheet, id, Some(offset), paper) else {
        return (offset, None);
    };
    let others = sheet
        .annotations
        .keys()
        .filter(|other| **other != id && !with.contains(other))
        .filter_map(|other| sheet_dim_line(doc, sheet, *other, None, paper))
        .map(|l| (l.label, l.u));
    let (to, guide) = snap_offset(
        ours.anchor,
        ours.label - ours.anchor,
        ours.u,
        others,
        paper.camera.scale,
    );
    (label_way(doc, sheet, id, to), guide)
}

/// The sheet dimensions of `ids` parallel to the first of them.
fn sheet_parallel(
    doc: &Document,
    sheet: &Sheet,
    ids: &[SheetAnnotationId],
    paper: &crate::overlay::ScreenMap,
) -> Vec<DimLine<SheetAnnotationId>> {
    parallel_to_first(
        ids.iter()
            .filter_map(|id| sheet_dim_line(doc, sheet, *id, None, paper)),
    )
}

impl DriftApp {
    /// The picked dimensions, the primary first.
    pub(crate) fn picked_dimensions(&self) -> Vec<ConstraintId> {
        self.picked_annotations()
            .into_iter()
            .filter_map(|r| match r {
                drift_core::AnnotationRef::Dimension(id) => Some(id),
                drift_core::AnnotationRef::Annotation(_) => None,
            })
            .collect()
    }

    /// On a sheet: the sheet and its picked dimensions, the primary first.
    pub(crate) fn picked_sheet_dimensions(&self) -> Option<(SheetId, Vec<SheetAnnotationId>)> {
        if !self.drawing.view.sheet_preview {
            return None;
        }
        let id = self.current_sheet()?;
        let sheet = self.drawing.editor.doc.sheet(id)?;
        let primary = self.picked_sheet_annotation().map(|(_, a)| a);
        let picked: BTreeSet<_> = self.picked_sheet_annotations();
        let ids = primary
            .into_iter()
            .chain(picked.into_iter().filter(|a| Some(*a) != primary))
            .filter(|a| {
                matches!(
                    sheet.annotations.get(a),
                    Some(SheetAnnotation::Dimension { .. })
                )
            })
            .collect();
        Some((id, ids))
    }

    /// The sheet as shown, as a map (for where unplaced labels go).
    fn sheet_paper_map(&self) -> crate::overlay::ScreenMap {
        self.paper_map(self.drawing.view.canvas_rect)
    }

    /// On a sheet: align or space its picked dimensions, as for the model's. One undo step.
    /// Returns (how many moved, how many picked, whether a locked or grouped one stayed), or `None` off a sheet.
    fn align_sheet_dimensions(&mut self, spread: bool) -> Option<(usize, usize, bool)> {
        let (sheet_id, ids) = self.picked_sheet_dimensions()?;
        let paper = self.sheet_paper_map();
        let doc = &self.drawing.editor.doc;
        let sheet = doc.sheet(sheet_id)?;
        let lines = sheet_parallel(doc, sheet, &ids, &paper);
        let mut fixed = false;
        let moves: Vec<(SheetAnnotationId, SheetAnnotation)> = if spread {
            space_lines(&lines)
        } else {
            align_lines(&lines)
        }
        .into_iter()
        .filter_map(|(id, offset)| {
            // (A locked or grouped one stays.)
            let item = drift_core::SheetItem::Annotation(id);
            if self.annotation_stays(sheet, id) || sheet.group_of(item).is_some() {
                fixed = true;
                return None;
            }
            let mut a = sheet.annotations.get(&id)?.clone();
            if let SheetAnnotation::Dimension { label, .. } = &mut a {
                *label = Some(label_way(doc, sheet, id, offset));
            }
            Some((id, a))
        })
        .collect();
        if moves.is_empty() {
            return Some((0, ids.len(), fixed));
        }
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        for (id, a) in &moves {
            let _ = doc.set_sheet_annotation(sheet_id, *id, a.clone());
        }
        self.drawing.editor.commit(if spread {
            "Space sheet dimensions"
        } else {
            "Align sheet dimensions"
        });
        Some((moves.len(), ids.len(), fixed))
    }

    /// Align the picked dimensions on the first one's line, or (`spread`) space them evenly.
    /// One undo step; says what happened. On a sheet, its own picked dimensions.
    pub(crate) fn align_picked_dimensions(&mut self, spread: bool, now: f64) {
        if let Some((moved, picked, fixed)) = self.align_sheet_dimensions(spread) {
            if fixed {
                let why = crate::app::sheet_align::FIXED;
                self.set_status(why.into(), moved == 0, now);
                return;
            }
            self.say_aligned(spread, moved, picked, now);
            return;
        }
        let ids = self.picked_dimensions();
        let space = self.anno_space(&self.canvas_map());
        let moves = if spread {
            spaced(&self.drawing.editor.doc, &ids, &space)
        } else {
            aligned(&self.drawing.editor.doc, &ids, &space)
        };
        if moves.is_empty() {
            self.say_aligned(spread, 0, ids.len(), now);
            return;
        }
        self.drawing.editor.doc.begin();
        for &(id, offset) in &moves {
            self.drawing.editor.place_dimension(id, offset);
        }
        let label = if spread {
            "Space dimensions"
        } else {
            "Align dimensions"
        };
        self.drawing.editor.commit(label);
        self.say_aligned(spread, moves.len(), ids.len(), now);
    }

    /// What aligning or spacing did, on the status line: `moved` of `picked` dimensions.
    fn say_aligned(&mut self, spread: bool, moved: usize, picked: usize, now: f64) {
        if moved == 0 {
            let why = if spread {
                "Pick three or more parallel dimensions (Shift+click) to space them evenly"
            } else {
                "Pick two or more parallel dimensions (Shift+click) to align them"
            };
            self.set_status(why.into(), true, now);
            return;
        }
        let done = moved + usize::from(!spread);
        let left_out = picked.saturating_sub(done);
        let mut text = format!(
            "{} {done} dimensions",
            if spread { "Spaced" } else { "Aligned" }
        );
        if left_out > 0 {
            text.push_str(&format!(" ({left_out} not parallel, left as they were)"));
        }
        self.set_status(text, false, now);
    }

    /// Whether Align / Space evenly apply: two (or three) or more parallel dimensions picked.
    pub(crate) fn can_align_dimensions(&self) -> (bool, bool) {
        if let Some((sheet, ids)) = self.picked_sheet_dimensions() {
            let paper = self.sheet_paper_map();
            let doc = &self.drawing.editor.doc;
            let n = doc
                .sheet(sheet)
                .map_or(0, |sheet| sheet_parallel(doc, sheet, &ids, &paper).len());
            return (n >= 2, n >= 3);
        }
        let ids = self.picked_dimensions();
        let space = self.anno_space(&self.canvas_map());
        let n = placed_parallel(&self.drawing.editor.doc, &ids, &space).len();
        (n >= 2, n >= 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three horizontal distances along the x axis, their lines at y = 10, 13 and 30.
    fn three() -> (Document, [ConstraintId; 3]) {
        let mut doc = Document::new();
        let p: Vec<_> = [0.0, 10.0, 20.0, 30.0]
            .iter()
            .map(|x| doc.add_point(DVec2::new(*x, 0.0)))
            .collect();
        let mut ids = Vec::new();
        for (k, y) in [10.0, 13.0, 30.0].into_iter().enumerate() {
            let c = Constraint::HorizontalDistance {
                a: p[k],
                b: p[k + 1],
                value: 10.0,
            };
            let id = doc.add_constraint(c).unwrap();
            let anchor = drift_edit::labels::dimension_anchor(&doc, &c).unwrap();
            doc.set_placement(id, DVec2::new(anchor.x, y) - anchor)
                .unwrap();
            ids.push(id);
        }
        (doc, ids.try_into().unwrap())
    }

    /// A fixed-size canvas at `scale` points per mm, in a drawing at 1:1.
    fn space(scale: f64) -> AnnoSpace {
        let map = crate::overlay::ScreenMap {
            rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale,
            },
        };
        AnnoSpace::screen(&map, 1.0)
    }

    fn line_y(doc: &Document, id: ConstraintId) -> f64 {
        let c = doc.constraint(id).unwrap();
        drift_edit::labels::dimension_anchor(doc, c).unwrap().y + doc.placement(id).unwrap().y
    }

    #[test]
    fn a_dragged_label_snaps_level_with_another() {
        let (doc, [a, b, _]) = three();
        let c = *doc.constraint(b).unwrap();
        let anchor = drift_edit::labels::dimension_anchor(&doc, &c).unwrap();
        // Dragged to y = 10.3 at 10 pt per mm: 3 pt from the first's line, so it snaps.
        let (offset, guide) = snap_label(&doc, b, &c, DVec2::new(0.0, 10.3) - anchor, &space(10.0));
        assert!(((anchor + offset).y - line_y(&doc, a)).abs() < 1e-9);
        assert!(guide.is_some());
        // Too far (2 mm = 20 pt): left where it is.
        let (offset, guide) = snap_label(&doc, b, &c, DVec2::new(0.0, 12.0) - anchor, &space(10.0));
        assert!(((anchor + offset).y - 12.0).abs() < 1e-9);
        assert!(guide.is_none());
    }

    #[test]
    fn picked_dimensions_align_and_space_evenly() {
        let (mut doc, ids) = three();
        for (id, offset) in aligned(&doc, &ids, &space(10.0)) {
            doc.set_placement(id, offset).unwrap();
        }
        for id in ids {
            assert!((line_y(&doc, id) - 10.0).abs() < 1e-9);
        }
        let (mut doc, ids) = three();
        for (id, offset) in spaced(&doc, &ids, &space(10.0)) {
            doc.set_placement(id, offset).unwrap();
        }
        let ys: Vec<f64> = ids.iter().map(|id| line_y(&doc, *id)).collect();
        assert!((ys[0] - 10.0).abs() < 1e-9 && (ys[1] - 20.0).abs() < 1e-9);
        assert!((ys[2] - 30.0).abs() < 1e-9);
        // A vertical dimension picked with them isn't parallel: left alone.
        let q = doc.add_point(DVec2::new(0.0, 50.0));
        let origin = doc.iter().next().unwrap().0;
        let vertical = doc
            .add_constraint(Constraint::VerticalDistance {
                a: q,
                b: origin,
                value: 50.0,
            })
            .unwrap();
        let moved = aligned(&doc, &[ids[0], vertical, ids[2]], &space(10.0));
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].0, ids[2]);
    }
}
