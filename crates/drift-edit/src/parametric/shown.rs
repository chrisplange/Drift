//! Yes/no values of a parametric block, and what they show (#820).
//!
//! A curve or a fill can be shown by a yes/no variable: "shown when Knob", or "shown when
//! not Open". The condition is set on ordinary geometry (before Make block, or while a block
//! is edited in place) and does nothing there; a block made of it keeps it, and each copy
//! then draws only what its values show. Hiding comes after the solve: the block is solved
//! the same whatever is hidden.

use drift_core::FillId;

use super::*;

/// What "Shown when" says for the picked curves and fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickedShown {
    /// The first one's condition (none: always shown).
    pub when: Option<ShownWhen>,
    /// They don't all have the same.
    pub mixed: bool,
    /// How many curves and fills are picked.
    pub count: usize,
}

impl Editor {
    /// The drawing's yes/no variables, by name. While a block is edited in place, the
    /// block's are among them.
    pub fn yes_no_variables(&self) -> Vec<(VariableId, String)> {
        let mut out: Vec<(VariableId, String)> = self
            .doc
            .variables()
            .filter(|(_, v)| v.kind == Kind::YesNo)
            .map(|(id, v)| (id, v.name.clone()))
            .collect();
        out.sort_by_key(|a| a.1.to_lowercase());
        out
    }

    /// The picked curves (not the points they stand on) and fills: what a yes/no value of a
    /// block made of them can show.
    fn picked_showable(&self) -> (Vec<EntityId>, Vec<FillId>) {
        (self.picked_showable_curves(), self.picked_showable_fills())
    }

