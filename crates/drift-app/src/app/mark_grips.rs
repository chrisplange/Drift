//! Parts of a mark that are dragged on their own on the canvas: a grid line's bubbles, set
//! to one side on an elbow, the label of a level, coordinates or a slope, the ends and
//! corners of a section's cutting line, and what an elevation mark sees.

use drift_core::{Annotation, AnnotationId, Document, GRID_SHIFT_MAX, SPOT_REACH, SpotKind};
use drift_edit::labels::line_ends;
use eframe::egui::{self, PointerButton};

use crate::annotations::AnnoSpace;
use crate::app::mark_views::SightPart;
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
    /// An end or a corner of a section's cutting line, counted from its first end.
    Corner(usize),
    /// A part of what a way of an elevation mark sees ([`Annotation::arms`]).
    Sight(usize, SightPart),
}

/// How near a corner's grip the pointer takes hold of it (points).
const GRIP_REACH: f32 = 7.0;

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

/// The ends and corners of a section's cutting line as it is laid out, on screen.
pub(crate) fn corners(a: &Annotation, l: &NoteLayout) -> Vec<egui::Pos2> {
    match (a, l.marks.first()) {
        (Annotation::Section { .. }, Some(Mark::Stroke(points))) => points.clone(),
        _ => Vec::new(),
    }
}

