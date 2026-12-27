//! What a parametric block's values may be, and checking its types (#607 slice 3).
//!
//! A value may have a least, a most and a step (whole steps from the least, or from zero
//! with no least). A value typed for a copy or a type that breaks them is refused, naming
//! the limit; values that were there before the limits were set (or narrowed) stay as they
//! are, drawn as they were, and Check types lists them.
//!
//! Check types draws the block, from its sketch, with every one of its types, every set of
//! values copies have of their own, the block as drawn, and each limited value at its least
//! and its most (and at every step between, where there are few enough), both corners of
//! the range together, and each yes/no value ticked and not. It lists what breaks a limit and what can't be drawn: a relation
//! that can't hold, a curve that collapses, or a shape that turns inside out.

use drift_core::{OutOfLimits, ValueLimits};

use super::*;

/// The most values of one variable tried at every step between its least and its most.
const STEPS_TRIED: f64 = 40.0;

/// The most sets of values one check draws.
const MOST_DRAWN: usize = 400;

/// One of a block's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Limit {
    Min,
    Max,
    Step,
}

/// Something Check types found.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeProblem {
    /// The type it is about (`None`: the block as drawn, or values tried at its limits).
    pub ty: Option<u32>,
    /// What was drawn: "Queen", "Width at its least (24″)".
    pub what: String,
    /// Why it is a problem.
    pub why: String,
}

/// What Check types did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TypeCheck {
    /// How many sets of values were drawn.
    pub drawn: usize,
    pub problems: Vec<TypeProblem>,
    /// More were to be tried than one check draws.
    pub cut_short: bool,
}

/// What every variable of `sketch` works out to with `values` (some may not).
fn evaluated(
    sketch: &Document,
    values: &BTreeMap<VariableId, String>,
) -> BTreeMap<VariableId, f64> {
    let mut shown = sketch.sketch_copy();
    for (v, e) in values {
        let _ = shown.set_variable_expr(*v, e);
    }
    let eval = params::evaluate(&shown);
    sketch
        .variables()
        .filter_map(|(id, _)| Some((id, eval.value(&shown, id)?.ok()?)))
        .collect()
}

/// Why `value` of `variable` breaks `limits`, in words.
fn broken(sketch: &Document, variable: VariableId, value: f64, how: OutOfLimits) -> String {
    let (name, kind) = sketch
        .variable(variable)
        .map_or((String::new(), Kind::Length), |v| (v.name.clone(), v.kind));
    let say = |x: f64| drift_core::units::tidy_expression(&sketch.units().literal(kind, x));
    match how {
        OutOfLimits::Below(min) => {
            format!("{name} {} is below its least, {}", say(value), say(min))
        }
        OutOfLimits::Above(max) => format!("{name} {} is above its most, {}", say(value), say(max)),
        OutOfLimits::OffStep(a, b) => format!(
            "{name} {} is between steps: {} or {}",
            say(value),
            say(a),
            say(b)
        ),
    }
}

/// What in `values` breaks `block`'s limits, in words: each limited variable whose value
/// isn't what it is in `before` (all of them with none).
pub(crate) fn out_of_limits(
    block: &Block,
    sketch: &Document,
    values: &BTreeMap<VariableId, String>,
    before: Option<&BTreeMap<VariableId, String>>,
) -> Vec<String> {
    if block.limits.is_empty() {
        return Vec::new();
    }
    let now = evaluated(sketch, values);
    let was = before.map(|b| evaluated(sketch, b));
    block
        .limits
        .iter()
        .filter_map(|(v, limits)| {
            let value = *now.get(v)?;
            if was
                .as_ref()
                .is_some_and(|was| was.get(v).is_some_and(|w| (w - value).abs() < 1e-9))
            {
                return None;
            }
            let how = limits.check(value).err()?;
            Some(broken(sketch, *v, value, how))
        })
        .collect()
}

/// Refused when `values` (changed from `before`) break `block`'s limits.
pub(crate) fn keep_to_limits(
    block: &Block,
    sketch: &Document,
    values: &BTreeMap<VariableId, String>,
    before: &BTreeMap<VariableId, String>,
) -> Result<(), EditError> {
    match out_of_limits(block, sketch, values, Some(before)).first() {
        Some(why) => Err(EditError::Invalid(why.clone())),
        None => Ok(()),
    }
}

