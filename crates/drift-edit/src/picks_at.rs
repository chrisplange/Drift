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
    /// How far from the origin the farthest of them was.
    reach: f64,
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
            reach: reach(picks(ed)),
            picks: (ed.selection.iter())
                .map(|&id| (id, ed.index.shape(id).copied()))
                .collect(),
        })
    }

    /// [`moved`](Self::moved), and about as far from the origin as they were (within twice):
    /// for what goes by a tolerance that grows with that.
    pub fn moved_nearby(&self, ed: &Editor) -> bool {
        self.moved(ed)
            // (Moved by no more than half of it, they are: no need to look.)
            .is_some_and(|by| {
                2.0 * by.abs().max_element() <= self.reach
                    || within_twice(reach(picks(ed)), self.reach)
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

/// The shapes of the picks that show.
fn picks(ed: &Editor) -> impl Iterator<Item = &Shape> {
    ed.selection.iter().filter_map(|id| ed.index.shape(*id))
}

/// How far from the origin the farthest of `shapes` is.
pub(crate) fn reach<'a>(shapes: impl Iterator<Item = &'a Shape>) -> f64 {
    shapes
        .map(|s| {
            let b = s.bounds();
            b.min.abs().max(b.max.abs()).max_element()
        })
        .fold(0.0, f64::max)
}

/// Whether two [`reach`]es are within twice of each other. A tolerance that grows with the
/// distance from the origin then finds the same at both, but for what is within twice of it.
pub(crate) fn within_twice(a: f64, b: f64) -> bool {
    a <= 2.0 * b.max(1.0) && b <= 2.0 * a.max(1.0)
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
        assert!(ed.three_stand_apart(), "without sorting them all");
        assert!(ed.can_distribute(), "three chains");
    }

    /// Curves moved whole, one of them changed, then all but that one moved back: what
    /// overlapped then doesn't now. (Where the curves were is kept as of the last look, not
    /// some of them from before the first move.)
    #[test]
    fn overlaps_are_found_again_when_all_but_an_edited_curve_move_back() {
        let mut ed = Editor::new(drift_core::Document::new());
        ed.doc.begin();
        let line = |ed: &mut Editor, k: u32| {
            let y = f64::from(k) * 5.0;
            let a = ed.doc.add_point(DVec2::new(0.0, y));
            let b = ed.doc.add_point(DVec2::new(50.0, y));
            ed.doc.add_line(a, b).unwrap()
        };
        for k in 0..1200 {
            line(&mut ed, k);
        }
        let on_top = line(&mut ed, 7);
        assert!(ed.commit("Lines"));
        let other = ed.add_layer("Other");
        assert_eq!(*ed.overlapping(), [on_top]);
        let shift = |ed: &mut Editor, x: f64, but: Option<EntityId>| {
            let own = ed.doc.defining_points(but);
            let points: Vec<(EntityId, DVec2)> = (ed.doc.iter())
                .filter(|(id, _)| !own.contains(id))
                .filter_map(|(id, _)| Some((id, ed.doc.point(id).ok()?)))
                .collect();
            ed.doc.begin();
            ed.doc.move_points(&points, DVec2::new(x, 0.0));
            assert!(ed.commit("Move"));
        };
        let before = ed.overlapping();
        shift(&mut ed, 100.0, None);
        assert!(
            std::rc::Rc::ptr_eq(&before, &ed.overlapping()),
            "looked through again after a move of everything"
        );
        ed.doc.begin();
        ed.doc.set_entity_layer(on_top, other).unwrap();
        assert!(ed.commit("Layer"));
        assert_eq!(*ed.overlapping(), [on_top]);
        shift(&mut ed, -100.0, Some(on_top));
        assert!(ed.overlapping().is_empty(), "{:?}", ed.overlapping());
        shift(&mut ed, 100.0, Some(on_top));
        assert_eq!(*ed.overlapping(), [on_top]);
    }

    /// What goes by a tolerance that grows with the distance from the origin is kept only
    /// about as far out.
    #[test]
    fn picks_moved_far_out_are_not_nearby() {
        let (doc, _) = torture_sketch();
        let mut ed = Editor::new(doc);
        ed.selection = ed.doc.iter().map(|(id, _)| id).collect();
        let at = PicksAt::of(&ed).unwrap();
        for (x, near) in [(300.0, true), (-300.0, true), (5e6, false), (-5e6, true)] {
            let points: Vec<_> = (ed.doc.iter())
                .filter_map(|(id, _)| Some((id, ed.doc.point(id).ok()?)))
                .collect();
            ed.doc.begin();
            ed.doc.move_points(&points, DVec2::new(x, 0.0));
            ed.doc.commit("Move");
            ed.sync();
            assert_eq!(at.moved_nearby(&ed), near, "{x}");
            assert!(at.moved(&ed).is_some());
        }
    }

    /// A move of a whole drawing leaves its stack the one it was.
    #[test]
    fn a_move_keeps_the_stack() {
        let mut ed = Editor::new(drift_core::Document::new());
        ed.doc.begin();
        drift_io::dxf::add_to_document(&mut ed.doc, &crate::test_sketches::big_drawing(9));
        ed.commit_import("Import");
        ed.settle_areas();
        let stack = ed.stack();
        let points: Vec<_> = (ed.doc.iter())
            .filter_map(|(id, _)| Some((id, ed.doc.point(id).ok()?)))
            .collect();
        ed.doc.begin();
        ed.fill_shapes();
        ed.doc.move_points(&points, DVec2::new(70.0, 5.0));
        ed.sync();
        assert!(std::rc::Rc::ptr_eq(&stack, &ed.stack()), "made again");
    }
    /// Curves nearly on each other overlap by a tolerance that grows with the distance from
    /// the origin: after a move far out, or back, the overlaps are looked for again, however
    /// many moves it takes to get there.
    #[test]
    fn overlaps_are_found_again_after_a_long_move() {
        let mut ed = Editor::new(drift_core::Document::new());
        ed.doc.begin();
        for k in 0..1000 {
            for (n, off) in [0.0, 0.05].into_iter().enumerate() {
                if n == 1 && k % 100 != 0 {
                    continue;
                }
                let at = DVec2::new(0.0, f64::from(k) * 20.0 + off);
                let a = ed.doc.add_point(at);
                let b = ed.doc.add_point(at + DVec2::new(500.0, 300.0));
                ed.doc.add_line(a, b).unwrap();
            }
        }
        assert!(ed.commit("Lines"));
        assert!(ed.overlapping().is_empty());
        let mut found = Vec::new();
        for x in [1e6, -1e6, 1e4, 2e4, 4e4, 1e5, 2e5, 4e5, 8e5, -1.575e6] {
            let points: Vec<_> = (ed.doc.iter())
                .filter_map(|(id, _)| Some((id, ed.doc.point(id).ok()?)))
                .collect();
            ed.doc.begin();
            ed.doc.move_points(&points, DVec2::new(x, 0.0));
            assert!(ed.commit("Move"));
            let fresh = Editor::new(ed.doc.clone());
            assert_eq!(ed.overlapping(), fresh.overlapping(), "moved by {x}");
            found.push(ed.overlapping().len());
        }
        assert!(found.contains(&0) && found.contains(&10), "{found:?}");
    }
}
