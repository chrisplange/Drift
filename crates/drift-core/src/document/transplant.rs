//! Copying part of one drawing's sketch into another: curves, their points, and the relations
//! and dimensions wholly among them. How a block's sketch goes into the drawing to be edited
//! in place, and comes back out when editing finishes (#607).

use super::*;

/// What [`Document::transplant`] made of the source's entities and relations, by their ids
/// in the source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transplanted {
    pub entities: BTreeMap<EntityId, EntityId>,
    pub constraints: BTreeMap<ConstraintId, ConstraintId>,
}

fn map_kind(kind: EntityKind, f: impl Fn(EntityId) -> Option<EntityId>) -> Option<EntityKind> {
    Some(match kind {
        EntityKind::Point(p) => EntityKind::Point(p),
        EntityKind::Line { a, b } => EntityKind::Line { a: f(a)?, b: f(b)? },
        EntityKind::Circle { center, radius } => EntityKind::Circle {
            center: f(center)?,
            radius,
        },
        EntityKind::Arc { center, start, end } => EntityKind::Arc {
            center: f(center)?,
            start: f(start)?,
            end: f(end)?,
        },
        EntityKind::Ellipse {
            center,
            major,
            minor,
        } => EntityKind::Ellipse {
            center: f(center)?,
            major: f(major)?,
            minor: f(minor)?,
        },
        EntityKind::Bezier { a, c1, c2, b } => EntityKind::Bezier {
            a: f(a)?,
            c1: f(c1)?,
            c2: f(c2)?,
            b: f(b)?,
        },
        EntityKind::EllipseArc {
            center,
            major,
            minor,
            start,
            end,
        } => EntityKind::EllipseArc {
            center: f(center)?,
            major: f(major)?,
            minor: f(minor)?,
            start: f(start)?,
            end: f(end)?,
        },
    })
}

impl Document {
    /// Copy the entities `ids` of `src` (and the points its curves stand on) into this
    /// drawing, moved by `offset` and put on `layer`, with every relation and dimension of
    /// `src` that relates only those: its value, whether it is driven, where its label and
    /// extension lines sit, its prefix and suffix, and its formula (as text: the variables
    /// it names are the caller's to bring). Entities keep their order. Inside the caller's
    /// transaction.
    pub fn transplant(
        &mut self,
        src: &Document,
        ids: &BTreeSet<EntityId>,
        offset: DVec2,
        layer: LayerId,
    ) -> Transplanted {
        let layer = if self.layers.contains_key(&layer) {
            layer
        } else {
            self.current_layer
        };
        let mut wanted: BTreeSet<EntityId> = ids
            .iter()
            .copied()
            .filter(|id| src.entities.contains_key(id))
            .collect();
        wanted.extend(src.defining_points(ids.iter().copied()));
        let mut out = Transplanted::default();
        // Points first: curves name them.
        for points in [true, false] {
            for id in &wanted {
                let Some(e) = src.entities.get(id) else {
                    continue;
                };
                if e.kind.is_point() != points {
                    continue;
                }
                let kind = match e.kind {
                    EntityKind::Point(p) => Some(EntityKind::Point(p + offset)),
                    kind => map_kind(kind, |p| out.entities.get(&p).copied()),
                };
                let Some(kind) = kind else {
                    continue;
                };
                let new = EntityId(self.next_id);
                self.next_id += 1;
                self.touch(new);
                self.entities.insert(
                    new,
                    Entity {
                        kind,
                        style: e.style,
                        layer,
                        appearance: e.appearance,
                        order: None,
                        figure: None,
                    },
                );
                out.entities.insert(*id, new);
                // (What a block shows it by, as `src` says it: the variable it names is
                // the caller's to map.)
                if let Some(when) = src.shown_when(*id) {
                    self.set_shown_when(new, Some(when));
                }
            }
        }
        for (id, c) in src.constraints.iter() {
            if !c.entities().all(|e| out.entities.contains_key(&e)) {
                continue;
            }
            let mapped = match c.map_entities(|e| out.entities[&e]) {
                Constraint::Fix { point, at } => Constraint::Fix {
                    point,
                    at: at + offset,
                },
                Constraint::FixX { point, x } => Constraint::FixX {
                    point,
                    x: x + offset.x,
                },
                Constraint::FixY { point, y } => Constraint::FixY {
                    point,
                    y: y + offset.y,
                },
                other => other,
            };
            let Ok(new) = self.add_constraint(mapped) else {
                continue;
            };
            out.constraints.insert(*id, new);
            if src.is_driven(*id) {
                let _ = self.set_driven(new, true);
            }
            if let Some(at) = src.placement(*id) {
                let _ = self.set_placement(new, at);
            }
            for (end, start) in src.extension_starts(*id).into_iter().enumerate() {
                if start.is_some() {
                    let _ = self.set_extension_start(new, end, start);
                }
            }
            if let Some(spot) = src.label_spot(*id) {
                let _ = self.set_label_spot(new, Some(spot));
            }
            if let Some(note) = src.dim_note(*id) {
                self.set_dim_note(new, Some(note.clone()));
            }
            if let Some(e) = src.expression(*id) {
                self.set_expression(new, Some(e.to_owned()));
            }
        }
        out
    }

