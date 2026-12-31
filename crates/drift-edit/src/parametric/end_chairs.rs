//! Chairs at the ends of a dining table, ticked on its copies. A copy's values can't add
//! curves, so a table with a chair at an end is a block of its own ([`library::end_chairs`]):
//! ticking an end makes the copy one of that block, of the same type and with the same
//! values, where it stands.

use super::*;
use crate::library;

/// Where an end of a placed table is, as it is seen on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Top,
    Right,
    Bottom,
}

impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Side::Left => "Left",
            Side::Top => "Top",
            Side::Right => "Right",
            Side::Bottom => "Bottom",
        }
    }

    /// The side `dir` (a unit direction) is nearest to.
    fn towards(dir: DVec2) -> Self {
        // (A table at 45° has a left and a right end.)
        if dir.x.abs() + 1e-6 >= dir.y.abs() {
            if dir.x < 0.0 { Side::Left } else { Side::Right }
        } else if dir.y > 0.0 {
            Side::Top
        } else {
            Side::Bottom
        }
    }
}

/// An end of the picked tables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableEnd {
    /// Where it is on the first picked copy.
    pub side: Side,
    /// Whether the first picked copy has a chair there.
    pub on: bool,
    /// Some of the picked copies have one there and some don't.
    pub mixed: bool,
}

/// The ends of the picked tables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndChairs {
    /// Left then right, or top then bottom.
    pub ends: [TableEnd; 2],
    /// A picked copy's block is no longer drawn as the library draws it, so there is no
    /// block that is the same table with other chairs.
    pub edited: bool,
}

/// A picked table: its copy, which of the library's tables it is, and its left and right
/// ends' chairs (as the block has them).
struct Table {
    copy: InstanceId,
    placed: Instance,
    of: &'static [Block; 4],
    chairs: [bool; 2],
}

/// The directions of a placed table's left and right ends.
fn directions(i: &Instance) -> [DVec2; 2] {
    let along = i.placement().axes().0.normalize_or(DVec2::X);
    [-along, along]
}

impl Table {
    /// Which of its ends is towards `dirs[slot]`, the ends of the first picked table (its
    /// own of that place, when it stands square to that one).
    fn end(&self, dirs: [DVec2; 2], slot: usize) -> usize {
        let mine = directions(&self.placed);
        let toward = mine[slot].dot(dirs[slot]);
        if toward < -1e-6 { 1 - slot } else { slot }
    }
}

/// Whether `block` still draws what the library's `own` does (its types and values aside).
fn as_in_library(block: &Block, own: &Block) -> bool {
    const SAME: f64 = 1e-3;
    let tops = |b: &Block| -> Vec<FillKind> {
        b.fills
            .iter()
            .filter(|f| !f.under)
            .map(|f| f.kind.clone())
            .collect()
    };
    block.is_parametric()
        && block.items.len() == own.items.len()
        && tops(block) == tops(own)
        && block.items.iter().zip(&own.items).all(|(a, b)| {
            let (x, y) = (a.shape.bounds(), b.shape.bounds());
            std::mem::discriminant(&a.shape) == std::mem::discriminant(&b.shape)
                && (a.style, a.appearance, a.under) == (b.style, b.appearance, b.under)
                && x.min.distance(y.min) < SAME
                && x.max.distance(y.max) < SAME
        })
}

/// One of a sketch's variables with some values set.
struct Worked {
    variable: VariableId,
    kind: Kind,
    text: String,
    value: f64,
}

/// A sketch's variables with `values` for some of them, by name.
fn worked(sketch: &Document, values: &BTreeMap<VariableId, String>) -> BTreeMap<String, Worked> {
    let mut with = sketch.sketch_copy();
    for (v, e) in values {
        let _ = with.set_variable_expr(*v, e);
    }
    let eval = params::evaluate(&with);
    with.variables()
        .filter_map(|(variable, v)| {
            let value = eval.value(&with, variable)?.ok()?;
            Some((
                v.name.clone(),
                Worked {
                    variable,
                    kind: v.kind,
                    text: v.expr.clone(),
                    value,
                },
            ))
        })
        .collect()
}

