//! Parametric blocks (#607): a block that keeps how it was drawn (its sketch, with relations,
//! dimensions and variables) and can be drawn with other values of its variables.
//!
//! The sketch is never solved with the drawing. A set of values is solved on a copy of the
//! sketch, always from the sketch as it was drawn (so what a set looks like doesn't depend on
//! what was tried before it), in a few steps from the drawn values to the asked ones (so a
//! big change keeps to the same solution a drag there would), and the curves it gives are
//! kept in the block: a copy showing them is as rigid to the drawing as any other.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::blocks::AS_DRAWN;
use drift_core::{
    Block, BlockId, BlockItem, DVec2, Document, EntityId, Fill, FillKind, Instance, InstanceId,
    Kind, LayerId, Shape, ValueSet, Variable, VariableId, params,
};

use crate::editor::{EditError, Editor};

/// Steps from a sketch's drawn values to a set's.
const STEPS: usize = 6;

/// The variables an edit of a block in place has in the drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EditVariables {
    /// The drawing's variables that are the block's, and which of its sketch's each is.
    pub of: BTreeMap<VariableId, VariableId>,
    /// The drawing's variables from before the edit began: they stay when it finishes.
    pub existed: BTreeSet<VariableId>,
    /// The block's variables that came in under another name, by their id in the sketch,
    /// with the name they have in the block: the drawing had a variable of that name with a
    /// value of its own. They get their names back when the edit is finished.
    pub renamed: BTreeMap<VariableId, String>,
}

/// A variable of a parametric block, as the picked copies have it.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyValue {
    pub variable: VariableId,
    pub name: String,
    pub kind: Kind,
    /// Its expression for the picked copies (the first one's, when they differ).
    pub expr: String,
    /// Its value, for showing: `None` when it can't be worked out.
    pub value: Option<f64>,
    /// Set on a copy: not the block's own.
    pub own: bool,
    /// The picked copies don't all have the same.
    pub mixed: bool,
}

/// Whether an entity is a reference point: a construction point, which a sketch's dimensions
/// measure from (a library block's base point, #610). It is part of the sketch, edited with
/// it, and not one of the block's curves: copies don't show it. (Drawn points are never
/// construction: only a block's sketch has these.)
pub(crate) fn is_reference(doc: &Document, id: EntityId) -> bool {
    doc.get(id)
        .is_some_and(|e| e.kind.is_point() && e.style == drift_core::LineKind::Construction)
}

/// A sketch's reference points no curve stands on (see [`is_reference`]).
pub(crate) fn sketch_references(doc: &Document) -> Vec<EntityId> {
    let referenced = doc.defining_points(
        doc.iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id),
    );
    doc.iter()
        .map(|(id, _)| id)
        .filter(|id| !referenced.contains(id) && is_reference(doc, *id))
        .collect()
}

/// The types of the picked copies' block, and which of them the copies show.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyTypes {
    /// The block's types (its named sets), in order.
    pub types: Vec<(u32, String)>,
    /// The type every picked copy shows; None when they show values of their own that no
    /// type has, or differ.
    pub current: Option<u32>,
    /// The picked copies don't all show the same.
    pub mixed: bool,
    /// The block as drawn is none of its types: it is listed beside them.
    pub as_drawn: bool,
    /// Every picked copy shows the block as drawn.
    pub shows_as_drawn: bool,
}

/// What a sketch draws a block with: each curve, and each point no curve stands on (but for
/// reference points, see [`is_reference`]), in entity order.
pub(crate) fn sketch_entities(doc: &Document) -> Vec<EntityId> {
    let referenced = doc.defining_points(
        doc.iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id),
    );
    doc.iter()
        .map(|(id, _)| id)
        .filter(|id| !referenced.contains(id) && !is_reference(doc, *id))
        .collect()
}