/// The sets of values Check types draws for `block`: what each is called, the type it is
/// about, and the values (the rest as the sketch says).
fn trials(
    b: &Block,
    sketch: &Document,
    copies: &BTreeMap<u32, usize>,
) -> Vec<(String, Option<u32>, BTreeMap<VariableId, String>)> {
    let mut out = vec![("As drawn".to_owned(), None, BTreeMap::new())];
    for (id, set) in b.types() {
        out.push((set.name.clone(), Some(id), set.values.clone()));
    }
    // Values copies have of their own, on top of their type (or the block as drawn).
    for id in b
        .sets
        .iter()
        .filter(|(_, s)| !s.is_type())
        .map(|(id, _)| id)
    {
        let Some(n) = copies.get(id) else {
            continue;
        };
        let of = b
            .type_of(*id)
            .map_or("the block as drawn".to_owned(), |t| b.sets[&t].name.clone());
        let what = if *n == 1 {
            format!("A copy of {of}, changed")
        } else {
            format!("{n} copies of {of}, changed")
        };
        out.push((what, b.type_of(*id), b.values_of(*id)));
    }
    let kind_of = |v: VariableId| sketch.variable(v).map_or(Kind::Length, |x| x.kind);
    let say = |v: VariableId, x: f64| {
        drift_core::units::tidy_expression(&sketch.units().literal(kind_of(v), x))
    };
    let literal = |v: VariableId, x: f64| sketch.units().literal(kind_of(v), x);
    let plain = plain_variables(sketch);
    let limited: Vec<(VariableId, ValueLimits)> = b
        .limits
        .iter()
        .filter(|(v, _)| plain.contains_key(v))
        .map(|(v, l)| (*v, *l))
        .collect();
    for (v, l) in &limited {
        let name = sketch.variable(*v).map_or("", |x| x.name.as_str());
        let mut at: Vec<(f64, String)> = Vec::new();
        if let Some(min) = l.min {
            at.push((min, format!("{name} at its least ({})", say(*v, min))));
        }
        if let (Some(min), Some(max), Some(step)) = (l.min, l.max, l.step)
            && (max - min) / step <= STEPS_TRIED
        {
            let mut x = min + step;
            while x < max - 1e-9 {
                at.push((x, format!("{name} at {}", say(*v, x))));
                x += step;
            }
        }
        if let Some(max) = l.max {
            at.push((max, format!("{name} at its most ({})", say(*v, max))));
        }
        for (x, what) in at {
            out.push((what, None, [(*v, literal(*v, x))].into()));
        }
    }
    // Each yes/no value both ways (#820): one a dimension is worked out from can fail too.
    for (v, _) in plain.iter().filter(|(v, _)| kind_of(**v) == Kind::YesNo) {
        let name = sketch.variable(*v).map_or("", |x| x.name.as_str());
        out.push((
            format!("{name} ticked"),
            None,
            [(*v, "1".to_owned())].into(),
        ));
        out.push((
            format!("{name} not ticked"),
            None,
            [(*v, "0".to_owned())].into(),
        ));
    }
    // Every limited value at its least together, and at its most.
    if limited.len() > 1 {
        for (what, pick) in [
            ("Every value at its least", Limit::Min),
            ("Every value at its most", Limit::Max),
        ] {
            let values: BTreeMap<VariableId, String> = limited
                .iter()
                .filter_map(|(v, l)| {
                    let x = match pick {
                        Limit::Min => l.min,
                        _ => l.max,
                    }?;
                    Some((*v, literal(*v, x)))
                })
                .collect();
            if values.len() > 1 {
                out.push((what.to_owned(), None, values));
            }
        }
    }
    out
}

/// `text` typed for a limit of `variable` of `sketch`: the value (`None` when nothing is
/// typed). A step must be above zero.
fn limit_value(
    sketch: &Document,
    variable: VariableId,
    limit: Limit,
    text: &str,
) -> Result<Option<f64>, EditError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let var = sketch
        .variable(variable)
        .ok_or_else(|| EditError::Invalid(format!("{variable} no longer exists")))?;
    let got = params::evaluate_text(sketch, &params::evaluate(sketch), text, var.kind)
        .map_err(|e| EditError::Invalid(e.0))?;
    if !got.references.is_empty() {
        return Err(EditError::Invalid(format!(
            "a limit is a value, not a formula of {}",
            got.references.join(", ")
        )));
    }
    if limit == Limit::Step && got.value <= 0.0 {
        return Err(EditError::Invalid("a step must be more than zero".into()));
    }
    Ok(Some(got.value))
}

impl Editor {
    /// What each variable of a parametric block may be.
    pub fn value_limits(&self, block: BlockId) -> BTreeMap<VariableId, ValueLimits> {
        self.doc
            .block(block)
            .map(|b| b.limits.clone())
            .unwrap_or_default()
    }