/// The changes to `under` that give `sketch` the values `wanted` (of another block's sketch
/// with variables of the same names), as they are written there where that means the same.
fn changes_to(
    sketch: &Document,
    under: &BTreeMap<VariableId, String>,
    wanted: &BTreeMap<String, Worked>,
) -> BTreeMap<VariableId, String> {
    const SAME: f64 = 1e-6;
    let mut own = BTreeMap::new();
    for (name, has) in worked(sketch, under) {
        if let Some(w) = wanted.get(&name)
            && (w.value - has.value).abs() > SAME
        {
            own.insert(has.variable, w.text.clone());
        }
    }
    // (A plain number reads in its own sketch's units, which may not be this one's.)
    let mut all = under.clone();
    all.extend(own.iter().map(|(v, e)| (*v, e.clone())));
    let got = worked(sketch, &all);
    for (name, w) in wanted {
        if let Some(variable) = sketch.variable_named(name)
            && let Some(text) = own.get_mut(&variable)
            && got
                .get(name)
                .is_none_or(|g| (g.value - w.value).abs() > SAME)
        {
            *text = sketch.units().literal(w.kind, w.value);
        }
    }
    own
}

/// Whether nothing in `block` is the user's: its types are those of the library's `own`, with
/// their values. (It is drawn as the library's, see [`as_in_library`].)
fn untouched(block: &Block, own: &Block) -> bool {
    let (Some(a), Some(b)) = (&block.sketch, &own.sketch) else {
        return false;
    };
    !block.profile
        && block.limits.is_empty()
        && block.types().len() == own.types().len()
        && own.types().into_iter().all(|(_, ty)| {
            block.type_named(&ty.name).is_some_and(|t| {
                changes_to(a, &block.sets[&t].values, &worked(b, &ty.values)).is_empty()
            })
        })
}

impl Editor {
    /// The picked copies as dining tables that take end chairs, if that is what they all are.
    fn picked_tables(&self) -> Option<Vec<Table>> {
        let tables: Option<Vec<Table>> = self
            .selected_instances
            .iter()
            .map(|copy| {
                let placed = *self.doc.instance(*copy)?;
                let name = &self.doc.block(placed.block)?.name;
                library::end_chairs().iter().find_map(|of| {
                    let k = of.iter().position(|b| b.name == *name)?;
                    Some(Table {
                        copy: *copy,
                        placed,
                        of,
                        chairs: [k & 1 != 0, k & 2 != 0],
                    })
                })
            })
            .collect();
        tables.filter(|t| !t.is_empty())
    }

    /// The directions of the ends of `tables`' first, left before right or top before bottom.
    fn end_directions(tables: &[Table]) -> [DVec2; 2] {
        let dirs = directions(&tables[0].placed);
        if matches!(Side::towards(dirs[0]), Side::Left | Side::Top) {
            dirs
        } else {
            [dirs[1], dirs[0]]
        }
    }

    /// Whether the picked dining tables have chairs at their ends (none picked, or something
    /// else is too: `None`).
    pub fn end_chairs(&self) -> Option<EndChairs> {
        let tables = self.picked_tables()?;
        let dirs = Self::end_directions(&tables);
        let ends = [0, 1].map(|slot| {
            let has = |t: &Table| t.chairs[t.end(dirs, slot)];
            let on = has(&tables[0]);
            TableEnd {
                side: Side::towards(dirs[slot]),
                on,
                mixed: tables.iter().any(|t| has(t) != on),
            }
        });
        let edited = tables.iter().any(|t| {
            let own = &t.of[library::end_index(t.chairs)];
            self.doc
                .block(t.placed.block)
                .is_none_or(|b| !as_in_library(b, own))
        });
        Some(EndChairs { ends, edited })
    }