/// A sketch's curves as a block's (see [`sketch_entities`]).
pub fn sketch_items(doc: &Document) -> Vec<BlockItem> {
    sketch_entities(doc)
        .into_iter()
        .filter_map(|id| {
            let e = doc.get(id)?;
            Some(BlockItem {
                shape: doc.shape(id)?,
                style: e.style,
                appearance: e.appearance,
            })
        })
        .collect()
}

/// A block's sketch drawn with `values` for some of its variables: its curves, one for one
/// with [`sketch_items`] of the sketch. Fails when the values can't be worked out, the
/// sketch can't take them, or taking them collapses a curve or turns the shape inside out.
pub fn draw_with(
    sketch: &Document,
    values: &BTreeMap<VariableId, String>,
) -> Result<Vec<BlockItem>, EditError> {
    let invalid = |e: drift_core::DocumentError| EditError::Invalid(e.to_string());
    let mut ed = Editor::bare(sketch.sketch_copy(), Default::default());
    // Where each value starts and ends, as numbers, for the steps between.
    let numbers = |doc: &Document| -> Result<BTreeMap<VariableId, f64>, EditError> {
        let eval = params::evaluate(doc);
        if let Some(e) = eval.first_error(doc) {
            return Err(EditError::Invalid(e));
        }
        Ok(values
            .keys()
            .filter_map(|v| Some((*v, eval.value(doc, *v)?.ok()?)))
            .collect())
    };
    let from = numbers(&ed.doc)?;
    let mut asked = ed.doc.clone();
    for (v, e) in values {
        asked.set_variable_expr(*v, e).map_err(invalid)?;
    }
    let to = numbers(&asked)?;
    let orientation = drift_solver::Orientation::of(&ed.doc, None);
    let degenerate_before = drift_solver::degenerate_entities(&ed.doc);
    ed.doc.begin();
    for step in 1..STEPS {
        let t = step as f64 / STEPS as f64;
        for (v, a) in &from {
            let (Some(b), Some(kind)) = (to.get(v), ed.doc.variable(*v).map(|x| x.kind)) else {
                continue;
            };
            let literal = ed.doc.units().literal(kind, a + (b - a) * t);
            let _ = ed.doc.set_variable_expr(*v, &literal);
        }
        // (A step that doesn't land is passed over: only the last one is judged.)
        if ed.apply_parameters().is_ok() {
            ed.solve_commit();
        }
    }
    for (v, e) in values {
        ed.doc.set_variable_expr(*v, e).map_err(invalid)?;
    }
    ed.apply_parameters()?;
    let report = ed.solve_commit();
    if !report.converged || ed.new_conflicts(&report) {
        return Err(EditError::Conflict);
    }
    if drift_solver::degenerate_entities(&ed.doc)
        .iter()
        .any(|id| !degenerate_before.contains(id))
    {
        return Err(EditError::Degenerate);
    }
    if orientation.turned(&ed.doc) {
        return Err(EditError::Invalid("the shape would turn inside out".into()));
    }
    Ok(sketch_items(&ed.doc))
}

/// A block's `fills`, found among `from`, for the same block drawn as `to` (curve for
/// curve): each fills the area the same curves outline, wherever that now is.
pub fn carry_fills(from: &[BlockItem], fills: &[Fill], to: &[BlockItem]) -> Vec<Fill> {
    if fills.is_empty() || from.len() != to.len() {
        return fills.to_vec();
    }
    let regions_of = |items: &[BlockItem]| {
        let shapes: Vec<Shape> = items.iter().map(|i| i.shape).collect();
        drift_geom::regions::regions(&shapes)
    };
    let outline = |r: &drift_geom::regions::Region| {
        let mut curves = r.outer.curves();
        curves.sort_unstable();
        curves.dedup();
        curves
    };
    let (before, after) = (regions_of(from), regions_of(to));
    fills
        .iter()
        .map(|f| {
            let mut f = f.clone();
            let Some(was) = drift_geom::regions::region_at(&before, f.seed) else {
                return f;
            };
            let want = outline(was);
            if let Some(now) = after.iter().find(|r| outline(r) == want) {
                let seed = crate::editor::interior_point(now, f.seed);
                // (A hatch keeps its place in the area it fills.)
                if let FillKind::Hatch(h) = &mut f.kind {
                    h.origin += now.centroid - was.centroid;
                }
                f.seed = seed;
            }
            f
        })
        .collect()
}