    /// The variables the formulas of `dimensions` name, and those that those variables name
    /// in turn: what a sketch holding these dimensions needs.
    pub fn variables_used_by(
        &self,
        dimensions: impl IntoIterator<Item = ConstraintId>,
    ) -> BTreeSet<VariableId> {
        let mut found = BTreeSet::new();
        let mut todo: Vec<String> = dimensions
            .into_iter()
            .filter_map(|d| self.expressions.get(&d))
            .flat_map(|e| identifiers(e))
            .collect();
        while let Some(name) = todo.pop() {
            let Some(id) = self.variable_named(&name) else {
                continue;
            };
            if found.insert(id)
                && let Some(v) = self.variables.get(&id)
            {
                todo.extend(identifiers(&v.expr));
            }
        }
        found
    }
}

fn identifiers(expr: &str) -> Vec<String> {
    crate::expr::parse(expr)
        .map(|e| e.identifiers().into_iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sketch_goes_into_another_drawing_with_its_relations_and_formulas() {
        let mut src = Document::new();
        let a = src.add_point(DVec2::new(0.0, 0.0));
        let b = src.add_point(DVec2::new(100.0, 0.0));
        let line = src.add_line(a, b).unwrap();
        let lone = src.add_point(DVec2::new(5.0, 5.0));
        let other = src.add_point(DVec2::new(50.0, 50.0));
        src.add_constraint(Constraint::Horizontal { line }).unwrap();
        let d = src
            .add_constraint(Constraint::Distance { a, b, value: 100.0 })
            .unwrap();
        src.set_expression(d, Some("w".into()));
        src.add_constraint(Constraint::Fix {
            point: a,
            at: DVec2::ZERO,
        })
        .unwrap();
        // A relation to something left behind stays behind.
        src.add_constraint(Constraint::HorizontalPoints { a: other, b: lone })
            .unwrap();

        let mut dst = Document::new();
        dst.add_point(DVec2::new(9.0, 9.0));
        let by = DVec2::new(1000.0, 500.0);
        let made = dst.transplant(&src, &[line, lone].into(), by, LayerId::DEFAULT);
        assert_eq!(made.entities.len(), 4, "the line, its points, the lone one");
        assert_eq!(made.constraints.len(), 3);
        assert_eq!(
            dst.shape(made.entities[&line]).unwrap(),
            Shape::Line {
                a: by,
                b: by + DVec2::new(100.0, 0.0)
            }
        );
        assert_eq!(dst.expression(made.constraints[&d]), Some("w"));
        assert!(
            dst.constraints()
                .any(|(_, c)| matches!(c, Constraint::Fix { at, .. } if *at == by))
        );
    }
}