/// The part of a mark under `p` that a drag there moves on its own (a section's corners only
/// once it is `picked`, when their grips show).
fn grip_at(a: &Annotation, l: &NoteLayout, p: egui::Pos2, picked: bool) -> Option<MarkGrip> {
    match a {
        Annotation::Section { .. } if picked => corners(a, l)
            .iter()
            .position(|c| c.distance(p) <= GRIP_REACH)
            .map(MarkGrip::Corner),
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
    /// The mark with the grip brought to `at` (on screen), where `to` is in the drawing. A
    /// corner that is `free` there (snapped to nothing) lines up with those beside it.
    fn to(
        &self,
        doc: &Document,
        space: &AnnoSpace,
        map: &ScreenMap,
        at: egui::Pos2,
        (mut to, free): (DVec2, bool),
    ) -> Annotation {
        let mut a = self.was.clone();
        // Points on screen to a paper mm.
        let mm = space.placed_mm() * space.zoom.map_or(1.0, |z| z.k);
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
                let to = *label + map.unway(by / mm);
                if to.is_finite() {
                    *label = to.clamp(-far, far);
                }
                // (A level stands at its own height.)
                if matches!(what, SpotKind::Level { .. }) {
                    label.y = 0.0;
                }
            }
            (MarkGrip::Corner(k), Annotation::Section { a, b, via, .. }) => {
                let mut line = self.was.cutting_line();
                if k < line.len() {
                    // Level or plumb with a corner beside it when it nearly is.
                    let near = f64::from(GRIP_REACH) / map.camera.scale;
                    // (Not with one it was already about on: a small jog stays one.)
                    let beside = [k.checked_sub(1), Some(k + 1)].into_iter().flatten();
                    let beside = beside.filter_map(|i| line.get(i));
                    for q in beside.filter(|q| free && q.distance(line[k]) > 2.0 * near) {
                        for axis in 0..2 {
                            if (to[axis] - q[axis]).abs() < near {
                                to[axis] = q[axis];
                            }
                        }
                    }
                    line[k] = to;
                    // (Dropped on the one beside it, a corner goes; the line keeps two ends.)
                    let mut left = line.clone();
                    left.dedup();
                    if left.len() >= 2 {
                        *a = left[0];
                        *b = left[left.len() - 1];
                        *via = left[1..left.len() - 1].to_vec();
                    }
                }
            }
            (MarkGrip::Sight(k, part), Annotation::Elevation { at: stands, .. }) => {
                // (The mark as it was has the range the lines showed: see `take_sight_grip`.)
                let arms = self.was.arms();
                if let Some((arm, mut range)) = arms.get(k).and_then(|a| Some((a, a.range?))) {
                    let look = DVec2::from_angle(arm.angle.to_radians());
                    let from = to - *stands;
                    // No narrower or shallower than a grip is across.
                    let least = f64::from(GRIP_REACH) / map.camera.scale;
                    let across = from.dot(-look.perp());
                    match part {
                        SightPart::Left => range.left = across.min(range.right - least),
                        SightPart::Right => range.right = across.max(range.left + least),
                        SightPart::Far => range.depth = from.dot(look).max(least),
                    }
                    if range.holds() {
                        a.set_range(k, Some(range));
                    }
                }
            }
            (
                MarkGrip::Bubble(_) | MarkGrip::Label | MarkGrip::Corner(_) | MarkGrip::Sight(..),
                _,
            ) => {}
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
        let picked = self.drawing.editor.selected_annotation == Some(id);
        let Some(grip) = layouts
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| grip_at(&was, l, at, picked))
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

    /// Take hold of a grip of the picked elevation mark's lines at `at`, if one is there:
    /// an end of an indicator line or a view range line. True if it did. From then the way
    /// keeps the range its lines showed.
    pub(crate) fn take_sight_grip(&mut self, map: &ScreenMap, at: egui::Pos2) -> bool {
        let Some(id) = self.drawing.editor.selected_annotation else {
            return false;
        };
        let near = |(_, _, p): &(usize, SightPart, egui::Pos2)| p.distance(at) <= GRIP_REACH;
        let Some((k, part, _)) = self.sight_grips(map).into_iter().find(near) else {
            return false;
        };
        let Some(mut was) = self.drawing.editor.doc.annotation(id).cloned() else {
            return false;
        };
        let Some(sight) = self.picked_sights().get(k).copied() else {
            return false;
        };
        was.set_range(k, Some(sight.range));
        self.drawing.mark_drag = Some(MarkDrag {
            id,
            grip: MarkGrip::Sight(k, part),
            from: at,
            was,
        });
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
        let alt = response.ctx.input(|i| i.modifiers.alt);
        let ok = self.guarded("while moving the mark", |app| {
            if let Some(at) = at {
                let space = app.anno_space(map);
                // (With Alt, just where the pointer is.)
                let raw = (map.to_world(at), false);
                let to = match drag.grip {
                    MarkGrip::Corner(_) | MarkGrip::Sight(..) if !alt => {
                        let on = app.leader_anchor(map, at);
                        let free = matches!(on, drift_core::Anchor::Free(_));
                        let doc = &app.drawing.editor.doc;
                        doc.anchor_pos(&on).map_or(raw, |p| (p, free))
                    }
                    _ => raw,
                };
                let ed = &mut app.drawing.editor;
                let moved = drag.to(&ed.doc, &space, map, at, to);
                let _ = ed.doc.set_annotation(drag.id, moved);
            }
            if done {
                app.drawing.editor.commit(match drag.grip {
                    MarkGrip::Bubble(_) => "Move grid bubble",
                    MarkGrip::Label => "Move label",
                    MarkGrip::Corner(_) => "Move section line",
                    MarkGrip::Sight(..) => "Set view range",
                });
            }
        });
        if done || ok.is_none() {
            self.drawing.mark_drag = None;
        }
        true
    }

    /// Give up a note, a mark, a dimension or a part of one being dragged: it goes back, and the step its
    /// drag holds open with it (an undo or another sheet inside that step would end up in it).
    /// True if there was one.
    pub(crate) fn cancel_note_drag(&mut self) -> bool {
        let d = &mut self.drawing;
        let held = [
            d.note_drag.take().is_some(),
            d.mark_drag.take().is_some(),
            d.leader_grip.take().is_some(),
            d.label_drag.take().is_some(),
            d.ext_drag.take().is_some(),
            d.array_dim_drag.take().is_some(),
        ];
        if !held.contains(&true) {
            return false;
        }
        d.dim_guide = None;
        d.row_drag = Vec::new();
        d.editor.doc.rollback();
        d.editor.sync();
        true
    }

    /// Whether `id`'s annotation has a part in hand.
    pub(crate) fn mark_in_hand(&self, id: AnnotationId) -> bool {
        self.drawing.mark_drag.as_ref().is_some_and(|d| d.id == id)
    }
}