/// A block's sets drawn again from its sketch as it now is (`items` and `fills`: the block
/// as drawn). A set whose values the sketch can't take keeps its last curves, marked
/// failed; a value of a variable that is gone, or that is now the block's own, is dropped.
pub(crate) fn rebake_sets(
    old: &BTreeMap<u32, ValueSet>,
    sketch: &Document,
    items: &[BlockItem],
    fills: &[Fill],
) -> BTreeMap<u32, ValueSet> {
    old.iter()
        .map(|(id, set)| {
            let values: BTreeMap<VariableId, String> = set
                .values
                .iter()
                .filter(|(v, e)| sketch.variable(**v).is_some_and(|var| var.expr != **e))
                .map(|(v, e)| (*v, e.clone()))
                .collect();
            let set = if values.is_empty() {
                ValueSet {
                    name: set.name.clone(),
                    values,
                    items: items.to_vec(),
                    fills: fills.to_vec(),
                    failed: false,
                }
            } else {
                match draw_with(sketch, &values) {
                    Ok(drawn) => ValueSet {
                        name: set.name.clone(),
                        fills: carry_fills(items, fills, &drawn),
                        items: drawn,
                        values,
                        failed: false,
                    },
                    Err(_) => ValueSet {
                        values,
                        failed: true,
                        ..set.clone()
                    },
                }
            };
            (*id, set)
        })
        .collect()
}

/// A sketch moved by `by` (a block's base point moved): the same curves, relations,
/// dimensions and variables (by the same ids), `by` further on.
pub(crate) fn shifted_sketch(sketch: &Document, by: DVec2) -> Document {
    let mut out = Document::new();
    out.set_units(sketch.units());
    for (id, v) in sketch.variables() {
        let _ = out.insert_variable(id, v.clone());
    }
    let all: BTreeSet<EntityId> = sketch.iter().map(|(id, _)| id).collect();
    out.transplant(sketch, &all, by, LayerId::DEFAULT);
    out
}

/// Move everything a block holds by `by` in its own coordinates (its base point moved the
/// other way): its sketch and its sets with it. (Its own curves and fills are the caller's.)
pub(crate) fn shift_parametric(block: &mut Block, by: DVec2) {
    let shift = Instance::new(BlockId(0), by);
    for set in block.sets.values_mut() {
        for item in &mut set.items {
            item.shape = shift.apply_shape(&item.shape);
        }
        for fill in &mut set.fills {
            let layer = fill.layer;
            *fill = shift.apply_fill(fill);
            fill.layer = layer;
        }
    }
    if let Some(sketch) = &block.sketch {
        block.sketch = Some(shifted_sketch(sketch, by).into());
    }
}

impl Editor {
    /// The parametric block every picked copy is a copy of (and nothing else is picked).
    pub fn picked_parametric_block(&self) -> Option<BlockId> {
        let mut copies = self
            .selected_instances
            .iter()
            .filter_map(|id| self.doc.instance(*id));
        let block = copies.next()?.block;
        (copies.all(|i| i.block == block)
            && self.selected_instances.len()
                == self
                    .selected_instances
                    .iter()
                    .filter(|id| self.doc.instance(**id).is_some())
                    .count()
            && self.doc.block(block)?.is_parametric())
        .then_some(block)
    }

