//! What the type picker shows and does (#607 slice 2, #610): a block's types as rows, with
//! what each would change on the picked copies; a ghost of the copies as another type; and
//! the picker's own commands on top of the type model's.

use drift_core::SketchItem;

use super::*;

/// One value of a type, as the picker lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeValue {
    pub variable: VariableId,
    pub name: String,
    /// What the type says, as written.
    pub text: String,
    /// What the first picked copy has now, as written.
    pub now: String,
    /// Whether picking the type would change it on the first picked copy.
    pub differs: bool,
}

/// A type of the picked copies' block (or the block as drawn: no type), as the picker
/// lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeRow {
    /// `None`: no type, the block as it is drawn.
    pub id: Option<u32>,
    pub name: String,
    /// Its value of each plain variable of the block.
    pub values: Vec<TypeValue>,
    /// Why it can't be drawn since the block was edited.
    pub failed: Option<String>,
    /// How many copies in the drawing are of it, and how many of those have values of their
    /// own on top.
    pub copies: usize,
    /// How many sweeps are drawn with it.
    pub sweeps: usize,
    pub own: usize,
    /// Whether every picked copy is of it.
    pub current: bool,
}

/// What each variable in `values` works out to in `sketch` with them (lengths in mm).
fn numbers(
    sketch: &Document,
    values: &BTreeMap<VariableId, String>,
) -> BTreeMap<VariableId, Option<f64>> {
    let mut shown = sketch.sketch_copy();
    for (v, e) in values {
        let _ = shown.set_variable_expr(*v, e);
    }
    let eval = params::evaluate(&shown);
    values
        .keys()
        .map(|v| (*v, eval.value(&shown, *v).and_then(Result::ok)))
        .collect()
}

/// Whether two worked-out values are the same value (or, when either can't be worked out,
/// are written the same).
fn same(a: Option<f64>, b: Option<f64>, a_text: &str, b_text: &str) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0),
        _ => a_text == b_text,
    }
}

impl Editor {
    /// The first picked copy of the picked parametric block, and that block.
    fn first_picked_copy(&self) -> Option<(BlockId, &Block, Instance)> {
        let id = self.picked_parametric_block()?;
        let first = self
            .selected_instances
            .iter()
            .find_map(|c| self.doc.instance(*c))?;
        Some((id, self.doc.block(id)?, *first))
    }

    /// The types of the picked copies' block, in their order, then the block as drawn (no
    /// type): what the type picker lists. Empty when the picks aren't copies of one
    /// parametric block.
    pub fn type_rows(&self) -> Vec<TypeRow> {
        let Some((id, block, first)) = self.first_picked_copy() else {
            return Vec::new();
        };
        let Some(sketch) = &block.sketch else {
            return Vec::new();
        };
        let plain = plain_variables(sketch);
        let mut now = plain.clone();
        now.extend(block.values_of(first.set));
        let now_numbers = numbers(sketch, &now);
        let current = self.copy_type().filter(|t| !t.mixed).map(|t| t.id);
        let usage = |ty: Option<u32>| -> (usize, usize) {
            let of: Vec<u32> = self
                .doc
                .instances()
                .filter(|(_, i)| i.block == id && block.type_of(i.set) == ty)
                .map(|(_, i)| i.set)
                .collect();
            (
                of.len(),
                of.iter().filter(|s| block.has_own_values(**s)).count(),
            )
        };
        let row = |ty: Option<u32>, name: &str, says: &BTreeMap<VariableId, String>| {
            let mut all = plain.clone();
            all.extend(says.iter().map(|(v, e)| (*v, e.clone())));
            let all_numbers = numbers(sketch, &all);
            let (copies, own) = usage(ty);
            TypeRow {
                id: ty,
                sweeps: self.sweeps_of_type(id, ty.unwrap_or(AS_DRAWN)),
                name: name.to_owned(),
                values: plain
                    .keys()
                    .filter_map(|v| {
                        let (text, was) = (all.get(v)?, now.get(v)?);
                        let kind = sketch.variable(*v)?.kind;
                        Some(TypeValue {
                            variable: *v,
                            name: sketch.variable(*v)?.name.clone(),
                            text: shown_value(kind, text),
                            now: shown_value(kind, was),
                            differs: !same(
                                all_numbers.get(v).copied().flatten(),
                                now_numbers.get(v).copied().flatten(),
                                text,
                                was,
                            ),
                        })
                    })
                    .collect(),
                failed: ty.and_then(|t| block.sets.get(&t)?.failed.clone()),
                copies,
                own,
                current: current == Some(ty),
            }
        };
        let mut rows: Vec<TypeRow> = block
            .types()
            .into_iter()
            .map(|(ty, set)| row(Some(ty), &set.name, &set.values))
            .collect();
        rows.push(row(None, "", &BTreeMap::new()));
        rows
    }