    /// Set one limit of a parametric block's variable from typed text (empty: none). Values
    /// already there that break it are left as they are (Check types lists them). One undo
    /// step; refused when the text isn't a value, a step isn't above zero, or the least would
    /// be above the most. Returns how many of the block's types now break its limits.
    pub fn set_value_limit(
        &mut self,
        block: BlockId,
        variable: VariableId,
        limit: Limit,
        text: &str,
    ) -> Result<usize, EditError> {
        let (mut b, sketch) = self.parametric(block)?;
        self.not_linked(block)?;
        let value = limit_value(&sketch, variable, limit, text)?;
        let mut limits = b.limits.get(&variable).copied().unwrap_or_default();
        match limit {
            Limit::Min => limits.min = value,
            Limit::Max => limits.max = value,
            Limit::Step => limits.step = value,
        }
        if let (Some(min), Some(max)) = (limits.min, limits.max)
            && min > max
        {
            let kind = sketch.variable(variable).map_or(Kind::Length, |v| v.kind);
            let say = |x: f64| drift_core::units::tidy_expression(&sketch.units().literal(kind, x));
            return Err(EditError::Invalid(format!(
                "the least, {}, would be above the most, {}",
                say(min),
                say(max)
            )));
        }
        if limits.is_empty() {
            b.limits.remove(&variable);
        } else {
            b.limits.insert(variable, limits);
        }
        let outside = b
            .types()
            .iter()
            .filter(|(_, set)| !out_of_limits(&b, &sketch, &set.values, None).is_empty())
            .count();
        if self.doc.block(block) != Some(&b) {
            self.doc.begin();
            self.doc.set_block(block, b);
            self.commit("Set limits");
        }
        Ok(outside)
    }

    /// Check a parametric block's types (see the module's note). Changes nothing.
    pub fn check_types(&self, block: BlockId) -> Result<TypeCheck, EditError> {
        let (b, sketch) = self.parametric(block)?;
        let mut copies: BTreeMap<u32, usize> = BTreeMap::new();
        for (_, i) in self.doc.instances().filter(|(_, i)| i.block == block) {
            *copies.entry(i.set).or_default() += 1;
        }
        let mut out = TypeCheck::default();
        // Values already drawn once (by what each works out to) aren't drawn again.
        let mut tried: BTreeMap<Vec<(VariableId, u64)>, Option<String>> = BTreeMap::new();
        for (what, ty, values) in trials(&b, &sketch, &copies) {
            let mut why = out_of_limits(&b, &sketch, &values, None);
            let key: Vec<(VariableId, u64)> = evaluated(&sketch, &values)
                .into_iter()
                .map(|(v, x)| (v, x.to_bits()))
                .collect();
            let drawn = match tried.get(&key) {
                Some(got) => got.clone(),
                None if out.drawn >= MOST_DRAWN => {
                    out.cut_short = true;
                    continue;
                }
                None => {
                    out.drawn += 1;
                    let differ: BTreeMap<VariableId, String> = values
                        .iter()
                        .filter(|(v, e)| sketch.variable(**v).is_some_and(|x| x.expr != **e))
                        .map(|(v, e)| (*v, e.clone()))
                        .collect();
                    let got = if differ.is_empty() {
                        None
                    } else {
                        draw_with(&sketch, &differ).err().map(|e| e.to_string())
                    };
                    tried.insert(key, got.clone());
                    got
                }
            };
            if let Some(e) = drawn {
                why.push(format!("it can't be drawn: {e}"));
            }
            if !why.is_empty() {
                out.problems.push(TypeProblem {
                    ty,
                    what,
                    why: why.join("; "),
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_check_and_clamp() {
        let l = ValueLimits {
            min: Some(600.0),
            max: Some(2400.0),
            step: Some(150.0),
        };
        assert_eq!(l.check(900.0), Ok(()));
        assert_eq!(l.check(500.0), Err(OutOfLimits::Below(600.0)));
        assert_eq!(l.check(2500.0), Err(OutOfLimits::Above(2400.0)));
        assert_eq!(l.check(700.0), Err(OutOfLimits::OffStep(600.0, 750.0)));
        assert_eq!(l.clamp(700.0), 750.0);
        assert_eq!(l.clamp(10.0), 600.0);
        assert_eq!(l.clamp(9000.0), 2400.0);
        // A most that isn't on a step: the last step below it.
        let odd = ValueLimits {
            max: Some(1000.0),
            ..l
        };
        assert_eq!(odd.clamp(1000.0), 900.0);
        // A step without a least counts from zero.
        let s = ValueLimits {
            step: Some(25.4),
            ..Default::default()
        };
        assert_eq!(s.check(25.4 * 3.0), Ok(()));
        assert!(s.check(30.0).is_err());
    }
}