    /// The variables of the picked copies' block, with the values those copies have.
    pub fn copy_values(&self) -> Vec<CopyValue> {
        let Some(block) = self
            .picked_parametric_block()
            .and_then(|b| self.doc.block(b))
        else {
            return Vec::new();
        };
        let Some(sketch) = &block.sketch else {
            return Vec::new();
        };
        let sets: Vec<u32> = self
            .selected_instances
            .iter()
            .filter_map(|id| self.doc.instance(*id))
            .map(|i| i.set)
            .collect();
        let own = |set: u32, v: VariableId| block.sets.get(&set).and_then(|s| s.values.get(&v));
        // The first copy's values, worked out with the sketch's other variables.
        let mut shown = sketch.sketch_copy();
        if let Some(set) = sets.first().and_then(|s| block.sets.get(s)) {
            for (v, e) in &set.values {
                let _ = shown.set_variable_expr(*v, e);
            }
        }
        let eval = params::evaluate(&shown);
        sketch
            .variables()
            .map(|(id, v)| {
                let first = sets.first().and_then(|s| own(*s, id));
                CopyValue {
                    variable: id,
                    name: v.name.clone(),
                    kind: v.kind,
                    expr: first.cloned().unwrap_or_else(|| v.expr.clone()),
                    value: eval.value(&shown, id).and_then(Result::ok),
                    own: first.is_some(),
                    mixed: sets.iter().any(|s| own(*s, id) != first),
                }
            })
            .collect()
    }

    /// The types of the picked copies' block (see [`CopyTypes`]); None when it has none.
    pub fn copy_types(&self) -> Option<CopyTypes> {
        let block = self.doc.block(self.picked_parametric_block()?)?;
        let types: Vec<(u32, String)> = block.types().map(|(id, s)| (id, s.name.clone())).collect();
        if types.is_empty() {
            return None;
        }
        let sets: Vec<u32> = self
            .selected_instances
            .iter()
            .filter_map(|id| self.doc.instance(*id))
            .map(|i| i.set)
            .collect();
        let mut shown = sets.iter().map(|set| (*set, block.type_of(*set)));
        let (first_set, first) = shown.next()?;
        // (Copies with values of their own are the same only when they show the same set.)
        let mixed = shown.any(|(set, of)| of != first || (of.is_none() && set != first_set));
        Some(CopyTypes {
            types,
            current: first.filter(|_| !mixed),
            mixed,
            as_drawn: block.type_of(AS_DRAWN).is_none(),
            shows_as_drawn: sets.iter().all(|set| *set == AS_DRAWN),
        })
    }

    /// The picked copies of a parametric block show one of its types (`set`: a named set,
    /// or [`AS_DRAWN`]), in place of whatever values they had. One undo step.
    pub fn set_copy_type(&mut self, set: u32) -> Result<(), EditError> {
        let gone = || EditError::Invalid("pick copies of one parametric block".into());
        let id = self.picked_parametric_block().ok_or_else(gone)?;
        let block = self.doc.block(id).cloned().ok_or_else(gone)?;
        if set != AS_DRAWN && !block.sets.get(&set).is_some_and(|s| !s.name.is_empty()) {
            return Err(EditError::Invalid("the block has no such type".into()));
        }
        let changed: Vec<(InstanceId, Instance)> = self
            .selected_instances
            .iter()
            .filter_map(|c| Some((*c, *self.doc.instance(*c)?)))
            .filter(|(_, i)| i.set != set)
            .map(|(c, i)| (c, Instance { set, ..i }))
            .collect();
        if !changed.is_empty() {
            self.write_copy_sets(id, block, changed, "Change type");
        }
        Ok(())
    }

    /// Whether any picked copy shows values its block's sketch could no longer take when it
    /// was last edited.
    pub fn copy_values_failed(&self) -> bool {
        self.selected_instances
            .iter()
            .filter_map(|id| self.doc.instance(*id))
            .any(|i| {
                self.doc
                    .block(i.block)
                    .and_then(|b| b.sets.get(&i.set))
                    .is_some_and(|s| s.failed)
            })
    }

