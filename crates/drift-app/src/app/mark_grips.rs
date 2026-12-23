//! Parts of a mark that are dragged on their own on the canvas: a grid line's bubbles, set
//! to one side on an elbow, and the label of a level, coordinates or a slope.

use drift_core::{Annotation, AnnotationId, Document, GRID_SHIFT_MAX, SPOT_REACH, SpotKind};
use drift_edit::labels::line_ends;
use eframe::egui::{self, PointerButton};

use crate::annotations::{AnnoSpace, PT_PER_MM};
use crate::notes::{Mark, NoteLayout, in_polygon};
use crate::overlay::ScreenMap;
use crate::*;

/// A part of a mark in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkGrip {
    /// The bubble at an end of a grid line (0 its first end, 1 its second).
    Bubble(usize),
    /// The label of a level, coordinates or a slope.
    Label,
}

/// A mark being changed by one of its grips.
#[derive(Clone, Debug)]
pub(crate) struct MarkDrag {
    id: AnnotationId,
    grip: MarkGrip,
    /// Where it was taken hold of, on screen, and the mark as it was then.
    from: egui::Pos2,
    was: Annotation,
}

/// Nearer the line than this (paper mm), a bubble goes back on it.
const ON_LINE_MM: f64 = 1.5;

/// The part of a mark under `p` that a drag there moves on its own.
fn grip_at(a: &Annotation, l: &NoteLayout, p: egui::Pos2) -> Option<MarkGrip> {
    match a {
        Annotation::Grid { .. } => bubble_at(a, l, p).map(MarkGrip::Bubble),
        Annotation::Spot { .. } => Some(MarkGrip::Label),
        _ => None,
    }
}

/// The bubble of a grid line under `p`: which end's.
fn bubble_at(a: &Annotation, l: &NoteLayout, p: egui::Pos2) -> Option<usize> {
    let Annotation::Grid { heads, .. } = a else {
        return None;
    };
    let rings = l.marks.iter().filter_map(|m| match m {
        Mark::Band { outer, .. } => Some(outer),
        _ => None,
    });
    let ends = [0, 1].into_iter().filter(|i| heads[*i]);
    ends.zip(rings)
        .find(|(_, ring)| in_polygon(ring, p))
        .map(|(end, _)| end)
}

impl MarkDrag {
    /// The mark with the grip brought to `at` (on screen).
    fn to(&self, doc: &Document, space: &AnnoSpace, map: &ScreenMap, at: egui::Pos2) -> Annotation {
        let mut a = self.was.clone();
        // Points on screen to a paper mm.
        let mm = PT_PER_MM * space.zoom.map_or(1.0, |z| z.k);
        let by = at - self.from;
        match (self.grip, &mut a) {
            (MarkGrip::Bubble(end), Annotation::Grid { line, shift, .. }) => {
                if let Some((p, q)) = line_ends(doc, *line) {
                    let along = (map.to_screen(q) - map.to_screen(p)).normalized();
                    // (Left of the line, the screen's y going down.)
                    let left = egui::vec2(along.y, -along.x);
                    let to = shift[end] + f64::from(by.dot(left) / mm);
                    if to.is_finite() {
                        shift[end] = if to.abs() < ON_LINE_MM {
                            0.0
                        } else {
                            ((to * 2.0).round() / 2.0).clamp(-GRID_SHIFT_MAX, GRID_SHIFT_MAX)
                        };
                    }
                }
            }
            (MarkGrip::Label, Annotation::Spot { label, what, .. }) => {
                let far = DVec2::splat(SPOT_REACH);
                let to = *label + DVec2::new(f64::from(by.x / mm), f64::from(-by.y / mm));
                if to.is_finite() {
                    *label = to.clamp(-far, far);
                }
                // (A level stands at its own height.)
                if matches!(what, SpotKind::Level { .. }) {
                    label.y = 0.0;
                }
            }
            (MarkGrip::Bubble(_) | MarkGrip::Label, _) => {}
        }
        a
    }
}

impl DriftApp {
    /// Take hold of a part of the annotation `id` at `at`, if a drag there moves that part
    /// alone. True if it did.
    pub(crate) fn take_mark_grip(
        &mut self,
        id: AnnotationId,
        layouts: &[NoteLayout],
        at: egui::Pos2,
    ) -> bool {
        let Some(was) = self.drawing.editor.doc.annotation(id).cloned() else {
            return false;
        };
        // (A line on a locked layer stays as it is, and so does what names it.)
        if self
            .drawing
            .editor
            .grid_line(id)
            .is_some_and(|line| self.drawing.editor.is_locked(line))
        {
            return false;
        }
        let Some(grip) = layouts
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| grip_at(&was, l, at))
        else {
            return false;
        };
        self.drawing.mark_drag = Some(MarkDrag {
            id,
            grip,
            from: at,
            was,
        });
        self.drawing.editor.selected_annotation = Some(id);
        self.drawing.editor.pick_grid_line(id, true);
        self.drawing.editor.doc.begin();
        true
    }

    /// Go on with the grip in hand. True while there is one.
    pub(crate) fn mark_grip_input(&mut self, response: &egui::Response, map: &ScreenMap) -> bool {
        let Some(drag) = self.drawing.mark_drag.clone() else {
            return false;
        };
        let at = response.interact_pointer_pos();
        let done = !response.dragged_by(PointerButton::Primary);
        let ok = self.guarded("while moving the mark", |app| {
            if let Some(at) = at {
                let space = app.anno_space(map);
                let ed = &mut app.drawing.editor;
                let moved = drag.to(&ed.doc, &space, map, at);
                let _ = ed.doc.set_annotation(drag.id, moved);
            }
            if done {
                app.drawing.editor.commit(match drag.grip {
                    MarkGrip::Bubble(_) => "Move grid bubble",
                    MarkGrip::Label => "Move label",
                });
            }
        });
        if done || ok.is_none() {
            self.drawing.mark_drag = None;
        }
        true
    }

    /// Give up a note, a mark or a part of one being dragged: it goes back, and the step its
    /// drag holds open with it (an undo or another sheet inside that step would end up in it).
    /// True if there was one.
    pub(crate) fn cancel_note_drag(&mut self) -> bool {
        let d = &mut self.drawing;
        let held = [
            d.note_drag.take().is_some(),
            d.mark_drag.take().is_some(),
            d.leader_grip.take().is_some(),
        ];
        if !held.contains(&true) {
            return false;
        }
        d.editor.doc.rollback();
        d.editor.sync();
        true
    }

    /// Whether `id`'s annotation has a part in hand.
    pub(crate) fn mark_in_hand(&self, id: AnnotationId) -> bool {
        self.drawing.mark_drag.as_ref().is_some_and(|d| d.id == id)
    }
}