    /// Another type whose values are exactly what the picked copy has as its own: one to
    /// offer, never one to switch to unasked.
    pub fn copy_matches_type(&self) -> Option<u32> {
        let (_, block, first) = self.first_picked_copy()?;
        if !block.has_own_values(first.set) {
            return None;
        }
        let of = block.type_of(first.set);
        self.type_rows()
            .into_iter()
            .filter(|r| r.id.is_some() && r.id != of && r.failed.is_none())
            .find(|r| r.values.iter().all(|v| !v.differs))
            .and_then(|r| r.id)
    }

    /// The picked copies drawn as type `ty` of their block (`None`: as the block is drawn),
    /// as a preview: those that would change, in place.
    pub fn type_preview(&self, ty: Option<u32>) -> Vec<SketchItem> {
        let Some(block) = self
            .picked_parametric_block()
            .and_then(|b| self.doc.block(b))
        else {
            return Vec::new();
        };
        let set = ty.unwrap_or(AS_DRAWN);
        if ty.is_some_and(|t| !block.sets.get(&t).is_some_and(ValueSet::is_type)) {
            return Vec::new();
        }
        let (items, _) = block.drawn(set);
        self.selected_instances
            .iter()
            .filter_map(|c| self.doc.instance(*c))
            .filter(|i| i.set != set)
            .flat_map(|i| {
                items
                    .iter()
                    .filter(|item| {
                        !item.hidden && !matches!(item.shape, drift_core::Shape::Point(_))
                    })
                    .map(|item| crate::tools::preview(i.apply_shape(&item.shape)))
            })
            .collect()
    }

    /// One of the picked copies' own values goes back to what their type says (the block,
    /// with no type). One undo step.
    pub fn revert_copy_value(&mut self, variable: VariableId) -> Result<(), EditError> {
        let gone = || EditError::Invalid("pick copies of one parametric block".into());
        let (_, block, first) = self.first_picked_copy().ok_or_else(gone)?;
        let text = block
            .type_of(first.set)
            .and_then(|t| block.sets.get(&t)?.values.get(&variable).cloned())
            .or_else(|| Some(block.sketch.as_ref()?.variable(variable)?.expr.clone()))
            .ok_or_else(gone)?;
        self.set_copy_value(variable, &text)
    }

    /// The picked copy's type takes the copy's values: every copy of the type follows (those
    /// with values of their own keep them on top), and the picked copies have none of their
    /// own any more. One undo step. Returns how many other copies' own values can't be drawn
    /// on top of it any more.
    pub fn update_type_from_copy(&mut self) -> Result<usize, EditError> {
        let gone = || EditError::Invalid("pick copies of one parametric block".into());
        let (id, block, first) = self.first_picked_copy().ok_or_else(gone)?;
        let ty = block
            .type_of(first.set)
            .ok_or_else(|| EditError::Invalid("the copy is of no type".into()))?;
        if !block.has_own_values(first.set) {
            return Err(EditError::Invalid(
                "the copy has no values of its own".into(),
            ));
        }
        let all = block.values_of(first.set);
        let (mut b, sketch) = self.parametric(id)?;
        let failed = retype(&mut b, &sketch, ty, &all)?;
        let changed: Vec<(InstanceId, Instance)> = self
            .selected_instances
            .iter()
            .filter_map(|c| Some((*c, *self.doc.instance(*c)?)))
            .filter(|(_, i)| b.type_of(i.set) == Some(ty) && i.set != ty)
            .map(|(c, i)| (c, Instance { set: ty, ..i }))
            .collect();
        self.write_copy_sets(id, b, changed, "Update type");
        Ok(failed)
    }
}