    /// Give the picked copies of a parametric block their own value of one of its variables
    /// (typed text: a value or an expression of the block's other variables), or the
    /// block's own again when `text` is what the block has. One undo step; refused, with
    /// nothing changed, when the block can't be drawn with it.
    pub fn set_copy_value(&mut self, variable: VariableId, text: &str) -> Result<(), EditError> {
        let gone = || EditError::Invalid("pick copies of one parametric block".into());
        let id = self.picked_parametric_block().ok_or_else(gone)?;
        let mut block = self.doc.block(id).cloned().ok_or_else(gone)?;
        let sketch = block.sketch.clone().ok_or_else(gone)?;
        let var = sketch
            .variable(variable)
            .cloned()
            .ok_or_else(|| EditError::Invalid(format!("{variable} no longer exists")))?;
        let text = text.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        let evaluated = params::evaluate_text(&sketch, &params::evaluate(&sketch), text, var.kind)
            .map_err(|e| EditError::Invalid(e.0))?;
        if evaluated.references.contains(&var.name) {
            return Err(EditError::Invalid(format!(
                "`{}` can't use itself",
                var.name
            )));
        }
        let copies: Vec<(InstanceId, Instance)> = self
            .selected_instances
            .iter()
            .filter_map(|c| Some((*c, *self.doc.instance(*c)?)))
            .collect();
        let mut changed = Vec::new();
        for (copy, i) in copies {
            let mut values = block
                .sets
                .get(&i.set)
                .map(|s| s.values.clone())
                .unwrap_or_default();
            if evaluated.text == var.expr {
                values.remove(&variable);
            } else {
                values.insert(variable, evaluated.text.clone());
            }
            let set = self.set_for(&mut block, &sketch, values)?;
            changed.push((copy, Instance { set, ..i }));
        }
        self.write_copy_sets(id, block, changed, &format!("Change {}", var.name));
        Ok(())
    }

    /// The picked copies show their block as drawn again (one undo step).
    pub fn reset_copy_values(&mut self) {
        let Some(id) = self.picked_parametric_block() else {
            return;
        };
        let Some(block) = self.doc.block(id).cloned() else {
            return;
        };
        let changed: Vec<(InstanceId, Instance)> = self
            .selected_instances
            .iter()
            .filter_map(|c| Some((*c, *self.doc.instance(*c)?)))
            .filter(|(_, i)| i.set != AS_DRAWN)
            .map(|(c, i)| (c, Instance { set: AS_DRAWN, ..i }))
            .collect();
        if !changed.is_empty() {
            self.write_copy_sets(id, block, changed, "Reset values");
        }
    }

    /// The set of `block` holding `values`: one it has, or one made now (drawn from the
    /// sketch); [`AS_DRAWN`] for no values.
    fn set_for(
        &self,
        block: &mut Block,
        sketch: &Document,
        values: BTreeMap<VariableId, String>,
    ) -> Result<u32, EditError> {
        if values.is_empty() {
            return Ok(AS_DRAWN);
        }
        if let Some(set) = block.set_with(&values)
            && !block.sets[&set].failed
        {
            return Ok(set);
        }
        let items = draw_with(sketch, &values)?;
        let fills = carry_fills(&block.items, &block.fills, &items);
        let set = block.set_with(&values).unwrap_or(block.free_set_id());
        let name = block
            .sets
            .get(&set)
            .map_or_else(String::new, |s| s.name.clone());
        block.sets.insert(
            set,
            ValueSet {
                name,
                values,
                items,
                fills,
                failed: false,
            },
        );
        Ok(set)
    }

