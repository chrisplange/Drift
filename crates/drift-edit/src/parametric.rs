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
    Kind, LayerId, Shape, ShownWhen, ValueSet, Variable, VariableId, params,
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
    /// Which of the block's curves (by its lasting id) each entity the edit began with is,
    /// so what dimensions on copies measure stays what it is (#485).
    pub curves: BTreeMap<EntityId, u32>,
}

impl EditVariables {
    /// A condition of the block's sketch, as the drawing has it while the block is edited:
    /// naming the drawing's variable.
    pub(crate) fn here(&self, shown: Option<ShownWhen>) -> Option<ShownWhen> {
        let s = shown?;
        let (mine, _) = self.of.iter().find(|(_, sid)| **sid == s.variable)?;
        Some(ShownWhen {
            variable: *mine,
            ..s
        })
    }
}

/// The type the picked copies of a parametric block are of.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyType {
    /// The type ([`None`]: none, the block as drawn). The first copy's when they differ.
    pub id: Option<u32>,
    pub name: String,
    /// The picked copies aren't all of the same type.
    pub mixed: bool,
    /// A picked copy has values of its own on top of its type's.
    pub own: bool,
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
    /// Set on a copy: not its type's (or, with no type, the block's own).
    pub own: bool,
    /// The picked copies don't all have the same.
    pub mixed: bool,
    /// What the block lets it be.
    pub limits: drift_core::ValueLimits,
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
    sketch_items_over(doc, &BTreeSet::new())
}

/// [`sketch_items`], with the curves `under` drawn beneath the block's fills.
pub(crate) fn sketch_items_over(doc: &Document, under: &BTreeSet<EntityId>) -> Vec<BlockItem> {
    sketch_entities(doc)
        .into_iter()
        .filter_map(|id| {
            let e = doc.get(id)?;
            Some(BlockItem {
                hidden: false,
                shape: doc.shape(id)?,
                style: e.style,
                appearance: e.appearance,
                under: under.contains(&id),
            })
        })
        .collect()
}

/// A value of a variable of kind `kind` as it is shown: tidied, and a plain yes/no value as
/// `Yes` or `No`.
pub(crate) fn shown_value(kind: Kind, expr: &str) -> String {
    let text = drift_core::units::tidy_expression(expr);
    match (kind, text.as_str()) {
        (Kind::YesNo, "1") => "Yes".to_owned(),
        (Kind::YesNo, "0") => "No".to_owned(),
        _ => text,
    }
}

/// When each of a sketch's curves is shown, curve for curve with [`sketch_items`].
fn conditions(doc: &Document) -> Vec<Option<ShownWhen>> {
    sketch_entities(doc)
        .into_iter()
        .map(|id| doc.shown_when(id))
        .collect()
}

/// Whether `when` hides what it is on, with `doc`'s values (never when its variable is gone
/// or can't be worked out).
fn hides(doc: &Document, eval: &params::Evaluation, when: ShownWhen) -> bool {
    matches!(eval.value(doc, when.variable), Some(Ok(v)) if !when.shows(v))
}

/// Mark what a block's yes/no values hide (#820), with the values `sketch` has: each of
/// `items` (curve for curve with the sketch) by its own condition, and each of `fills` by
/// its own or because a curve of its outline is hidden. Nothing moves: hiding comes after
/// the solve.
pub(crate) fn hide(sketch: &Document, items: &mut [BlockItem], fills: &mut [Fill]) {
    let eval = params::evaluate(sketch);
    let conditions = conditions(sketch);
    let same = conditions.len() == items.len();
    for (k, item) in items.iter_mut().enumerate() {
        item.hidden = same && conditions[k].is_some_and(|c| hides(sketch, &eval, c));
    }
    if fills.is_empty() {
        return;
    }
    let any = items.iter().any(|i| i.hidden);
    // (A fill's outline is what it has with every curve shown.)
    let areas = any.then(|| crate::blocks::ItemAreas::of(&shown_all(items)));
    for fill in fills.iter_mut() {
        let own = fill.shown.is_some_and(|c| hides(sketch, &eval, c));
        let outline = areas.as_ref().is_some_and(|a| {
            a.at(fill).is_some_and(|r| {
                r.outer
                    .curves()
                    .into_iter()
                    .any(|k| items.get(k).is_some_and(|i| i.hidden))
            })
        });
        fill.hidden = own || outline;
    }
}

