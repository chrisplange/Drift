//! Evaluating a document's variables and the dimensions linked to expressions.

use std::collections::BTreeMap;

use crate::expr::{self, Evaluated, ExprError};
use crate::units::{Kind, Quantity};
use crate::{ConstraintId, Document, VariableId, dimension_kind};

/// The values of every variable and linked dimension, or why each can't be computed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Evaluation {
    /// Variable values in base units (mm, radians, plain).
    pub variables: BTreeMap<VariableId, Result<Quantity, ExprError>>,
    /// Linked dimension values as dimensions store them (mm, degrees).
    pub dimensions: BTreeMap<ConstraintId, Result<f64, ExprError>>,
}

impl Evaluation {
    /// A variable's value in its kind's stored unit (mm, degrees, plain).
    pub fn value(&self, doc: &Document, id: VariableId) -> Option<Result<f64, ExprError>> {
        let kind = doc.variable(id)?.kind;
        Some(
            self.variables
                .get(&id)?
                .clone()
                .and_then(|q| expr::to_kind(q, kind, doc.units().length)),
        )
    }

    /// The first problem, for a status message.
    pub fn first_error(&self, doc: &Document) -> Option<String> {
        let var = self.variables.iter().find_map(|(id, r)| {
            r.as_ref().err().map(|e| {
                let name = doc.variable(*id).map_or("?", |v| v.name.as_str());
                format!("{name}: {e}")
            })
        });
        var.or_else(|| {
            self.dimensions
                .iter()
                .find_map(|(id, r)| r.as_ref().err().map(|e| format!("dimension {id}: {e}")))
        })
    }

    /// True if everything evaluated.
    pub fn is_ok(&self) -> bool {
        self.variables.values().all(Result::is_ok) && self.dimensions.values().all(Result::is_ok)
    }
}

/// Evaluate all variables (in dependency order, detecting cycles) and linked dimensions.
pub fn evaluate(doc: &Document) -> Evaluation {
    let variables = eval_variables(doc);
    let lookup = by_name(doc, &variables);
    let mut dimensions = BTreeMap::new();
    for (id, text) in doc.expressions() {
        let Some(c) = doc.constraint(id) else {
            continue;
        };
        let kind = dimension_kind(c);
        let result = expr::parse(text)
            .and_then(|e| e.eval(&lookup, doc.units().length))
            .and_then(|q| expr::to_kind(q, kind, doc.units().length))
            .and_then(|v| {
                if c.with_value(v).value_is_valid() {
                    Ok(v)
                } else {
                    Err(ExprError(format!(
                        "{} isn't a valid value here",
                        doc.units().format(kind, v)
                    )))
                }
            });
        dimensions.insert(id, result);
    }
    drop(lookup);
    Evaluation {
        variables,
        dimensions,
    }
}

/// Look variables up by name in computed values.
fn by_name<'a>(
    doc: &'a Document,
    values: &'a BTreeMap<VariableId, Result<Quantity, ExprError>>,
) -> impl Fn(&str) -> Option<Result<Quantity, ExprError>> + 'a {
    move |name| {
        let id = doc.variable_named(name)?;
        Some(
            values
                .get(&id)
                .cloned()
                .unwrap_or_else(|| Err(ExprError(format!("`{name}` has no value"))))
                .map_err(|e| ExprError(format!("`{name}`: {e}"))),
        )
    }
}

/// Where the walk in [`eval_variables`] has got to with a variable.
#[derive(Clone, Copy, PartialEq)]
enum Visit {
    /// On the current path: meeting it again closes a cycle.
    Open,
    Done,
}