    /// See [`picked_showable`](Self::picked_showable).
    fn picked_showable_curves(&self) -> Vec<EntityId> {
        let on_curves = self.doc.defining_points(
            self.selection
                .iter()
                .copied()
                .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point())),
        );
        self.selection
            .iter()
            .copied()
            .filter(|id| self.doc.get(*id).is_some() && !on_curves.contains(id))
            .filter(|id| !is_reference(&self.doc, *id))
            .collect()
    }

    /// See [`picked_showable`](Self::picked_showable).
    fn picked_showable_fills(&self) -> Vec<FillId> {
        self.selected_fills
            .iter()
            .copied()
            .filter(|f| self.doc.fill(*f).is_some())
            .collect()
    }

    /// When a block shows the picked curves and fills (`None`: none are picked).
    pub fn picked_shown_when(&self) -> Option<PickedShown> {
        self.picked_shown_with(self.picked_curves_shown())
    }

    /// When a block shows the picked curves (`None`: none are picked). It depends only on
    /// what is picked and the drawing's make-up apart from its fills
    /// ([`Document::make_up`](drift_core::Document::make_up)): with tens of thousands of
    /// curves picked, the Inspector keeps it from frame to frame (#253).
    pub fn picked_curves_shown(&self) -> Option<PickedShown> {
        let curves = self.picked_showable_curves();
        self.shown_of(curves.iter().map(|id| self.doc.shown_when(*id)), None)
    }

    /// [`picked_shown_when`](Self::picked_shown_when), given what it is for the picked curves
    /// alone ([`picked_curves_shown`](Self::picked_curves_shown)).
    pub fn picked_shown_with(&self, curves: Option<PickedShown>) -> Option<PickedShown> {
        let fills = self.picked_showable_fills();
        self.shown_of(
            fills
                .iter()
                .map(|f| self.doc.fill(*f).and_then(|f| f.shown)),
            curves,
        )
    }

    /// What "Shown when" says for things with the conditions `whens`, after those `before`
    /// is of. (One by a variable that is gone, or no longer yes/no, says nothing.)
    fn shown_of(
        &self,
        whens: impl Iterator<Item = Option<ShownWhen>>,
        before: Option<PickedShown>,
    ) -> Option<PickedShown> {
        whens
            .map(|s| {
                s.filter(|s| {
                    self.doc
                        .variable(s.variable)
                        .is_some_and(|v| v.kind == Kind::YesNo)
                })
            })
            .fold(before, |so_far, when| {
                Some(match so_far {
                    None => PickedShown {
                        when,
                        mixed: false,
                        count: 1,
                    },
                    Some(s) => PickedShown {
                        when: s.when,
                        mixed: s.mixed || s.when != when,
                        count: s.count + 1,
                    },
                })
            })
    }

    /// Say when a block shows the picked curves and fills (`None`: always). One undo step.
    pub fn set_picked_shown_when(&mut self, when: Option<ShownWhen>) -> Result<(), EditError> {
        if let Some(s) = when
            && !self
                .doc
                .variable(s.variable)
                .is_some_and(|v| v.kind == Kind::YesNo)
        {
            return Err(EditError::Invalid("that isn't a yes/no value".into()));
        }
        let (curves, fills) = self.picked_showable();
        if curves.is_empty() && fills.is_empty() {
            return Err(EditError::Invalid(
                "pick the curves or fills to show".into(),
            ));
        }
        self.doc.begin();
        self.write_shown_when(&curves, &fills, when);
        self.commit("Shown when");
        Ok(())
    }

    /// Make a yes/no variable called `name` (ticked) and show the picked curves and fills
    /// by it (`is`: while it is ticked; else while it isn't). One undo step.
    pub fn show_picked_by_new(&mut self, name: &str, is: bool) -> Result<VariableId, EditError> {
        let (curves, fills) = self.picked_showable();
        if curves.is_empty() && fills.is_empty() {
            return Err(EditError::Invalid(
                "pick the curves or fills to show".into(),
            ));
        }
        self.doc.begin();
        let variable = match self.doc.add_variable(Variable {
            name: name.trim().to_owned(),
            expr: "1".into(),
            kind: Kind::YesNo,
        }) {
            Ok(v) => v,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(EditError::Invalid(e.to_string()));
            }
        };
        self.write_shown_when(&curves, &fills, Some(ShownWhen { variable, is }));
        self.commit("Shown when");
        Ok(variable)
    }

    fn write_shown_when(&mut self, curves: &[EntityId], fills: &[FillId], when: Option<ShownWhen>) {
        for id in curves {
            self.doc.set_shown_when(*id, when);
        }
        for id in fills {
            if let Some(f) = self.doc.fill(*id).cloned() {
                self.doc.set_fill(*id, Fill { shown: when, ..f });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::InstanceId;

    /// A cabinet door 600 × 400 with a knob (a circle) on it, each filled: the editor, the
    /// door's lines and the knob.
    fn door() -> (Editor, Vec<EntityId>, EntityId) {
        let mut ed = Editor::new(Document::new());
        ed.doc.begin();
        let p = [(0.0, 0.0), (600.0, 0.0), (600.0, 400.0), (0.0, 400.0)]
            .map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
        let lines: Vec<EntityId> = (0..4)
            .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        let c = ed.doc.add_point(DVec2::new(500.0, 200.0));
        let knob = ed.doc.add_circle(c, 30.0).unwrap();
        ed.commit("Door");
        (ed, lines, knob)
    }

    /// The door as a block with a yes/no value `Knob` that shows its knob: the editor, a
    /// copy, a second copy and the variable (the block's).
    fn knob_door(fills: bool) -> (Editor, InstanceId, InstanceId, VariableId) {
        let (mut ed, lines, knob) = door();
        if fills {
            ed.add_fill_at(DVec2::new(100.0, 100.0)).expect("the panel");
            ed.add_fill_at(DVec2::new(500.0, 200.0)).expect("the knob");
            ed.selected_fills.clear();
        }
        ed.selection = [knob].into();
        ed.show_picked_by_new("Knob", true).unwrap();
        ed.selection = lines.iter().copied().chain([knob]).collect();
        let first = ed.make_block("Door").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        ed.place_instance(block, DVec2::new(5000.0, 0.0), 0.0, false);
        let second = *ed.selected_instances.iter().next().unwrap();
        let knob = ed.copy_values()[0].variable;
        (ed, first, second, knob)
    }

    fn circles(ed: &Editor, copy: InstanceId) -> usize {
        ed.doc
            .instance_shown(copy)
            .iter()
            .filter(|i| matches!(i.shape, Shape::Circle { .. }))
            .count()
    }

    /// #820: a yes/no value shows part of a block; unticked on one copy, that copy alone
    /// loses the part, and nothing else of it moves.
    #[test]
    fn a_yes_no_value_hides_part_of_one_copy() {
        let (mut ed, first, second, knob) = knob_door(false);
        let block = ed.doc.instance(first).unwrap().block;
        let b = ed.doc.block(block).unwrap();
        assert!(
            b.is_parametric(),
            "a condition alone makes a block parametric"
        );
        assert!(ed.doc.variable_named("Knob").is_none(), "the block's now");
        let values = ed.copy_values();
        assert_eq!(values.len(), 1);
        assert_eq!(
            (values[0].name.as_str(), values[0].kind),
            ("Knob", Kind::YesNo)
        );
        assert_eq!(values[0].value, Some(1.0));
        assert_eq!((circles(&ed, first), circles(&ed, second)), (1, 1));

        ed.selected_instances = [second].into();
        ed.set_copy_value(knob, "no").unwrap();
        assert_eq!((circles(&ed, first), circles(&ed, second)), (1, 0));
        // Curve for curve with the block still: the knob keeps its place, marked.
        assert_eq!(ed.doc.instance_items(second).len(), 5);
        assert_eq!(ed.doc.instance_shown(second).len(), 4);
        assert_eq!(ed.copy_values()[0].value, Some(0.0));
        assert!(ed.copy_values()[0].own);
        // Not picked or snapped to where the knob was.
        let at = DVec2::new(5000.0 + 200.0 + 30.0, 0.0);
        assert!(
            ed.doc
                .instance_shown(second)
                .iter()
                .all(|i| drift_geom::distance(&i.shape, at) > 1.0)
        );
        // Ticked again (any of the words): the block as drawn, with no values of its own.
        ed.set_copy_value(knob, "Yes").unwrap();
        assert_eq!(circles(&ed, second), 1);
        assert_eq!(ed.doc.instance(second).unwrap().set, AS_DRAWN);
        ed.undo();
        assert_eq!(circles(&ed, second), 0);
        // Exploded, a copy is what it shows.
        ed.explode_selected();
        assert_eq!(
            ed.selection
                .iter()
                .filter(|id| matches!(
                    ed.doc.get(**id).unwrap().kind,
                    drift_core::EntityKind::Circle { .. }
                ))
                .count(),
            0
        );
        assert_eq!(ed.doc.shown_whens().count(), 0);
    }

    /// #820: a dimension on a copy's curve goes when the copy's values hide the curve (as
    /// one on a curve taken out of the block does), and it is said; undo brings it back.
    #[test]
    fn a_dimension_on_what_a_copy_hides_goes_and_is_said() {
        use drift_core::{BlockRef, BlockSpot, Constraint};
        let (mut ed, _, second, knob) = knob_door(false);
        let block = ed.doc.instance(second).unwrap().block;
        let curve = ed.doc.block(block).unwrap().curve_id(4);
        let circle = ed
            .doc
            .block_ref(BlockRef {
                copy: second,
                curve,
                spot: BlockSpot::Curve,
            })
            .expect("the copy's knob");
        ed.add_dimension(
            Constraint::Radius {
                curve: circle,
                value: 30.0,
            },
            None,
        )
        .expect("a dimension on the copy's knob");
        assert_eq!(ed.doc.constraint_count(), 1);
        ed.selection.clear();
        ed.selected_instances = [second].into();
        ed.out.info = None;
        ed.set_copy_value(knob, "no").unwrap();
        assert_eq!(ed.doc.constraint_count(), 0);
        assert!(
            ed.out
                .info
                .as_deref()
                .is_some_and(|t| t.contains("1 dimension measured")),
            "{:?}",
            ed.out.info
        );
        ed.undo();
        assert_eq!(ed.doc.constraint_count(), 1);
    }

    /// #820: a duplicate in the same drawing is shown by the same value; pasted into
    /// another drawing (where that variable is another, or none) it is always shown.
    #[test]
    fn a_condition_follows_a_duplicate_and_not_a_paste_elsewhere() {
        let (mut ed, _, knob) = door();
        ed.add_fill_at(DVec2::new(500.0, 200.0)).expect("the knob");
        ed.selected_fills = ed.doc.fills().map(|(id, _)| id).collect();
        ed.selection = [knob].into();
        let value = ed.show_picked_by_new("Knob", true).unwrap();
        let when = Some(ShownWhen {
            variable: value,
            is: true,
        });
        let text = ed.copy_selection().expect("copied");
        assert!(ed.duplicate_selection() > 0);
        let shown = |ed: &Editor| -> (Vec<Option<ShownWhen>>, Vec<Option<ShownWhen>>) {
            (
                ed.doc
                    .iter()
                    .filter(|(_, e)| matches!(e.kind, drift_core::EntityKind::Circle { .. }))
                    .map(|(id, _)| ed.doc.shown_when(id))
                    .collect(),
                ed.doc.fills().map(|(_, f)| f.shown).collect(),
            )
        };
        assert_eq!(shown(&ed), (vec![when, when], vec![when, when]));
        // Another drawing, whose first variable is something else.
        let mut other = Editor::new(Document::new());
        other.add_variable("Open", "yes", Kind::YesNo).unwrap();
        other.paste(&text, None).unwrap();
        assert_eq!(shown(&other), (vec![None], vec![None]));
    }

    /// #820: a fill goes with its outline: the knob's fill hides with the knob, and the
    /// panel's then covers where the knob was.
    #[test]
    fn a_hidden_curve_takes_its_fill_and_bounds_none() {
        let (mut ed, first, second, knob) = knob_door(true);
        let fills_of = |ed: &mut Editor, copy: InstanceId| -> Vec<(usize, usize)> {
            ed.copy_fills()
                .iter()
                .filter(|c| c.instance == copy)
                .map(|c| (c.index, c.region.holes.len()))
                .collect()
        };
        // Shown: the panel's fill has the knob as a hole, and the knob has its own.
        let mut shown = fills_of(&mut ed, first);
        shown.sort_unstable();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown.iter().map(|f| f.1).sum::<usize>(), 1);
        ed.selected_instances = [second].into();
        ed.set_copy_value(knob, "0").unwrap();
        assert_eq!(fills_of(&mut ed, first).len(), 2);
        let hidden = fills_of(&mut ed, second);
        assert_eq!(hidden.len(), 1, "the knob's fill went with it");
        assert_eq!(hidden[0].1, 0, "and the panel's has no hole there");
    }

    /// #820: a condition can be the opposite, a type can say a yes/no value, and Check
    /// types draws each both ways.
    #[test]
    fn types_and_the_opposite_condition() {
        let (mut ed, lines, knob) = door();
        ed.selection = [knob].into();
        let open = ed.show_picked_by_new("Open", false).unwrap();
        assert_eq!(
            ed.picked_shown_when().unwrap().when,
            Some(ShownWhen {
                variable: open,
                is: false
            })
        );
        ed.selection = lines.iter().copied().chain([knob]).collect();
        let s = ed.picked_shown_when().unwrap();
        assert!(s.mixed && s.count == 5);
        let first = ed.make_block("Door").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        let open = ed.copy_values()[0].variable;
        // As drawn Open is ticked: what shows when it isn't is hidden.
        assert_eq!(circles(&ed, first), 0);
        let shut = ed
            .add_type(block, "Shut", &[(open, "no".to_owned())].into())
            .unwrap();
        ed.set_copy_type(Some(shut)).unwrap();
        assert_eq!(circles(&ed, first), 1);
        assert_eq!(ed.doc.block(block).unwrap().sets[&shut].values[&open], "0");
        let check = ed.check_types(block).unwrap();
        assert!(check.problems.is_empty(), "{:?}", check.problems);
        assert!(check.drawn >= 2);
    }

    /// #820: editing the block shows all of it, with its conditions; finishing with nothing
    /// done leaves it as it was, and a condition taken off there shows the part everywhere.
    #[test]
    fn a_block_edit_keeps_its_conditions() {
        let (mut ed, first, second, knob) = knob_door(true);
        ed.selected_instances = [second].into();
        ed.set_copy_value(knob, "no").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        let before = ed.doc.block(block).unwrap().clone();
        ed.edit_block(second);
        let here = ed
            .doc
            .variable_named("Knob")
            .expect("the block's, while edited");
        let circle = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, drift_core::EntityKind::Circle { .. }))
            .map(|(id, _)| id)
            .expect("all of the block is there to edit");
        assert_eq!(
            ed.doc.shown_when(circle),
            Some(ShownWhen {
                variable: here,
                is: true
            })
        );
        assert_eq!(ed.doc.fills().count(), 2);
        ed.finish_block_edit();
        assert_eq!(ed.doc.block(block).unwrap(), &before);
        assert!(ed.doc.variable_named("Knob").is_none());
        assert_eq!((circles(&ed, first), circles(&ed, second)), (1, 0));

        ed.edit_block(second);
        let circle = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, drift_core::EntityKind::Circle { .. }))
            .map(|(id, _)| id)
            .unwrap();
        ed.selection = [circle].into();
        ed.set_picked_shown_when(None).unwrap();
        ed.finish_block_edit();
        assert_eq!((circles(&ed, first), circles(&ed, second)), (1, 1));
        assert!(!ed.doc.block(block).unwrap().is_parametric());
    }
}