    /// Give the picked dining tables a chair at end `slot` of [`end_chairs`](Self::end_chairs),
    /// or take it away. Each stays where it is, of its type and with its own values, and
    /// dimensions on what both tables have stay. One undo step; refused, with nothing changed,
    /// when a table can't be drawn so.
    pub fn set_end_chair(&mut self, slot: usize, on: bool) -> Result<(), EditError> {
        let gone = || EditError::Invalid("pick dining tables".into());
        let tables = self.picked_tables().ok_or_else(gone)?;
        if self.end_chairs().is_none_or(|e| e.edited) {
            return Err(EditError::Invalid(
                "the table's block has been edited".into(),
            ));
        }
        let dirs = Self::end_directions(&tables);
        // The blocks the copies go to, by name: the drawing's own, or the library's.
        let mut targets: BTreeMap<&str, (Option<BlockId>, Block)> = BTreeMap::new();
        let mut changed: Vec<(&Table, &str, u32)> = Vec::new();
        for t in &tables {
            let mut chairs = t.chairs;
            chairs[t.end(dirs, slot)] = on;
            if chairs == t.chairs {
                continue;
            }
            let source = self.doc.block(t.placed.block).ok_or_else(gone)?;
            let own = &t.of[library::end_index(chairs)];
            let (_, target) = targets.entry(&own.name).or_insert_with(|| {
                match self.doc.block_named(&own.name) {
                    Some(id) => (Some(id), self.doc.block(id).cloned().unwrap_or_default()),
                    None => {
                        let mut b = library::par::localized(own, self.doc.units());
                        b.profile = source.profile;
                        b.category = source.category;
                        b.height = source.height;
                        // (The library numbers a table's values alike in all its blocks.)
                        b.limits = source.limits.clone();
                        (None, b)
                    }
                }
            });
            let set = self.set_alike(source, t.placed.set, target)?;
            changed.push((t, &own.name, set));
        }
        if changed.is_empty() {
            return Ok(());
        }
        let left: BTreeMap<BlockId, &Block> = changed
            .iter()
            .map(|(t, ..)| (t.placed.block, &t.of[library::end_index(t.chairs)]))
            .collect();
        self.doc.begin();
        let ids: BTreeMap<&str, BlockId> = targets
            .into_iter()
            .map(|(name, (id, block))| {
                let id = match id {
                    Some(id) => {
                        self.doc.set_block(id, block);
                        id
                    }
                    None => self.doc.add_block(block),
                };
                (name, id)
            })
            .collect();
        for (t, name, set) in &changed {
            let _ = self.doc.set_instance(
                t.copy,
                Instance {
                    block: ids[name],
                    set: *set,
                    ..t.placed
                },
            );
        }
        // The blocks they were of: less the values no copy shows now, and gone when no copy
        // is left and nothing in them is the user's (ticking would leave one for each way
        // tried).
        for (id, own) in left {
            let shown: BTreeSet<u32> = self
                .doc
                .instances()
                .filter(|(_, i)| i.block == id)
                .map(|(_, i)| i.set)
                .chain(self.doc.sets_swept(id))
                .collect();
            let Some(mut block) = self.doc.block(id).cloned() else {
                continue;
            };
            block.sets.retain(|k, s| s.is_type() || shown.contains(k));
            let symbols = self.doc.block_symbols(id);
            if shown.is_empty() && symbols == 0 && untouched(&block, own) {
                self.doc.remove_block(id);
                if self.place_block == Some(id) {
                    self.place_block = None;
                }
            } else {
                self.doc.set_block(id, block);
            }
        }
        self.commit(if on {
            "Add end chair"
        } else {
            "Remove end chair"
        });
        Ok(())
    }