/// `items` with none hidden: the block's curves as its sketch has them.
pub(crate) fn shown_all(items: &[BlockItem]) -> Vec<BlockItem> {
    items
        .iter()
        .map(|i| BlockItem {
            hidden: false,
            ..*i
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
    let regions_of = crate::blocks::ItemAreas::of;
    let outline = |r: &drift_geom::regions::Region| {
        let mut curves = r.outer.curves();
        curves.sort_unstable();
        curves.dedup();
        curves
    };
    // (Whatever is hidden: a fill keeps to its outline as the sketch has it.)
    let (before, after) = (regions_of(&shown_all(from)), regions_of(&shown_all(to)));
    fills
        .iter()
        .map(|f| {
            let mut f = f.clone();
            let Some(was) = before.at(&f) else {
                return f;
            };
            let want = outline(was);
            if let Some(now) = after.for_fill(f.under).iter().find(|r| outline(r) == want) {
                let seed = crate::editor::interior_point(now, f.seed);
                // (A hatch keeps its place in the area it fills.)
                if let FillKind::Hatch(h) = &mut f.kind {
                    h.origin += now.centroid - was.centroid;
                }
                f.seed = seed;
            } else if let Some(d) = moved(from, to, &want) {
                // Other curves cross its outline now (a chair tucked in against the next
                // one): it moves as its outline's curves moved, into what is left of it.
                if let FillKind::Hatch(h) = &mut f.kind {
                    h.origin += d;
                }
                f.seed += d;
            }
            f
        })
        .collect()
}

/// How far the curves `of` (places in `from`) moved, on average, drawn as `to`.
fn moved(from: &[BlockItem], to: &[BlockItem], of: &[usize]) -> Option<DVec2> {
    let shifts: Vec<DVec2> = of
        .iter()
        .filter_map(|&i| {
            Some(to.get(i)?.shape.bounds().center() - from.get(i)?.shape.bounds().center())
        })
        .collect();
    (!shifts.is_empty()).then(|| shifts.iter().sum::<DVec2>() / shifts.len() as f64)
}

/// The sketch's variables that are plain values, not formulas of other variables: what a
/// type says a value for, so that changing the block as drawn doesn't change the type.
pub(crate) fn plain_variables(sketch: &Document) -> BTreeMap<VariableId, String> {
    let eval = params::evaluate(sketch);
    sketch
        .variables()
        .filter(|(_, v)| {
            params::evaluate_text(sketch, &eval, &v.expr, v.kind)
                .is_ok_and(|e| e.references.is_empty())
        })
        .map(|(id, v)| (id, v.expr.clone()))
        .collect()
}

/// A block (`items` and `fills` as drawn) with `values` for its sketch's variables: its
/// curves and fills. As drawn when none of them differs from the sketch's own.
fn bake(
    sketch: &Document,
    items: &[BlockItem],
    fills: &[Fill],
    values: &BTreeMap<VariableId, String>,
) -> Result<(Vec<BlockItem>, Vec<Fill>), EditError> {
    let differ: BTreeMap<VariableId, String> = values
        .iter()
        .filter(|(v, e)| sketch.variable(**v).is_some_and(|var| var.expr != **e))
        .map(|(v, e)| (*v, e.clone()))
        .collect();
    if differ.is_empty() {
        return Ok((items.to_vec(), fills.to_vec()));
    }
    // Only a value something is worked out from moves anything: a yes/no value that only
    // shows and hides leaves the block as it was solved (#820).
    let (mut drawn, mut fills) = if differ.keys().any(|v| sketch.variable_drives(*v)) {
        let mut drawn = draw_with(sketch, &differ)?;
        // (What lies under the block's fills is the block's to say, not its sketch's.)
        for (now, was) in drawn.iter_mut().zip(items) {
            now.under = was.under;
        }
        let fills = carry_fills(items, fills, &drawn);
        (drawn, fills)
    } else {
        // (Still refused when a value can't be worked out.)
        let mut asked = sketch.sketch_copy();
        for (v, e) in &differ {
            asked
                .set_variable_expr(*v, e)
                .map_err(|e| EditError::Invalid(e.to_string()))?;
        }
        if let Some(e) = params::evaluate(&asked).first_error(&asked) {
            return Err(EditError::Invalid(e));
        }
        (items.to_vec(), fills.to_vec())
    };
    let mut valued = sketch.sketch_copy();
    for (v, e) in &differ {
        let _ = valued.set_variable_expr(*v, e);
    }
    hide(&valued, &mut drawn, &mut fills);
    Ok((drawn, fills))
}

/// `set` with `values`, drawn with `effective` (its type's values and its own): its curves
/// again, or the last that could be drawn and why these can't.
fn redrawn(
    set: &ValueSet,
    values: BTreeMap<VariableId, String>,
    effective: &BTreeMap<VariableId, String>,
    sketch: &Document,
    items: &[BlockItem],
    fills: &[Fill],
) -> ValueSet {
    match bake(sketch, items, fills, effective) {
        Ok((items, fills)) => ValueSet {
            values,
            items,
            fills,
            failed: None,
            ..set.clone()
        },
        Err(e) => ValueSet {
            values,
            failed: Some(e.to_string()),
            ..set.clone()
        },
    }
}

/// A block's sets drawn again from its sketch as it now is (`items` and `fills`: the block
/// as drawn). A type keeps its values (less those of variables that are gone) and takes
/// the sketch's value of each plain variable it has none for. A copy's own values keep to
/// their type, less those that are now the type's. A set the sketch can't take keeps its
/// last curves, with why.
pub(crate) fn rebake_sets(
    old: &BTreeMap<u32, ValueSet>,
    sketch: &Document,
    items: &[BlockItem],
    fills: &[Fill],
) -> BTreeMap<u32, ValueSet> {
    let plain = plain_variables(sketch);
    let mut out = BTreeMap::new();
    for (id, set) in old.iter().filter(|(_, s)| s.is_type()) {
        let mut values: BTreeMap<VariableId, String> = set
            .values
            .iter()
            .filter(|(v, _)| sketch.variable(**v).is_some())
            .map(|(v, e)| (*v, e.clone()))
            .collect();
        for (v, e) in &plain {
            values.entry(*v).or_insert_with(|| e.clone());
        }
        let set = ValueSet {
            base: None,
            ..set.clone()
        };
        let effective = values.clone();
        out.insert(*id, redrawn(&set, values, &effective, sketch, items, fills));
    }
    for (id, set) in old.iter().filter(|(_, s)| !s.is_type()) {
        let base = set.base.filter(|b| out.contains_key(b));
        let mut effective: BTreeMap<VariableId, String> =
            base.map(|b| out[&b].values.clone()).unwrap_or_default();
        let values: BTreeMap<VariableId, String> = set
            .values
            .iter()
            .filter(|(v, e)| {
                sketch
                    .variable(**v)
                    .is_some_and(|var| effective.get(*v).unwrap_or(&var.expr) != *e)
            })
            .map(|(v, e)| (*v, e.clone()))
            .collect();
        effective.extend(values.iter().map(|(v, e)| (*v, e.clone())));
        let set = ValueSet {
            base,
            ..set.clone()
        };
        out.insert(*id, redrawn(&set, values, &effective, sketch, items, fills));
    }
    out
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

/// Typed `text` as a value of `variable` of a block's sketch: the variable, and the text to
/// keep (with its unit).
fn value_text(
    sketch: &Document,
    variable: VariableId,
    text: &str,
) -> Result<(Variable, String), EditError> {
    let var = sketch
        .variable(variable)
        .cloned()
        .ok_or_else(|| EditError::Invalid(format!("{variable} no longer exists")))?;
    let text = text.trim();
    let text = text.strip_prefix('=').unwrap_or(text);
    let evaluated = params::evaluate_text(sketch, &params::evaluate(sketch), text, var.kind)
        .map_err(|e| EditError::Invalid(e.0))?;
    if evaluated.references.contains(&var.name) {
        return Err(EditError::Invalid(format!(
            "`{}` can't use itself",
            var.name
        )));
    }
    Ok((var, evaluated.text))
}

/// Give type `ty` of `block` the values `all` (every one it says): it is drawn again, and so
/// are the copies' own values on top of it (less any the type now has). Returns how many of
/// those can't be drawn any more. Refused, with nothing changed, when the type can't be.
fn retype(
    b: &mut Block,
    sketch: &Document,
    ty: u32,
    all: &BTreeMap<VariableId, String>,
) -> Result<usize, EditError> {
    let (items, fills) = bake(sketch, &b.items, &b.fills, all)?;
    let old = b.sets[&ty].clone();
    b.sets.insert(
        ty,
        ValueSet {
            values: all.clone(),
            items,
            fills,
            failed: None,
            ..old
        },
    );
    let own: Vec<u32> = b
        .sets
        .iter()
        .filter(|(id, s)| !s.is_type() && b.type_of(**id) == Some(ty))
        .map(|(id, _)| *id)
        .collect();
    let mut failed = 0;
    for id in own {
        let set = b.sets[&id].clone();
        let kept: BTreeMap<VariableId, String> = set
            .values
            .iter()
            .filter(|(v, e)| all.get(*v) != Some(*e))
            .map(|(v, e)| (*v, e.clone()))
            .collect();
        let mut effective = all.clone();
        effective.extend(kept.iter().map(|(v, e)| (*v, e.clone())));
        let again = redrawn(&set, kept, &effective, sketch, &b.items, &b.fills);
        failed += usize::from(again.failed.is_some());
        b.sets.insert(id, again);
    }
    Ok(failed)
}

/// `ty` is a type of `block`.
fn is_type(block: &Block, ty: u32) -> Result<(), EditError> {
    if block.sets.get(&ty).is_some_and(ValueSet::is_type) {
        Ok(())
    } else {
        Err(EditError::Invalid("that type is gone".into()))
    }
}

/// `name` as a type's name in `block` (`but`: the type being renamed): not empty, and no
/// other type's.
fn type_name(block: &Block, name: &str, but: Option<u32>) -> Result<String, EditError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(EditError::Invalid("a type needs a name".into()));
    }
    if block.type_named(name).is_some_and(|t| Some(t) != but) {
        return Err(EditError::Invalid(format!(
            "{} already has a type called {name}",
            block.name
        )));
    }
    Ok(name.to_owned())
}

/// Add a type called `name` with `values` to `block`, drawn from `sketch`.
fn new_type(
    block: &mut Block,
    sketch: &Document,
    name: &str,
    values: BTreeMap<VariableId, String>,
) -> Result<u32, EditError> {
    let name = type_name(block, name, None)?;
    let (items, fills) = bake(sketch, &block.items, &block.fills, &values)?;
    let ty = block.free_set_id();
    block.sets.insert(
        ty,
        ValueSet {
            name,
            base: None,
            order: block.next_type_order(),
            values,
            items,
            fills,
            failed: None,
        },
    );
    Ok(ty)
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
        let values: Vec<BTreeMap<VariableId, String>> =
            sets.iter().map(|s| block.values_of(*s)).collect();
        let own = |v: VariableId| {
            sets.first()
                .and_then(|s| block.sets.get(s))
                .is_some_and(|s| !s.is_type() && s.values.contains_key(&v))
        };
        // The first copy's values, worked out with the sketch's other variables.
        let mut shown = sketch.sketch_copy();
        for (v, e) in values.first().into_iter().flatten() {
            let _ = shown.set_variable_expr(*v, e);
        }
        let eval = params::evaluate(&shown);
        let tidy = |e: &String| drift_core::units::tidy_expression(e);
        sketch
            .variables()
            .map(|(id, v)| {
                let first = values.first().and_then(|x| x.get(&id));
                CopyValue {
                    variable: id,
                    name: v.name.clone(),
                    kind: v.kind,
                    expr: tidy(first.unwrap_or(&v.expr)),
                    value: eval.value(&shown, id).and_then(Result::ok),
                    own: own(id),
                    mixed: values.iter().any(|x| {
                        tidy(x.get(&id).unwrap_or(&v.expr)) != tidy(first.unwrap_or(&v.expr))
                    }),
                    limits: block.limits.get(&id).copied().unwrap_or_default(),
                }
            })
            .collect()
    }

    /// The type the picked copies are of (none picked of one parametric block: `None`).
    pub fn copy_type(&self) -> Option<CopyType> {
        let block = self.doc.block(self.picked_parametric_block()?)?;
        let sets: Vec<u32> = self
            .selected_instances
            .iter()
            .filter_map(|id| self.doc.instance(*id))
            .map(|i| i.set)
            .collect();
        let id = block.type_of(*sets.first()?);
        Some(CopyType {
            id,
            name: id.map_or_else(String::new, |t| block.sets[&t].name.clone()),
            mixed: sets.iter().any(|s| block.type_of(*s) != id),
            own: sets.iter().any(|s| block.has_own_values(*s)),
        })
    }

    /// How many copies are of type `ty` of `block`, and how many of those have values of
    /// their own on top of it (which a change to the type leaves as they are).
    pub fn type_usage(&self, block: BlockId, ty: u32) -> (usize, usize) {
        let Some(b) = self.doc.block(block) else {
            return (0, 0);
        };
        let of: Vec<u32> = self
            .doc
            .instances()
            .filter(|(_, i)| i.block == block && b.type_of(i.set) == Some(ty))
            .map(|(_, i)| i.set)
            .collect();
        (
            of.len(),
            of.iter().filter(|s| b.has_own_values(**s)).count(),
        )
    }

    /// Whether any picked copy shows values its block's sketch could no longer take when it
    /// was last edited.
    pub fn copy_values_failed(&self) -> bool {
        self.copy_values_failure().is_some()
    }

    /// Why a picked copy's values can't be drawn any more (it keeps the shape it had).
    pub fn copy_values_failure(&self) -> Option<String> {
        self.selected_instances
            .iter()
            .filter_map(|id| self.doc.instance(*id))
            .find_map(|i| self.doc.block(i.block)?.sets.get(&i.set)?.failed.clone())
    }

    /// Give the picked copies of a parametric block their own value of one of its variables
    /// (typed text: a value or an expression of the block's other variables). A copy keeps
    /// its type: the value is a change to it, and typing what the type has takes the change
    /// away again. One undo step; refused, with nothing changed, when the block can't be
    /// drawn with it.
    pub fn set_copy_value(&mut self, variable: VariableId, text: &str) -> Result<(), EditError> {
        let gone = || EditError::Invalid("pick copies of one parametric block".into());
        let id = self.picked_parametric_block().ok_or_else(gone)?;
        let (mut block, sketch) = self.parametric(id)?;
        let (var, text) = value_text(&sketch, variable, text)?;
        let copies: Vec<(InstanceId, Instance)> = self
            .selected_instances
            .iter()
            .filter_map(|c| Some((*c, *self.doc.instance(*c)?)))
            .collect();
        let mut changed = Vec::new();
        for (copy, i) in copies {
            let base = block.type_of(i.set);
            let mut own = block
                .sets
                .get(&i.set)
                .filter(|s| !s.is_type())
                .map(|s| s.values.clone())
                .unwrap_or_default();
            let under = base
                .and_then(|b| block.sets[&b].values.get(&variable))
                .unwrap_or(&var.expr);
            // (As they are shown: typing what the field showed is typing the same value.)
            if drift_core::units::tidy_expression(&text)
                == drift_core::units::tidy_expression(under)
            {
                own.remove(&variable);
            } else {
                own.insert(variable, text.clone());
            }
            let mut after = base
                .map(|b| block.sets[&b].values.clone())
                .unwrap_or_default();
            after.extend(own.iter().map(|(v, e)| (*v, e.clone())));
            keep_to_limits(&block, &sketch, &after, &block.values_of(i.set))?;
            let set = self.set_for(&mut block, &sketch, base, own)?;
            changed.push((copy, Instance { set, ..i }));
        }
        self.write_copy_sets(id, block, changed, &format!("Change {}", var.name));
        Ok(())
    }

    /// The picked copies lose their own values: each shows its type (or, with none, the
    /// block as drawn) again. One undo step.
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
            .filter_map(|(c, i)| {
                let set = block.type_of(i.set).unwrap_or(AS_DRAWN);
                (set != i.set).then_some((c, Instance { set, ..i }))
            })
            .collect();
        if !changed.is_empty() {
            self.write_copy_sets(id, block, changed, "Reset values");
        }
    }

    /// A parametric block and its sketch.
    fn parametric(
        &self,
        block: BlockId,
    ) -> Result<(Block, drift_core::Shared<Document>), EditError> {
        let gone = || EditError::Invalid("that isn't a parametric block".into());
        let b = self.doc.block(block).cloned().ok_or_else(gone)?;
        let sketch = b.sketch.clone().ok_or_else(gone)?;
        Ok((b, sketch))
    }

    /// The set a copy of type `base` with `own` changes shows: its type's (or the block as
    /// drawn) for none, one a copy already shows, or one made now (drawn from the sketch).
    /// Never a type other than `base`: values that happen to be another type's don't make
    /// the copy one of that type.
    fn set_for(
        &self,
        block: &mut Block,
        sketch: &Document,
        base: Option<u32>,
        own: BTreeMap<VariableId, String>,
    ) -> Result<u32, EditError> {
        if own.is_empty() {
            return Ok(base.unwrap_or(AS_DRAWN));
        }
        let known = block.own_set_with(base, &own);
        if let Some(set) = known
            && block.sets[&set].failed.is_none()
        {
            return Ok(set);
        }
        let mut effective = base
            .map(|b| block.sets[&b].values.clone())
            .unwrap_or_default();
        effective.extend(own.iter().map(|(v, e)| (*v, e.clone())));
        let (items, fills) = bake(sketch, &block.items, &block.fills, &effective)?;
        let set = known.unwrap_or(block.free_set_id());
        block.sets.insert(
            set,
            ValueSet {
                name: String::new(),
                base,
                order: 0,
                values: own,
                items,
                fills,
                failed: None,
            },
        );
        Ok(set)
    }

    /// A new type of `block` called `name`: the block as drawn, but for `values` (typed
    /// text for some of its variables). It says a value for every plain variable, so the
    /// block as drawn can change without it. One undo step; refused when the name is taken
    /// or the block can't be drawn with the values.
    pub fn add_type(
        &mut self,
        block: BlockId,
        name: &str,
        values: &BTreeMap<VariableId, String>,
    ) -> Result<u32, EditError> {
        let (mut b, sketch) = self.parametric(block)?;
        let drawn = plain_variables(&sketch);
        let mut all = drawn.clone();
        for (v, text) in values {
            all.insert(*v, value_text(&sketch, *v, text)?.1);
        }
        keep_to_limits(&b, &sketch, &all, &drawn)?;
        let ty = new_type(&mut b, &sketch, name, all)?;
        self.doc.begin();
        self.doc.set_block(block, b);
        self.commit("Add type");
        Ok(ty)
    }

    /// The first picked copy's values as a new type called `name`, which every picked copy
    /// is then of (with no values of its own). One undo step.
    pub fn save_copy_as_type(&mut self, name: &str) -> Result<u32, EditError> {
        let gone = || EditError::Invalid("pick copies of one parametric block".into());
        let id = self.picked_parametric_block().ok_or_else(gone)?;
        let (mut block, sketch) = self.parametric(id)?;
        let copies: Vec<(InstanceId, Instance)> = self
            .selected_instances
            .iter()
            .filter_map(|c| Some((*c, *self.doc.instance(*c)?)))
            .collect();
        let (_, first) = copies.first().ok_or_else(gone)?;
        let mut all = plain_variables(&sketch);
        all.extend(block.values_of(first.set));
        let ty = new_type(&mut block, &sketch, name, all)?;
        let changed = copies
            .into_iter()
            .map(|(c, i)| (c, Instance { set: ty, ..i }))
            .collect();
        self.write_copy_sets(id, block, changed, "Save as type");
        Ok(ty)
    }

    /// The picked copies become of type `ty` of their block (`None`: of no type, the block
    /// as drawn), without values of their own. One undo step.
    pub fn set_copy_type(&mut self, ty: Option<u32>) -> Result<(), EditError> {
        let gone = || EditError::Invalid("pick copies of one parametric block".into());
        let id = self.picked_parametric_block().ok_or_else(gone)?;
        let block = self.doc.block(id).cloned().ok_or_else(gone)?;
        if let Some(t) = ty {
            is_type(&block, t)?;
        }
        let set = ty.unwrap_or(AS_DRAWN);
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

    /// Rename a type (one undo step; refused when the name is taken).
    pub fn rename_type(&mut self, block: BlockId, ty: u32, name: &str) -> Result<(), EditError> {
        let (mut b, _) = self.parametric(block)?;
        is_type(&b, ty)?;
        let name = type_name(&b, name, Some(ty))?;
        if let Some(set) = b.sets.get_mut(&ty) {
            set.name = name;
        }
        self.doc.begin();
        self.doc.set_block(block, b);
        self.commit("Rename type");
        Ok(())
    }

    /// Change values of a type (typed text for some of its variables): every copy of the
    /// type follows, and those with values of their own keep them on top. One undo step;
    /// refused, with nothing changed, when the block can't be drawn with the type's values.
    /// Returns how many copies' own values can't be drawn on top of it any more (they keep
    /// the shape they had, and say why).
    pub fn set_type_values(
        &mut self,
        block: BlockId,
        ty: u32,
        values: &BTreeMap<VariableId, String>,
    ) -> Result<usize, EditError> {
        let (mut b, sketch) = self.parametric(block)?;
        is_type(&b, ty)?;
        let mut all = b.sets[&ty].values.clone();
        for (v, text) in values {
            all.insert(*v, value_text(&sketch, *v, text)?.1);
        }
        keep_to_limits(&b, &sketch, &all, &b.sets[&ty].values)?;
        let failed = retype(&mut b, &sketch, ty, &all)?;
        self.doc.begin();
        self.doc.set_block(block, b);
        self.commit("Edit type");
        Ok(failed)
    }

    /// Delete a type. Its copies become of type `replacement` (`None`: of no type, the
    /// block as drawn); those with values of their own keep the shape they have, as changes
    /// to that. One undo step.
    pub fn delete_type(
        &mut self,
        block: BlockId,
        ty: u32,
        replacement: Option<u32>,
    ) -> Result<(), EditError> {
        let (mut b, sketch) = self.parametric(block)?;
        is_type(&b, ty)?;
        if let Some(r) = replacement {
            is_type(&b, r)?;
            if r == ty {
                return Err(EditError::Invalid("a type can't take its own place".into()));
            }
        }
        let under = replacement
            .map(|r| b.sets[&r].values.clone())
            .unwrap_or_default();
        let own: Vec<u32> = b
            .sets
            .iter()
            .filter(|(id, s)| !s.is_type() && b.type_of(**id) == Some(ty))
            .map(|(id, _)| *id)
            .collect();
        for id in own {
            // What the copy is drawn with now, as changes to what it will be of.
            let now = b.values_of(id);
            let value = |from: &BTreeMap<VariableId, String>, v: VariableId| {
                from.get(&v)
                    .cloned()
                    .or_else(|| sketch.variable(v).map(|x| x.expr.clone()))
            };
            let values: BTreeMap<VariableId, String> = now
                .keys()
                .chain(under.keys())
                .filter_map(|v| {
                    let mine = value(&now, *v)?;
                    (Some(&mine) != value(&under, *v).as_ref()).then_some((*v, mine))
                })
                .collect();
            if let Some(set) = b.sets.get_mut(&id) {
                set.base = replacement;
                set.values = values;
            }
        }
        b.sets.remove(&ty);
        let to = replacement.unwrap_or(AS_DRAWN);
        let changed: Vec<(InstanceId, Instance)> = self
            .doc
            .instances()
            .filter(|(_, i)| i.block == block && i.set == ty)
            .map(|(c, i)| (c, Instance { set: to, ..*i }))
            .collect();
        self.write_copy_sets(block, b, changed, "Delete type");
        Ok(())
    }

    /// Move a type to place `to` (from 0) in its block's list of types. One undo step.
    pub fn move_type(&mut self, block: BlockId, ty: u32, to: usize) -> Result<(), EditError> {
        let (mut b, _) = self.parametric(block)?;
        is_type(&b, ty)?;
        let mut order: Vec<u32> = b.types().into_iter().map(|(id, _)| id).collect();
        order.retain(|id| *id != ty);
        order.insert(to.min(order.len()), ty);
        for (k, id) in order.into_iter().enumerate() {
            if let Some(set) = b.sets.get_mut(&id) {
                set.order = k as u32;
            }
        }
        if self.doc.block(block) != Some(&b) {
            self.doc.begin();
            self.doc.set_block(block, b);
            self.commit("Reorder types");
        }
        Ok(())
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
        // (A dimension on a curve the copy no longer shows goes with the change.)
        let measured = |doc: &Document| doc.constraint_count() + doc.measurements().count();
        let before = measured(&self.doc);
        // (A type that goes takes what legends say of it along: the next one made has its number.)
        let types = |b: &Block| -> BTreeSet<u32> { b.types().iter().map(|t| t.0).collect() };
        let had = self.doc.block(id).map(types).unwrap_or_default();
        let gone: BTreeSet<u32> = had.difference(&types(&block)).copied().collect();
        self.doc.begin();
        self.doc.set_block(id, block);
        if !gone.is_empty() {
            self.doc.forget_in_legends(|k| {
                use drift_core::LegendKey::Block;
                matches!(k, Block { block, of: Some(t) } if *block == id && gone.contains(t))
            });
        }
        for (copy, i) in changed {
            let _ = self.doc.set_instance(copy, i);
        }
        self.commit(label);
        let gone = before.saturating_sub(measured(&self.doc));
        if gone > 0 && !self.out.has_message() {
            self.out.inform(format!(
                "{gone} dimension{} measured what the copy no longer shows: removed",
                if gone == 1 { "" } else { "s" }
            ));
        }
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
            curves: BTreeMap::new(),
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
        // (A condition names the drawing's variable while the block is edited.)
        for id in made.entities.values() {
            let shown = self.doc.shown_when(*id);
            self.doc.set_shown_when(*id, vars.here(shown));
        }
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
        fills: &mut [Fill],
    ) -> Option<(Document, BTreeSet<VariableId>, BTreeMap<EntityId, EntityId>)> {
        let mut scope: BTreeSet<EntityId> = curves.clone();
        scope.extend(self.doc.defining_points(curves.iter().copied()));
        let among: Vec<drift_core::ConstraintId> = self
            .doc
            .constraints()
            .filter(|(_, c)| c.entities().all(|e| scope.contains(&e)))
            .map(|(id, _)| id)
            .collect();
        // What a yes/no value shows or hides is kept too (#820): the curves' conditions and
        // the fills' (`fills`: the block's, still naming the drawing's variables).
        let yes_no = |s: &ShownWhen| {
            self.doc
                .variable(s.variable)
                .is_some_and(|v| v.kind == Kind::YesNo)
        };
        let shown_by: BTreeSet<VariableId> = curves
            .iter()
            .filter_map(|id| self.doc.shown_when(*id))
            .chain(fills.iter().filter_map(|f| f.shown))
            .filter(yes_no)
            .map(|s| s.variable)
            .collect();
        if among.is_empty() && shown_by.is_empty() {
            for fill in fills.iter_mut() {
                fill.shown = None;
            }
            return None;
        }
        let mut used = self.doc.variables_used_by(among.iter().copied());
        // (And the variables those values are worked out from.)
        let mut todo: Vec<VariableId> = shown_by.iter().copied().collect();
        while let Some(v) = todo.pop() {
            if !used.insert(v) {
                continue;
            }
            let names = self
                .doc
                .variable(v)
                .and_then(|x| drift_core::expr::parse(&x.expr).ok())
                .map(|e| e.identifiers())
                .unwrap_or_default();
            todo.extend(names.iter().filter_map(|n| self.doc.variable_named(n)));
        }
        let mut sketch = Document::new();
        sketch.set_units(self.doc.units());
        let known = |v: &VariableId| vars.and_then(|vars| vars.of.get(v)).copied();
        let variable = |v: &VariableId| -> Option<Variable> { self.doc.variable(*v).cloned() };
        // Those the sketch had keep their ids (a copy's values name them); the rest are new.
        // (Which of the sketch's each of the drawing's is.)
        let mut ids: BTreeMap<VariableId, VariableId> = BTreeMap::new();
        for v in used.iter().filter(|v| known(v).is_some()) {
            if let (Some(id), Some(var)) = (known(v), variable(v)) {
                let _ = sketch.insert_variable(id, var);
                ids.insert(*v, id);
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
                ids.insert(*v, VariableId(free));
                free += 1;
            }
        }
        // A condition names the sketch's variable (one by anything but a yes/no value of
        // the block's is let go).
        let mine = |s: Option<ShownWhen>| {
            let s = s.filter(yes_no)?;
            Some(ShownWhen {
                variable: *ids.get(&s.variable)?,
                ..s
            })
        };
        for fill in fills.iter_mut() {
            fill.shown = mine(fill.shown);
        }
        let moved = sketch
            .transplant(&self.doc, curves, -at, LayerId::DEFAULT)
            .entities;
        for id in moved.values() {
            let shown = sketch.shown_when(*id);
            sketch.set_shown_when(*id, mine(shown));
        }
        // A variable that came in under another name has its own again.
        for (id, name) in vars.into_iter().flat_map(|vars| &vars.renamed) {
            if sketch.variable(*id).is_some() {
                let _ = sketch.rename_variable(*id, name);
            }
        }
        // (And where each entity went, by its id here.)
        Some((sketch, used, moved.into_iter().collect()))
    }
}

mod check;
mod end_chairs;
mod picker;
mod shown;
mod table;
pub(crate) use check::keep_to_limits;
pub use check::{Limit, TypeCheck, TypeProblem};
pub use picker::{TypeRow, TypeValue};
pub use shown::PickedShown;
pub use table::{Pasted, TableRow, TypeTable};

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
        assert!(sets[&3].failed.is_some() && sets[&3].items.len() == 1);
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
