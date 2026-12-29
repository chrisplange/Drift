//! Many picks and where they were, for what is found of them and stays true while they move
//! as one: whether they can be combined or spaced out, their transform box (#253).

use std::cell::Cell;

use drift_core::{DVec2, EntityId, Shape};

use crate::editor::Editor;
use crate::fills::{anchor, moved_by};

/// Picks from which it pays: fewer are gone through again in no time.
const MANY: usize = 256;

/// The picked curves and points as they were, and the drawing they were in.
pub struct PicksAt {
    lineage: u64,
    /// ([`make_up`](drift_core::Document::make_up): what a move does to the fills round the
    /// picks is no change of theirs.)
    make_up: u64,
    /// The revision they were last looked at in, and how far from here they were.
    last: Cell<(u64, DVec2)>,
    /// (None: not shown.)
    picks: Vec<(EntityId, Option<Shape>)>,
}

impl PicksAt {
    /// `ed`'s picks as they are, if they are many, and nothing but curves and points is picked.
    pub fn of(ed: &Editor) -> Option<Self> {
        let alone = ed.selected_instances.is_empty()
            && ed.selected_texts.is_empty()
            && ed.selected_fills.is_empty()
            && ed.selected_region.is_none();
        (alone && ed.selection.len() >= MANY).then(|| Self {
            lineage: ed.doc.lineage(),
            make_up: ed.doc.make_up(),
            last: Cell::new((ed.doc.revision(), DVec2::ZERO)),
            picks: (ed.selection.iter())
                .map(|&id| (id, ed.index.shape(id).copied()))
                .collect(),
        })
    }