    /// The set of `target` that shows what `set` of `source` does, both blocks having values
    /// of the same names: the type of the same name (brought along when `target` has none),
    /// and what the copy is drawn with that the type doesn't say as its own values.
    fn set_alike(&self, source: &Block, set: u32, target: &mut Block) -> Result<u32, EditError> {
        let plain = || EditError::Invalid(format!("{} has no values here", target.name));
        let from = source.sketch.as_ref().ok_or_else(plain)?;
        let sketch = target.sketch.clone().ok_or_else(plain)?;
        let base = match source.type_of(set) {
            None => None,
            Some(ty) => {
                let name = &source.sets[&ty].name;
                Some(match target.type_named(name) {
                    Some(there) => there,
                    None => {
                        let mut all = plain_variables(&sketch);
                        let wanted = worked(from, &source.sets[&ty].values);
                        let differ = changes_to(&sketch, &all, &wanted);
                        all.extend(differ);
                        new_type(target, &sketch, name, all)?
                    }
                })
            }
        };
        let under = base.map_or_else(BTreeMap::new, |b| target.sets[&b].values.clone());
        let own = changes_to(&sketch, &under, &worked(from, &source.values_of(set)));
        self.set_for(target, &sketch, base, own)
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{BlockRef, BlockSpot, Constraint};

    use super::*;
    use crate::library::{INCH, entry};

    fn placed(name: &str, angle: f64, mirror: bool) -> (Editor, InstanceId) {
        let mut ed = Editor::new(Document::new());
        ed.place_library(entry(name).expect(name), DVec2::ZERO, angle, mirror);
        let copy = ed.doc.instances().next().map(|(id, _)| id).unwrap();
        ed.selected_instances = [copy].into();
        (ed, copy)
    }

    const SIX: &str = "Dining Table – 6 Seats 72\" × 30\"";

    fn block_name(ed: &Editor, copy: InstanceId) -> String {
        let i = ed.doc.instance(copy).unwrap();
        ed.doc.block(i.block).unwrap().name.clone()
    }

    fn value(ed: &Editor, name: &str) -> f64 {
        let v = ed.copy_values().into_iter().find(|v| v.name == name);
        v.and_then(|v| v.value).expect(name) / INCH
    }

    fn set_value(ed: &mut Editor, name: &str, text: &str) {
        let v = ed.copy_values().into_iter().find(|v| v.name == name);
        ed.set_copy_value(v.expect(name).variable, text).unwrap();
    }

    /// The copy's left, bottom, right and top in inches.
    fn sides(ed: &Editor, copy: InstanceId) -> [f64; 4] {
        let b = ed.instance_bounds(copy);
        [b.min.x, b.min.y, b.max.x, b.max.y].map(|v| (v / INCH * 1e4).round() / 1e4)
    }

    /// Every block is sound: fully defined, its types drawn as its sketch solves to them,
    /// and its curves numbered as in the block with both chairs.
    #[test]
    fn every_arrangement_is_a_sound_block() {
        assert_eq!(library::end_chairs().len(), 4);
        for of in library::end_chairs() {
            let library_own = library::all().iter().find(|e| e.block.name == of[0].name);
            assert_eq!(library_own.expect("in the library").block, of[0]);
            let both = &of[3];
            for b in of {
                let name = &b.name;
                let sketch = b.sketch.as_ref().unwrap();
                let report = drift_solver::analyze(sketch);
                assert!(report.converged && report.conflicts.is_empty(), "{name}");
                assert_eq!(report.dof, Some(0), "{name}");
                assert!(report.redundant.is_empty(), "{name}");
                for ty in b.sets.values() {
                    let solved = draw_with(sketch, &ty.values).unwrap();
                    assert_eq!(solved.len(), ty.items.len(), "{name}");
                    for (a, b) in solved.iter().zip(&ty.items) {
                        let (a, b) = (a.shape.bounds(), b.shape.bounds());
                        assert!(a.min.distance(b.min) < 1e-6, "{name}");
                        assert!(a.max.distance(b.max) < 1e-6, "{name}");
                    }
                }
                for (k, item) in b.items.iter().enumerate() {
                    let there = both.curve_index(b.curve_id(k)).unwrap();
                    assert_eq!(item, &both.items[there], "{name}: curve {k}");
                }
            }
        }
    }

    #[test]
    fn either_end_or_both_can_have_a_chair() {
        let (mut ed, copy) = placed(SIX, 0.0, false);
        let e = ed.end_chairs().expect("a table");
        assert_eq!(e.ends.map(|x| x.side), [Side::Left, Side::Right]);
        assert_eq!(e.ends.map(|x| x.on), [false, false]);
        assert!(!e.edited);
        // (36 to the table's end, and the chair's 22.)
        assert_eq!(sides(&ed, copy), [-36.0, -37.0, 36.0, 37.0]);
        ed.set_end_chair(0, true).unwrap();
        assert_eq!(sides(&ed, copy), [-58.0, -37.0, 36.0, 37.0]);
        ed.set_end_chair(1, true).unwrap();
        assert_eq!(sides(&ed, copy), [-58.0, -37.0, 58.0, 37.0]);
        assert_eq!(block_name(&ed, copy), "Dining Table – 6 Top, Both Ends");
        ed.set_end_chair(0, false).unwrap();
        assert_eq!(sides(&ed, copy), [-36.0, -37.0, 58.0, 37.0]);
        assert_eq!(ed.end_chairs().unwrap().ends.map(|x| x.on), [false, true]);
        // Still a 72 × 30, and the ways tried leave no blocks behind.
        assert_eq!(ed.copy_type().unwrap().name, "72\" × 30\"");
        assert!(!ed.copy_type().unwrap().own);
        assert_eq!(ed.doc.blocks().count(), 1);
        // Each tick is one undo step.
        assert_eq!(ed.history.undo_label(), Some("Remove end chair"));
        ed.undo();
        assert_eq!(sides(&ed, copy), [-58.0, -37.0, 58.0, 37.0]);
        ed.undo();
        ed.undo();
        assert_eq!(block_name(&ed, copy), "Dining Table – 6 Top");
        assert_eq!(sides(&ed, copy), [-36.0, -37.0, 36.0, 37.0]);
    }

    #[test]
    fn the_copys_values_and_types_come_along() {
        let (mut ed, copy) = placed(SIX, 0.0, false);
        set_value(&mut ed, "Width", "84 in");
        set_value(&mut ed, "Overhang", "Depth/10");
        ed.set_end_chair(1, true).unwrap();
        assert!((value(&ed, "Width") - 84.0).abs() < 1e-6);
        assert!((value(&ed, "Overhang") - 3.0).abs() < 1e-6);
        let t = ed.copy_type().unwrap();
        assert!(t.own && t.name == "72\" × 30\"");
        // (The end chair is tucked as the others are.)
        assert_eq!(sides(&ed, copy), [-42.0, -34.0, 61.0, 34.0]);
        // A type of the user's goes too, and its block, which holds it, stays.
        ed.set_end_chair(1, false).unwrap();
        ed.save_copy_as_type("Banquet").unwrap();
        ed.set_end_chair(0, true).unwrap();
        let t = ed.copy_type().unwrap();
        assert!(!t.own && t.name == "Banquet");
        assert!((value(&ed, "Width") - 84.0).abs() < 1e-6);
        assert_eq!(ed.doc.blocks().count(), 2);
    }

    #[test]
    fn ends_are_named_as_they_stand() {
        for (angle, mirror, sides_named, chair) in [
            (180.0, false, [Side::Left, Side::Right], [-58.0, 36.0]),
            (0.0, true, [Side::Left, Side::Right], [-58.0, 36.0]),
        ] {
            let (mut ed, copy) = placed(SIX, angle, mirror);
            assert_eq!(ed.end_chairs().unwrap().ends.map(|x| x.side), sides_named);
            ed.set_end_chair(0, true).unwrap();
            let s = sides(&ed, copy);
            assert_eq!([s[0], s[2]], chair, "{angle} {mirror}");
            assert_eq!(ed.end_chairs().unwrap().ends.map(|x| x.on), [true, false]);
        }
        for angle in [90.0, 270.0] {
            let (mut ed, copy) = placed(SIX, angle, false);
            let ends = ed.end_chairs().unwrap().ends;
            assert_eq!(ends.map(|x| x.side), [Side::Top, Side::Bottom]);
            ed.set_end_chair(0, true).unwrap();
            assert_eq!(sides(&ed, copy), [-37.0, -36.0, 37.0, 58.0], "{angle}");
        }
    }

    /// Several tables at once, of other sizes and turned about: each gets its chair on the
    /// same side.
    #[test]
    fn several_tables_are_ticked_together() {
        let (mut ed, six) = placed(SIX, 0.0, false);
        let four = entry("Dining Table – 4 Seats 48\" × 30\"").unwrap();
        ed.place_library(four, DVec2::new(0.0, 5000.0), 180.0, false);
        let other = ed.doc.instances().map(|(id, _)| id).max().unwrap();
        ed.selected_instances = [six].into();
        ed.set_end_chair(0, true).unwrap();
        ed.selected_instances = [six, other].into();
        let ends = ed.end_chairs().unwrap().ends;
        assert_eq!(ends.map(|x| x.mixed), [true, false]);
        ed.set_end_chair(0, true).unwrap();
        assert_eq!(ed.end_chairs().unwrap().ends.map(|x| x.mixed), [false; 2]);
        assert_eq!(sides(&ed, six)[0], -58.0);
        assert_eq!(sides(&ed, other)[0], -46.0);
        assert_eq!(sides(&ed, other)[2], 24.0);
    }

    /// A dimension on the right chair stays on it when the left one comes and goes, and goes
    /// when its chair does.
    #[test]
    fn dimensions_stay_on_their_curves() {
        let (mut ed, copy) = placed(SIX, 0.0, false);
        ed.set_end_chair(1, true).unwrap();
        let block = ed.doc.instance(copy).unwrap().block;
        let b = ed.doc.block(block).unwrap();
        let k = (0..b.items.len())
            .rev()
            .find(|k| matches!(b.items[*k].shape, Shape::Line { .. }))
            .unwrap();
        let curve = b.curve_id(k);
        ed.doc.begin();
        let [a, z] = [BlockSpot::Start, BlockSpot::End].map(|spot| {
            let of = BlockRef { copy, curve, spot };
            ed.doc.block_ref(of).unwrap()
        });
        let value = ed.doc.point(a).unwrap().distance(ed.doc.point(z).unwrap());
        let dim = ed
            .doc
            .add_constraint(Constraint::Distance { a, b: z, value })
            .unwrap();
        ed.doc.set_driven(dim, true).unwrap();
        ed.commit("Dimension");
        let at = ed.doc.point(a).unwrap();
        assert!(at.x > 36.0 * INCH);
        ed.set_end_chair(0, true).unwrap();
        assert!(ed.doc.point(a).unwrap().distance(at) < 1e-6);
        ed.set_end_chair(0, false).unwrap();
        assert!(ed.doc.point(a).unwrap().distance(at) < 1e-6);
        assert!(ed.doc.constraints().any(|(id, _)| id == dim));
        ed.set_end_chair(1, false).unwrap();
        assert!(!ed.doc.constraints().any(|(id, _)| id == dim));
    }

    #[test]
    fn only_tables_as_the_library_draws_them() {
        // Not a table with chairs along its sides only.
        for name in ["Bed – Queen", "Dining Table – 4 Seats 36\" × 36\""] {
            assert!(placed(name, 0.0, false).0.end_chairs().is_none(), "{name}");
        }
        // Not one whose block was changed; opening and finishing an edit changes nothing.
        let (mut ed, copy) = placed(SIX, 0.0, false);
        ed.edit_block(copy);
        ed.finish_block_edit();
        ed.selected_instances = [copy].into();
        assert!(!ed.end_chairs().unwrap().edited);
        let id = ed.doc.instance(copy).unwrap().block;
        let mut b = ed.doc.block(id).cloned().unwrap();
        b.items[0].style = drift_core::LineKind::Construction;
        ed.doc.set_block(id, b);
        assert!(ed.end_chairs().unwrap().edited);
        assert!(ed.set_end_chair(0, true).is_err());
    }

    /// A drawing saved and opened again takes the ticks as it did.
    #[test]
    fn a_saved_table_can_be_ticked() {
        let (mut ed, copy) = placed(SIX, 0.0, false);
        set_value(&mut ed, "Overhang", "4 in");
        ed.set_end_chair(0, true).unwrap();
        let text = drift_io::save(&ed.doc, &Default::default());
        let mut ed = Editor::new(drift_io::load(&text).unwrap().0);
        ed.selected_instances = [copy].into();
        let e = ed.end_chairs().unwrap();
        assert_eq!((e.edited, e.ends.map(|x| x.on)), (false, [true, false]));
        ed.set_end_chair(1, true).unwrap();
        assert_eq!(sides(&ed, copy), [-54.0, -33.0, 54.0, 33.0]);
        assert_eq!(ed.doc.blocks().count(), 1);
    }
}