    /// Write copies' new sets and their block, dropping the block's unnamed sets no copy
    /// shows any more.
    fn write_copy_sets(
        &mut self,
        id: BlockId,
        mut block: Block,
        changed: Vec<(InstanceId, Instance)>,
        label: &str,
    ) {
        let mut shown: BTreeSet<u32> = self
            .doc
            .instances()
            .filter(|(c, i)| i.block == id && !changed.iter().any(|(x, _)| x == c))
            .map(|(_, i)| i.set)
            .collect();
        shown.extend(changed.iter().map(|(_, i)| i.set));
        block
            .sets
            .retain(|set, s| !s.name.is_empty() || shown.contains(set));
        self.doc.begin();
        self.doc.set_block(id, block);
        for (copy, i) in changed {
            let _ = self.doc.set_instance(copy, i);
        }
        self.commit(label);
    }

    /// Put a parametric block's sketch into the drawing as ordinary geometry at `at`, on
    /// `layer`, with its relations, dimensions and variables (inside the caller's
    /// transaction): what editing the block in place works on. Returns what a group of it
    /// holds (see [`sketch_entities`]), one for one with the block's curves, its reference
    /// points (see [`sketch_references`]), and the variables it brought. A variable the drawing already has by name is the drawing's:
    /// when it has another value there, the block's comes in under a free name (said in
    /// a notice) and gets its name back when the edit is finished.
    pub(crate) fn add_sketch_geometry(
        &mut self,
        sketch: &Document,
        at: DVec2,
        layer: LayerId,
    ) -> (Vec<EntityId>, Vec<EntityId>, EditVariables) {
        let mut vars = EditVariables {
            of: BTreeMap::new(),
            existed: self.doc.variables().map(|(id, _)| id).collect(),
            renamed: BTreeMap::new(),
        };
        // A name the drawing has for something else (another value): the block's variable
        // comes in under a free name, so neither changes the other. Editing a block and
        // finishing with nothing done leaves it exactly as it was.
        let mut sketch = sketch.clone();
        let sketch = &mut sketch;
        let mut taken = Vec::new();
        let ids: Vec<VariableId> = sketch.variables().map(|(id, _)| id).collect();
        for sid in ids {
            let Some(v) = sketch.variable(sid).cloned() else {
                continue;
            };
            let clashes = self
                .doc
                .variable_named(&v.name)
                .and_then(|mine| self.doc.variable(mine))
                .is_some_and(|m| m.expr != v.expr || m.kind != v.kind);
            if !clashes {
                continue;
            }
            let free = (2..).map(|n| format!("{}_{n}", v.name)).find(|n| {
                self.doc.variable_named(n).is_none() && sketch.variable_named(n).is_none()
            });
            if let Some(free) = free
                && sketch.rename_variable(sid, &free).is_ok()
            {
                taken.push(format!("{} (the block's is {free} here)", v.name));
                vars.renamed.insert(sid, v.name);
            }
        }
        let sketch = &*sketch;
        for (sid, v) in sketch.variables() {
            match self.doc.variable_named(&v.name) {
                Some(mine) => {
                    vars.of.insert(mine, sid);
                }
                None => {
                    if let Ok(mine) = self.doc.add_variable(v.clone()) {
                        vars.of.insert(mine, sid);
                    }
                }
            }
        }
        if !taken.is_empty() {
            self.out.inform(format!(
                "The drawing has its own {}: the block keeps its own value, under that name \
                 while it is edited",
                taken.join(", ")
            ));
        }
        let all: BTreeSet<EntityId> = sketch.iter().map(|(id, _)| id).collect();
        let made = self.doc.transplant(sketch, &all, at, layer);
        let brought = |ids: Vec<EntityId>| -> Vec<EntityId> {
            ids.into_iter()
                .filter_map(|id| made.entities.get(&id).copied())
                .collect()
        };
        (
            brought(sketch_entities(sketch)),
            brought(sketch_references(sketch)),
            vars,
        )
    }