    /// How far `ed`'s picks are from here, if they are the same ones, all moved by one offset
    /// (to rounding) and turned or reshaped in no way, with nothing else changed but where
    /// things are, and fills. None otherwise.
    pub fn moved(&self, ed: &Editor) -> Option<DVec2> {
        let same = self.lineage == ed.doc.lineage()
            && self.make_up == ed.doc.make_up()
            && self.picks.len() == ed.selection.len()
            && ed.selected_instances.is_empty()
            && ed.selected_texts.is_empty()
            && ed.selected_fills.is_empty()
            && ed.selected_region.is_none()
            && ed.index.is_current(&ed.doc);
        if !same {
            return None;
        }
        let (seen, by) = self.last.get();
        if seen == ed.doc.revision() {
            let ids = self.picks.iter().map(|(id, _)| id);
            return ids.eq(&ed.selection).then_some(by);
        }
        let mut by = None;
        for ((was_id, was), id) in self.picks.iter().zip(&ed.selection) {
            if was_id != id {
                return None;
            }
            match (was, ed.index.shape(*id)) {
                (None, None) => {}
                (Some(was), Some(now)) => {
                    let by = *by.get_or_insert_with(|| anchor(now) - anchor(was));
                    if !moved_by(was, now, by) {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        if let Some(by) = by {
            self.last.set((ed.doc.revision(), by));
        }
        by
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_sketches::torture_sketch;

    /// Many picks moved together are known to be; one of them moved apart, resized or
    /// restyled, or other picks, aren't.
    #[test]
    fn picks_are_followed_only_as_they_move_as_one() {
        let (doc, _) = torture_sketch();
        let mut ed = Editor::new(doc);
        let all: Vec<EntityId> = ed.doc.iter().map(|(id, _)| id).take(2000).collect();
        ed.selection = all.iter().copied().collect();
        let at = PicksAt::of(&ed).expect("many");
        assert_eq!(at.moved(&ed), Some(DVec2::ZERO));
        let points = ed.doc.defining_points(all.iter().copied());
        let by = DVec2::new(1234.5, -0.125);
        let shift = |ed: &mut Editor, points: &std::collections::BTreeSet<EntityId>, by| {
            ed.doc.begin();
            for p in points {
                let to = ed.doc.point(*p).unwrap() + by;
                ed.doc.set_point(*p, to).unwrap();
            }
            ed.doc.commit("Move");
            ed.sync();
        };
        shift(&mut ed, &points, by);
        let moved = at.moved(&ed).expect("moved as one");
        assert!(moved.distance(by) < 1e-9, "{moved}");
        // One point of them on its own.
        let one = [*points.first().unwrap()].into();
        shift(&mut ed, &one, DVec2::new(1e-3, 0.0));
        assert_eq!(at.moved(&ed), None);
        shift(&mut ed, &one, DVec2::new(-1e-3, 0.0));
        assert!(at.moved(&ed).is_some());
        // Other picks, as many.
        let first = ed.selection.pop_first().unwrap();
        let spare = ed.doc.iter().map(|(id, _)| id).nth(3000).unwrap();
        ed.selection.insert(spare);
        assert_eq!(at.moved(&ed), None);
        ed.selection.remove(&spare);
        ed.selection.insert(first);
        assert!(at.moved(&ed).is_some());
        // Few are looked at afresh.
        ed.selection = all.into_iter().take(MANY - 1).collect();
        assert!(PicksAt::of(&ed).is_none());
    }
    /// What is kept of many picks and of a big drawing's overlaps through moves, partial
    /// moves, undo, deletes and changes of layer is what a fresh editor finds.
    #[test]
    fn what_is_kept_through_edits_is_what_a_fresh_editor_finds() {
        let mut ed = Editor::new(drift_core::Document::new());
        ed.doc.begin();
        drift_io::dxf::add_to_document(&mut ed.doc, &crate::test_sketches::big_drawing(120));
        // Some lines drawn twice, one of them part way along.
        let lines: Vec<EntityId> = (ed.doc.iter())
            .filter(|(_, e)| matches!(e.kind, drift_core::EntityKind::Line { .. }))
            .map(|(id, _)| id)
            .step_by(40)
            .collect();
        for (k, l) in lines.iter().enumerate() {
            let Some(Shape::Line { a, b }) = ed.doc.shape(*l) else {
                panic!("a line");
            };
            let from = ed
                .doc
                .add_point(a.lerp(b, if k % 2 == 0 { 0.0 } else { 0.25 }));
            let to = ed.doc.add_point(b);
            ed.doc.add_line(from, to).unwrap();
        }
        ed.commit_import("Import");
        ed.settle_areas();
        let other = ed.add_layer("Other");
        let points = |ed: &Editor, every: usize| -> Vec<(EntityId, DVec2)> {
            (ed.doc.iter())
                .filter_map(|(id, e)| match e.kind {
                    drift_core::EntityKind::Point(p) => Some((id, p)),
                    _ => None,
                })
                .step_by(every)
                .collect()
        };
        let curves = |ed: &Editor| -> Vec<EntityId> {
            let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point());
            curves.map(|(id, _)| id).collect()
        };
        ed.selection = curves(&ed).into_iter().collect();
        assert!(ed.overlapping().len() >= lines.len());
        let mut kept = 0;
        for step in 0..16 {
            match step % 8 {
                0 | 1 | 5 => {
                    let all = points(&ed, 1);
                    ed.doc.begin();
                    let by = DVec2::new(311.7 * f64::from(step + 1), -45.5);
                    ed.doc.move_points(&all, by);
                    assert!(ed.commit("Move all"));
                }
                2 => {
                    let some = points(&ed, 7);
                    ed.doc.begin();
                    ed.doc.move_points(&some, DVec2::new(3.5, 0.0));
                    assert!(ed.commit("Move some"));
                }
                3 => assert!(ed.undo()),
                4 => {
                    let gone = curves(&ed)[usize::try_from(step).unwrap() * 3];
                    ed.doc.begin();
                    ed.doc.delete([gone]);
                    assert!(ed.commit("Delete"));
                }
                6 => {
                    let one = curves(&ed)[11];
                    ed.doc.begin();
                    ed.doc.set_entity_layer(one, other).unwrap();
                    assert!(ed.commit("Layer"));
                }
                _ => {
                    let mut l = ed.doc.layer(other).unwrap().clone();
                    l.visible = !l.visible;
                    ed.update_layer(other, l);
                }
            }
            ed.settle_areas();
            ed.sync();
            let mut fresh = Editor::new(ed.doc.clone());
            fresh.selection = ed.selection.clone();
            fresh.sync();
            assert_eq!(ed.overlapping(), fresh.overlapping(), "step {step}");
            kept += usize::from(ed.many_box.as_ref().is_some_and(|b| b.follows(&ed)));
            let (was, is) = (ed.transform_box(), fresh.transform_box());
            let (was, is) = (was.expect("a box"), is.expect("a box"));
            assert_eq!(was.ids, is.ids, "step {step}");
            let off = (was.bounds.min.distance(is.bounds.min))
                .max(was.bounds.max.distance(is.bounds.max));
            assert!(off < 1e-6, "step {step}: {off}");
            assert_eq!(ed.can_distribute(), fresh.can_distribute(), "step {step}");
        }
        assert!(kept >= 4, "the box was kept {kept} times");
    }

    /// Curves that hang together are one object however many are picked, and three that stand
    /// apart are three.
    #[test]
    fn a_chain_cant_be_distributed_and_three_loose_lines_can() {
        let mut ed = Editor::new(drift_core::Document::new());
        ed.doc.begin();
        let chain = |ed: &mut Editor, n: usize, y: f64| -> Vec<EntityId> {
            let p: Vec<EntityId> = (0..=n)
                .map(|k| {
                    let zig = if k % 2 == 0 { y } else { y + 3.0 };
                    ed.doc.add_point(DVec2::new(k as f64 * 5.0, zig))
                })
                .collect();
            let sides = p.windows(2);
            sides
                .map(|w| ed.doc.add_line(w[0], w[1]).unwrap())
                .collect()
        };
        let long = chain(&mut ed, 300, 0.0);
        let short: Vec<EntityId> = (1..4)
            .flat_map(|k| chain(&mut ed, 2, f64::from(k) * 20.0))
            .collect();
        ed.commit("Chains");
        ed.selection = long.iter().copied().collect();
        // (Sides that hang together but share no closed shape are objects of their own, joined
        // where they meet.)
        assert!(!ed.can_distribute(), "one chain");
        ed.selection.extend(&short[..2]);
        assert!(!ed.can_distribute(), "two chains");
        ed.selection.extend(&short[2..3]);
        assert!(ed.can_distribute(), "three chains");
    }
}