/// Every variable's value. Variables are put in dependency order first, walking their
/// references with a stack of its own rather than by recursion, so a long chain of variables
/// (`v2 = v1 + 1`, `v3 = v2 + 1`, …) can't run out of stack (#600). A variable on a cycle gets
/// the cycle's error, and one that uses it gets the same error.
fn eval_variables(doc: &Document) -> BTreeMap<VariableId, Result<Quantity, ExprError>> {
    // The variables one uses. Names that aren't variables are left for its evaluation to report.
    let uses = |id: VariableId| -> std::vec::IntoIter<VariableId> {
        doc.variable(id)
            .and_then(|v| expr::parse(&v.expr).ok())
            .map(|e| {
                e.identifiers()
                    .iter()
                    .filter_map(|n| doc.variable_named(n))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .into_iter()
    };
    let mut order = Vec::new();
    let mut visits: BTreeMap<VariableId, Visit> = BTreeMap::new();
    let mut cycles: BTreeMap<VariableId, ExprError> = BTreeMap::new();
    for (root, _) in doc.variables() {
        if visits.contains_key(&root) {
            continue;
        }
        visits.insert(root, Visit::Open);
        let mut path = vec![(root, uses(root))];
        while let Some((id, next)) = path.last_mut() {
            let id = *id;
            let Some(other) = next.next() else {
                visits.insert(id, Visit::Done);
                order.push(id);
                path.pop();
                continue;
            };
            match visits.get(&other) {
                None => {
                    visits.insert(other, Visit::Open);
                    path.push((other, uses(other)));
                }
                Some(Visit::Open) => {
                    // A cycle: from `other` along the path to `id`, and back to `other`.
                    let members: Vec<VariableId> = path
                        .iter()
                        .map(|(v, _)| *v)
                        .skip_while(|v| *v != other)
                        .collect();
                    let names: Vec<_> = members
                        .iter()
                        .chain(std::iter::once(&other))
                        .filter_map(|v| doc.variable(*v).map(|x| x.name.clone()))
                        .collect();
                    let e = ExprError(format!("circular reference: {}", names.join(" → ")));
                    for v in members {
                        cycles.entry(v).or_insert_with(|| e.clone());
                    }
                }
                Some(Visit::Done) => {}
            }
        }
    }
    // In that order, everything a variable uses has its value first, except around a cycle,
    // where the one not reached yet stands for the cycle's error.
    let mut values: BTreeMap<VariableId, Result<Quantity, ExprError>> = BTreeMap::new();
    for id in order {
        let Some(var) = doc.variable(id) else {
            continue;
        };
        let lookup = |name: &str| {
            let other = doc.variable_named(name)?;
            Some(match values.get(&other) {
                Some(Ok(q)) => Ok(*q),
                Some(Err(e)) if e.0.starts_with("circular") => Err(e.clone()),
                Some(Err(e)) => Err(ExprError(format!("`{name}`: {e}"))),
                None => Err(cycles
                    .get(&other)
                    .cloned()
                    .unwrap_or_else(|| ExprError(format!("`{name}` has no value")))),
            })
        };
        let result = expr::parse(&var.expr)
            .and_then(|e| e.eval(&lookup, doc.units().length))
            .and_then(|q| expr::to_kind(q, var.kind, doc.units().length))
            .map(|v| expr::from_kind(v, var.kind));
        values.insert(id, result);
    }
    values
}

/// Evaluate typed input for a value of `kind`, with the document's variables and units.
pub fn evaluate_text(
    doc: &Document,
    eval: &Evaluation,
    text: &str,
    kind: Kind,
) -> Result<Evaluated, ExprError> {
    let lookup = by_name(doc, &eval.variables);
    expr::evaluate_input(text, kind, doc.units().length, &lookup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::MM_PER_INCH;
    use crate::{Constraint, DVec2, Variable};

    fn var(name: &str, expr: &str, kind: Kind) -> Variable {
        Variable {
            name: name.into(),
            expr: expr.into(),
            kind,
        }
    }

    #[test]
    fn variables_evaluate_in_dependency_order() {
        let mut doc = Document::new();
        let hole = doc
            .add_variable(var("hole", "width / 10", Kind::Length))
            .unwrap();
        let width = doc
            .add_variable(var("width", "120 mm", Kind::Length))
            .unwrap();
        let n = doc.add_variable(var("n", "4", Kind::Number)).unwrap();
        let tilt = doc.add_variable(var("tilt", "30", Kind::Angle)).unwrap();
        let eval = evaluate(&doc);
        assert!(eval.is_ok());
        assert_eq!(eval.value(&doc, hole), Some(Ok(12.0)));
        assert_eq!(eval.value(&doc, width), Some(Ok(120.0)));
        assert_eq!(eval.value(&doc, n), Some(Ok(4.0)));
        assert_eq!(eval.value(&doc, tilt), Some(Ok(30.0)));
    }

    #[test]
    fn cycles_and_errors_are_reported() {
        let mut doc = Document::new();
        let a = doc.add_variable(var("a", "b + 1mm", Kind::Length)).unwrap();
        doc.add_variable(var("b", "a * 2", Kind::Length)).unwrap();
        let c = doc.add_variable(var("c", "a + 1mm", Kind::Length)).unwrap();
        let eval = evaluate(&doc);
        let err = eval.value(&doc, a).unwrap().unwrap_err().0;
        assert!(err.contains("circular reference"), "{err}");
        let err = eval.value(&doc, c).unwrap().unwrap_err().0;
        assert!(err.contains("circular"), "{err}");
        assert!(eval.first_error(&doc).is_some());
    }

    /// A long chain of variables, each using the one before, and a long cycle, evaluate on a
    /// 1 MB stack (#600): the walk keeps its own stack instead of recursing per variable.
    #[test]
    fn long_variable_chains_dont_overflow_the_stack() {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(|| {
                let n = 2000;
                let mut doc = Document::new();
                // Added last-first, so the walk meets each before what it uses.
                let mut last = None;
                for i in (0..n).rev() {
                    let expr = if i == 0 {
                        "1 mm".to_owned()
                    } else {
                        format!("v{} + 1 mm", i - 1)
                    };
                    let id = doc
                        .add_variable(var(&format!("v{i}"), &expr, Kind::Length))
                        .unwrap();
                    last.get_or_insert(id);
                }
                let eval = evaluate(&doc);
                assert!(eval.is_ok(), "{:?}", eval.first_error(&doc));
                assert_eq!(eval.value(&doc, last.unwrap()), Some(Ok(n as f64)));

                // A cycle through every variable: each gets the cycle's error.
                let mut doc = Document::new();
                let ids: Vec<_> = (0..n)
                    .map(|i| {
                        let next = (i + 1) % n;
                        doc.add_variable(var(
                            &format!("c{i}"),
                            &format!("c{next} + 1 mm"),
                            Kind::Length,
                        ))
                        .unwrap()
                    })
                    .collect();
                let eval = evaluate(&doc);
                for id in [ids[0], ids[n / 2], ids[n - 1]] {
                    let e = eval.value(&doc, id).unwrap().unwrap_err().0;
                    assert!(
                        e.starts_with("circular reference: c0 → c1 → "),
                        "{}",
                        &e[..40]
                    );
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// A variable or linked dimension holding hostile text shows an error on that value; the
    /// rest of the drawing still evaluates.
    #[test]
    fn hostile_expressions_are_errors_on_their_value() {
        let mut doc = Document::new();
        let deep = format!("{}1{}", "(".repeat(20_000), ")".repeat(20_000));
        let bad = doc.add_variable(var("bad", &deep, Kind::Length)).unwrap();
        let big = doc
            .add_variable(var("big", "1mm^64 * 1mm^64", Kind::Number))
            .unwrap();
        let ok = doc.add_variable(var("ok", "5'-6", Kind::Length)).unwrap();
        let eval = evaluate(&doc);
        assert!(
            eval.value(&doc, bad)
                .unwrap()
                .unwrap_err()
                .0
                .contains("nests too deeply")
        );
        assert!(
            eval.value(&doc, big)
                .unwrap()
                .unwrap_err()
                .0
                .contains("too large")
        );
        assert_eq!(eval.value(&doc, ok), Some(Ok(66.0 * MM_PER_INCH)));
    }

    #[test]
    fn linked_dimensions_follow_variables() {
        let mut doc = Document::new();
        let p = doc.add_point(DVec2::ZERO);
        let q = doc.add_point(DVec2::new(10.0, 0.0));
        let d = doc
            .add_constraint(Constraint::Distance {
                a: p,
                b: q,
                value: 10.0,
            })
            .unwrap();
        doc.add_variable(var("w", "25 mm", Kind::Length)).unwrap();
        doc.set_expression(d, Some("w * 2".into()));
        let eval = evaluate(&doc);
        assert_eq!(eval.dimensions.get(&d), Some(&Ok(50.0)));
        // Invalid values (negative lengths) are errors.
        doc.set_expression(d, Some("-w".into()));
        assert!(evaluate(&doc).dimensions[&d].is_err());
        // Typed input sees variables; a bare number beside a length is in the drawing's
        // unit, and the stored text says so.
        let r = evaluate_text(&doc, &evaluate(&doc), "w + 1", Kind::Length).unwrap();
        assert_eq!((r.value, r.text.as_str()), (26.0, "w + 1 mm"));
        let r = evaluate_text(&doc, &evaluate(&doc), "w + 1mm", Kind::Length).unwrap();
        assert_eq!((r.value, r.references), (26.0, vec!["w".to_owned()]));
    }

    /// A bare number added to a length variable is in the drawing's unit (#241), and the
    /// stored text carries that unit, so changing the drawing's units keeps the value.
    #[test]
    fn bare_numbers_in_expressions_follow_the_drawing_unit() {
        let mut doc = Document::new();
        let p = doc.add_point(DVec2::ZERO);
        let q = doc.add_point(DVec2::new(10.0, 0.0));
        let d = doc
            .add_constraint(Constraint::Distance {
                a: p,
                b: q,
                value: 10.0,
            })
            .unwrap();
        doc.add_variable(var("spacing", "60 mm", Kind::Length))
            .unwrap();
        doc.set_expression(d, Some("spacing + 60".into()));
        assert_eq!(evaluate(&doc).dimensions.get(&d), Some(&Ok(120.0)));
        // Typed, the unit is written into the stored text...
        let r = evaluate_text(&doc, &evaluate(&doc), "spacing + 60", Kind::Length).unwrap();
        assert_eq!((r.value, r.text.as_str()), (120.0, "spacing + 60 mm"));
        doc.set_expression(d, Some(r.text));
        // ...so in inches the value stays, where the text as typed would follow the unit.
        doc.set_units(crate::Units::architectural());
        assert_eq!(evaluate(&doc).dimensions.get(&d), Some(&Ok(120.0)));
        doc.set_expression(d, Some("spacing + 60".into()));
        assert_eq!(
            evaluate(&doc).dimensions.get(&d),
            Some(&Ok(60.0 + 60.0 * MM_PER_INCH))
        );
        // Typed in an inch drawing, a bare number is inches.
        let r = evaluate_text(&doc, &evaluate(&doc), "spacing + 2", Kind::Length).unwrap();
        assert_eq!(
            (r.value, r.text.as_str()),
            (60.0 + 2.0 * MM_PER_INCH, "spacing + 2 in")
        );
    }

    #[test]
    fn renaming_updates_users_and_removing_checks_them() {
        let mut doc = Document::new();
        let w = doc.add_variable(var("w", "25 mm", Kind::Length)).unwrap();
        let h = doc.add_variable(var("h", "w / 2", Kind::Length)).unwrap();
        doc.rename_variable(w, "width").unwrap();
        assert_eq!(doc.variable(h).unwrap().expr, "width / 2");
        assert!(doc.rename_variable(h, "width").is_err(), "duplicate name");
        assert!(doc.rename_variable(h, "in").is_err(), "reserved");
        assert!(matches!(
            doc.remove_variable(w),
            Err(crate::DocumentError::InUse(_))
        ));
        doc.remove_variable(h).unwrap();
        doc.remove_variable(w).unwrap();
    }

    #[test]
    fn parameter_edits_undo() {
        let mut doc = Document::new();
        let mut history = crate::History::default();
        doc.begin();
        let w = doc.add_variable(var("w", "25 mm", Kind::Length)).unwrap();
        history.push(doc.commit("Add"));
        doc.begin();
        doc.set_variable_expr(w, "30 mm").unwrap();
        doc.set_units(crate::Units::architectural());
        history.push(doc.commit("Edit"));
        assert!(history.undo(&mut doc));
        assert_eq!(doc.variable(w).unwrap().expr, "25 mm");
        assert_eq!(doc.units(), crate::Units::default());
        assert!(history.undo(&mut doc));
        assert!(doc.variable(w).is_none());
    }
}