    /// The sketch of a block whose curves are `curves` of the drawing, drawn with its base
    /// point at `at`: those curves with the relations and dimensions among them and the
    /// variables their formulas use (by the ids `vars` knows them by in the block's sketch
    /// before). None when nothing relates them: the block is plain curves.
    pub(crate) fn sketch_of(
        &self,
        curves: &BTreeSet<EntityId>,
        at: DVec2,
        vars: Option<&EditVariables>,
    ) -> Option<(Document, BTreeSet<VariableId>)> {
        let mut scope: BTreeSet<EntityId> = curves.clone();
        scope.extend(self.doc.defining_points(curves.iter().copied()));
        let among: Vec<drift_core::ConstraintId> = self
            .doc
            .constraints()
            .filter(|(_, c)| c.entities().all(|e| scope.contains(&e)))
            .map(|(id, _)| id)
            .collect();
        if among.is_empty() {
            return None;
        }
        let used = self.doc.variables_used_by(among.iter().copied());
        let mut sketch = Document::new();
        sketch.set_units(self.doc.units());
        let known = |v: &VariableId| vars.and_then(|vars| vars.of.get(v)).copied();
        let variable = |v: &VariableId| -> Option<Variable> { self.doc.variable(*v).cloned() };
        // Those the sketch had keep their ids (a copy's values name them); the rest are new.
        for v in used.iter().filter(|v| known(v).is_some()) {
            if let (Some(id), Some(var)) = (known(v), variable(v)) {
                let _ = sketch.insert_variable(id, var);
            }
        }
        // (Never under an id the sketch had before, in use now or not: a copy's value for a
        // variable that is gone must not become a value for a new one.)
        let mut free = vars
            .and_then(|vars| vars.of.values().map(|v| v.0).max())
            .map_or(1, |top| top + 1);
        for v in used.iter().filter(|v| known(v).is_none()) {
            if let Some(var) = variable(v) {
                let _ = sketch.insert_variable(VariableId(free), var);
                free += 1;
            }
        }
        sketch.transplant(&self.doc, curves, -at, LayerId::DEFAULT);
        // A variable that came in under another name has its own again.
        for (id, name) in vars.into_iter().flat_map(|vars| &vars.renamed) {
            if sketch.variable(*id).is_some() {
                let _ = sketch.rename_variable(*id, name);
            }
        }
        Some((sketch, used))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{Constraint, Units};

    /// A rectangle `w` by `h` with its lower left corner fixed at the origin, as a sketch:
    /// the sketch, and its `w` and `h`.
    fn rectangle(w: f64, h: f64) -> (Document, VariableId, VariableId) {
        let mut doc = Document::new();
        doc.set_units(Units::default());
        let p = [
            doc.add_point(DVec2::new(0.0, 0.0)),
            doc.add_point(DVec2::new(w, 0.0)),
            doc.add_point(DVec2::new(w, h)),
            doc.add_point(DVec2::new(0.0, h)),
        ];
        let l: Vec<EntityId> = (0..4)
            .map(|k| doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
            .collect();
        for (k, line) in l.iter().enumerate() {
            let c = if k % 2 == 0 {
                Constraint::Horizontal { line: *line }
            } else {
                Constraint::Vertical { line: *line }
            };
            doc.add_constraint(c).unwrap();
        }
        doc.add_constraint(Constraint::Fix {
            point: p[0],
            at: DVec2::ZERO,
        })
        .unwrap();
        let wv = doc
            .add_variable(Variable {
                name: "w".into(),
                expr: format!("{w} mm"),
                kind: Kind::Length,
            })
            .unwrap();
        let hv = doc
            .add_variable(Variable {
                name: "h".into(),
                expr: format!("{h} mm"),
                kind: Kind::Length,
            })
            .unwrap();
        let dw = doc
            .add_constraint(Constraint::Distance {
                a: p[0],
                b: p[1],
                value: w,
            })
            .unwrap();
        doc.set_expression(dw, Some("w".into()));
        let dh = doc
            .add_constraint(Constraint::Distance {
                a: p[1],
                b: p[2],
                value: h,
            })
            .unwrap();
        doc.set_expression(dh, Some("h".into()));
        (doc, wv, hv)
    }

    fn extent(items: &[BlockItem]) -> DVec2 {
        let mut b = drift_core::Bounds::EMPTY;
        for i in items {
            let s = i.shape.bounds();
            b.include(s.min);
            b.include(s.max);
        }
        b.max - b.min
    }

    #[test]
    fn a_sketch_is_drawn_with_other_values_from_how_it_was_drawn() {
        let (sketch, w, h) = rectangle(600.0, 400.0);
        assert_eq!(sketch_items(&sketch).len(), 4);
        // A far jump lands the same way round, and the sketch itself is untouched.
        let wide = draw_with(&sketch, &[(w, "2400 mm".to_owned())].into()).unwrap();
        assert!((extent(&wide) - DVec2::new(2400.0, 400.0)).length() < 1e-6);
        assert!((extent(&sketch_items(&sketch)) - DVec2::new(600.0, 400.0)).length() < 1e-9);
        // An expression of the block's other variables.
        let square = draw_with(&sketch, &[(h, "w".to_owned())].into()).unwrap();
        assert!((extent(&square) - DVec2::new(600.0, 600.0)).length() < 1e-6);
        // Curve for curve with the sketch.
        for (a, b) in sketch_items(&sketch).iter().zip(&wide) {
            assert_eq!(
                std::mem::discriminant(&a.shape),
                std::mem::discriminant(&b.shape)
            );
        }
    }

    #[test]
    fn values_a_sketch_cant_take_are_refused() {
        let (sketch, w, _) = rectangle(600.0, 400.0);
        assert!(draw_with(&sketch, &[(w, "0 mm".to_owned())].into()).is_err());
        assert!(draw_with(&sketch, &[(w, "nonsense".to_owned())].into()).is_err());
        assert!(draw_with(&sketch, &[(w, "-50 mm".to_owned())].into()).is_err());
    }

    #[test]
    fn sets_are_drawn_again_when_the_sketch_changes() {
        let (sketch, w, h) = rectangle(600.0, 400.0);
        let items = sketch_items(&sketch);
        let old: BTreeMap<u32, ValueSet> = [
            (
                1,
                ValueSet {
                    values: [(w, "900 mm".to_owned())].into(),
                    ..Default::default()
                },
            ),
            // A value that is now the block's own goes: the set is the block as drawn.
            (
                2,
                ValueSet {
                    values: [(h, "400 mm".to_owned())].into(),
                    ..Default::default()
                },
            ),
            // One the sketch can't take keeps what it had, marked.
            (
                3,
                ValueSet {
                    values: [(w, "0 mm".to_owned())].into(),
                    items: items[..1].to_vec(),
                    ..Default::default()
                },
            ),
        ]
        .into();
        let sets = rebake_sets(&old, &sketch, &items, &[]);
        assert!((extent(&sets[&1].items) - DVec2::new(900.0, 400.0)).length() < 1e-6);
        assert!(sets[&2].values.is_empty() && sets[&2].items == items);
        assert!(sets[&3].failed && sets[&3].items.len() == 1);
    }

    #[test]
    fn a_shifted_sketch_keeps_its_variables_and_draws_the_same_shape() {
        let (sketch, w, _) = rectangle(600.0, 400.0);
        let moved = shifted_sketch(&sketch, DVec2::new(-300.0, -200.0));
        assert_eq!(moved.variable(w).unwrap().name, "w");
        let drawn = draw_with(&moved, &[(w, "1000 mm".to_owned())].into()).unwrap();
        assert!((extent(&drawn) - DVec2::new(1000.0, 400.0)).length() < 1e-6);
        // The fixed corner went with it.
        let mut b = drift_core::Bounds::EMPTY;
        for i in &drawn {
            b.include(i.shape.bounds().min);
        }
        assert!((b.min - DVec2::new(-300.0, -200.0)).length() < 1e-6);
    }
}
