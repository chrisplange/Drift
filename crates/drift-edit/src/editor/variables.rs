//! Variables, expressions, drawing rules and units, and variants (options).

use super::*;

impl Editor {
    /// Variable and linked-dimension values.
    pub fn evaluation(&self) -> &Evaluation {
        &self.evaluation
    }

    /// Evaluate typed text as a value of `kind`, with the document's variables and units.
    pub fn evaluate_text(
        &self,
        text: &str,
        kind: Kind,
    ) -> Result<drift_core::expr::Evaluated, EditError> {
        // A leading `=` (as typed while drawing, `=width/2`) is allowed in every field.
        let text = text.trim();
        let text = text.strip_prefix('=').unwrap_or(text);
        params::evaluate_text(&self.doc, &self.evaluation, text, kind)
            .map_err(|e| EditError::Invalid(e.0))
    }

    /// Re-evaluate variables and push linked dimension values into the constraints (inside a
    /// transaction). Fails on any evaluation error.
    pub(crate) fn apply_parameters(&mut self) -> Result<(), EditError> {
        let eval = params::evaluate(&self.doc);
        if let Some(e) = eval.first_error(&self.doc) {
            return Err(EditError::Invalid(e));
        }
        for (id, value) in &eval.dimensions {
            let (Ok(value), Some(c)) = (value, self.doc.constraint(*id).copied()) else {
                continue;
            };
            // (As it is kept: an angle about a point goes round at 360.)
            let now = c.with_value(*value);
            if c.value() != now.value() {
                self.doc
                    .set_constraint(*id, now)
                    .map_err(|e| EditError::Invalid(e.to_string()))?;
                if matches!(now, Constraint::PointAngle { .. }) && !self.doc.is_driven(*id) {
                    self.turned_angles.push(*id);
                    self.turn_side(*id, self.turns_first(*id), true);
                }
            }
        }
        self.apply_wall_thickness()?;
        self.apply_offset_distance()?;
        self.apply_array_amounts()?;
        self.apply_sweep_reveals()?;
        self.apply_opening_sizes()?;
        self.apply_heights()
    }

    /// Apply parameters, solve and commit the open transaction, or roll it back.
    pub(super) fn finish_parameter_edit(
        &mut self,
        label: &str,
        degenerate_before: &[EntityId],
    ) -> Result<(), EditError> {
        match self.settle_parameters(degenerate_before) {
            Ok(()) => {
                // (What is drawn on a linked view's guides may be solved only now.)
                if !self.commit(label) && (self.doc.has_links() || self.doc.has_arrays()) {
                    return Err(self.why_undone());
                }
                Ok(())
            }
            Err(e) => {
                self.doc.rollback();
                self.sync();
                Err(e)
            }
        }
    }

    /// Apply parameters and solve, and say what is wrong with where that left the drawing.
    fn settle_parameters(&mut self, degenerate_before: &[EntityId]) -> Result<(), EditError> {
        let start = self.points_and_circles();
        self.turned_angles.clear();
        self.apply_parameters()?;
        let result = self.solve_parameters(degenerate_before, &start);
        // An angle about a point turned by its second side can turn by its first, where that
        // couldn't be.
        let angles = std::mem::take(&mut self.turned_angles);
        if result.is_ok() || angles.is_empty() {
            return result;
        }
        self.restore_geometry(&start);
        for id in angles {
            self.turn_side(id, true, true);
        }
        self.solve_parameters(degenerate_before, &start)
    }

    /// Solve with the parameters applied, and say what is wrong with where that left the drawing.
    fn solve_parameters(
        &mut self,
        degenerate_before: &[EntityId],
        start: &Geometry,
    ) -> Result<(), EditError> {
        let report = self.solve_commit();
        if self.new_conflicts(&report) {
            Err(EditError::Conflict)
        } else if self.new_degeneracy(degenerate_before) || self.shut_a_side(start) {
            Err(EditError::Degenerate)
        } else {
            Ok(())
        }
    }

    /// Why the commit just refused was undone, from what it said, for an edit that says so
    /// itself.
    pub(super) fn why_undone(&mut self) -> EditError {
        match self.out.notice.take() {
            Some(said) if !said.ends_with(&EditError::Conflict.to_string()) => {
                EditError::Invalid(said)
            }
            _ => EditError::Conflict,
        }
    }

    /// Run `f` in a transaction and finish it as a parameter edit; what `f` gave back.
    pub(super) fn parameter_edit<T>(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Document) -> Result<T, EditError>,
    ) -> Result<T, EditError> {
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        let held_before = self.heights_held();
        self.doc.begin();
        let made = match f(&mut self.doc) {
            Ok(made) => made,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(e);
            }
        };
        self.finish_parameter_edit(label, &degenerate_before)?;
        self.say_heights_held(&held_before);
        Ok(made)
    }

    /// Add a variable from typed text (bare numbers in the document's unit).
    pub fn add_variable(
        &mut self,
        name: &str,
        text: &str,
        kind: Kind,
    ) -> Result<VariableId, EditError> {
        let evaluated = self.evaluate_text(text, kind)?;
        self.parameter_edit("Add variable", |doc| {
            doc.add_variable(Variable {
                name: name.trim().to_owned(),
                expr: evaluated.text,
                kind,
            })
            .map_err(|e| EditError::Invalid(e.to_string()))
        })
    }

    /// Change a variable's expression; everything that uses it updates.
    pub fn set_variable(&mut self, id: VariableId, text: &str) -> Result<(), EditError> {
        let Some(var) = self.doc.variable(id).cloned() else {
            return Err(EditError::Invalid(format!("{id} no longer exists")));
        };
        let evaluated = self.evaluate_text(text, var.kind)?;
        if evaluated.references.contains(&var.name) {
            return Err(EditError::Invalid(format!(
                "`{}` can't use itself",
                var.name
            )));
        }
        let label = format!("Change {}", var.name);
        self.parameter_edit(&label, |doc| {
            doc.set_variable_expr(id, &evaluated.text)
                .map_err(|e| EditError::Invalid(e.to_string()))
        })
    }

    pub fn set_variable_kind(&mut self, id: VariableId, kind: Kind) -> Result<(), EditError> {
        self.parameter_edit("Change variable type", |doc| {
            doc.set_variable_kind(id, kind)
                .map_err(|e| EditError::Invalid(e.to_string()))
        })
    }

    pub fn rename_variable(&mut self, id: VariableId, name: &str) -> Result<(), EditError> {
        self.parameter_edit("Rename variable", |doc| {
            doc.rename_variable(id, name.trim())
                .map_err(|e| EditError::Invalid(e.to_string()))
        })
    }

    pub fn remove_variable(&mut self, id: VariableId) -> Result<(), EditError> {
        self.parameter_edit("Delete variable", |doc| {
            doc.remove_variable(id)
                .map_err(|e| EditError::Invalid(e.to_string()))
        })
    }

    /// True if a variable is a plain value (no references), so a slider can drive it.
    pub fn is_scrubbable(&self, id: VariableId) -> bool {
        self.doc.variable(id).is_some_and(|v| {
            drift_core::expr::parse(&v.expr).is_ok_and(|e| e.identifiers().is_empty())
        })
    }

    /// Set a variable to `value` (in its kind's stored unit) live while a slider is dragged.
    /// The first call opens a transaction that [`end_scrub`](Self::end_scrub) commits.
    /// Returns false (keeping the last good value) if the sketch can't take the value.
    pub fn scrub_variable(&mut self, id: VariableId, value: f64) -> bool {
        let Some(var) = self.doc.variable(id).cloned() else {
            return false;
        };
        if self.scrubbing.is_none() {
            self.doc.begin();
            self.scrubbing = Some(Scrub {
                id,
                curves: self.selection.clone(),
                blocks: self.selected_instances.clone(),
                arrays: self.selected_arrays(),
                open: self.open_array(),
            });
        }
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        let previous = var.expr.clone();
        let shown = self.points_and_circles();
        let literal = scrub_text(self.doc.units(), var.kind, value);
        let solved = self.scrub_afresh(None);
        let _ = self.doc.set_variable_expr(id, &literal);
        let mut ok = self.settle_parameters(&degenerate_before).is_ok();
        // (What follows moves with the slider, not when it is let go.)
        if ok {
            self.follow_offsets();
            self.follow_arrays();
            self.follow_sweeps();
            ok = self.array_refused.take().is_none();
        }
        if !ok {
            self.scrub_afresh(solved);
            let _ = self.doc.set_variable_expr(id, &previous);
            // (From where it was: the try may have left points anywhere.)
            self.restore_geometry(&shown);
            let _ = self.apply_parameters();
            self.solve_commit();
            self.follow_offsets();
            self.follow_arrays();
            self.follow_sweeps();
        }
        self.pick_as_scrub_began();
        self.index.update(&self.doc);
        self.evaluation = params::evaluate(&self.doc);
        ok
    }

    /// Put the drawing back as it was when the slider's drag began, for its next step, with
    /// what was solved where `solved` has it (none: where the last step left it, which is
    /// returned). So an array's copies and an offset's pieces that are gone at one value are
    /// the same ones, with all that is on them, at the next that has them. Only where there
    /// are any: else the steps go on from each other.
    fn scrub_afresh(
        &mut self,
        solved: Option<Vec<(EntityId, EntityKind)>>,
    ) -> Option<Vec<(EntityId, EntityKind)>> {
        if !self.doc.has_arrays() && !self.doc.has_offsets() && !self.doc.has_sweeps() {
            return None;
        }
        let solved = solved.unwrap_or_else(|| {
            (self.doc.entities_touched_in_transaction().into_iter())
                .filter(|id| !self.is_made(*id))
                .filter_map(|id| Some((id, self.doc.get(id)?.kind)))
                .collect()
        });
        self.doc.rollback();
        self.doc.begin();
        for (id, kind) in &solved {
            match kind {
                EntityKind::Point(at) => {
                    let _ = self.doc.set_point(*id, *at);
                }
                EntityKind::Circle { radius, .. } => {
                    let _ = self.doc.set_radius(*id, *radius);
                }
                _ => {}
            }
        }
        Some(solved)
    }

    /// Pick what was picked when the slider's drag began, as far as it is there now, whole
    /// arrays with the copies they have now.
    fn pick_as_scrub_began(&mut self) {
        let Some(s) = &self.scrubbing else { return };
        if !self.doc.has_arrays() {
            return;
        }
        let there = |c: &EntityId| self.doc.contains(*c);
        let curves = s.curves.iter().copied().filter(there).collect();
        let copy = |i: &drift_core::InstanceId| self.doc.instance(*i).is_some();
        let blocks = s.blocks.iter().copied().filter(copy).collect();
        let arrays = s.arrays.clone();
        self.open_array = s.open;
        (self.selection, self.selected_instances) = (curves, blocks);
        for id in arrays {
            self.pick_array(id);
        }
    }

    /// `f`, with what is picked left picked, as far as it is there after: whole arrays with the
    /// copies they have then.
    pub fn keeping_picks<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let (curves, blocks) = (self.selection.clone(), self.selected_instances.clone());
        let (fills, region) = (self.selected_fills.clone(), self.selected_region);
        let (arrays, open) = (self.selected_arrays(), self.open_array());
        let out = f(self);
        let doc = &self.doc;
        self.selection = curves;
        self.selection.retain(|c| doc.contains(*c));
        self.selected_instances = blocks;
        (self.selected_instances).retain(|i| doc.instance(*i).is_some());
        self.selected_fills = fills;
        self.selected_fills.retain(|f| doc.fill(*f).is_some());
        self.selected_region = region;
        self.open_array = open.filter(|id| doc.array(*id).is_some());
        for id in arrays {
            if self.doc.array(id).is_some() {
                self.pick_array(id);
            }
        }
        out
    }

    /// Finish a slider drag as one undo step.
    pub fn end_scrub(&mut self) {
        if let Some(Scrub { id, .. }) = self.scrubbing.take() {
            let name = self
                .doc
                .variable(id)
                .map_or("variable".into(), |v| v.name.clone());
            self.commit(&format!("Change {name}"));
            self.say_heights_held(&[]);
        }
    }

    pub fn is_scrubbing(&self) -> bool {
        self.scrubbing.is_some()
    }

    /// Change the drawing's rules (how areas are found and picked, how fills stack and
    /// follow edits, the gap tolerance), as one undo step.
    pub fn change_rules(&mut self, change: impl FnOnce(&mut drift_core::DrawingRules)) {
        self.change_rules_merging(false, change);
    }

    /// [`Editor::change_rules`], merged into the last step when `continuing`: while one
    /// widget is still being edited (a tolerance dragged or typed), its changes make one step.
    pub fn change_rules_merging(
        &mut self,
        continuing: bool,
        change: impl FnOnce(&mut drift_core::DrawingRules),
    ) {
        const LABEL: &str = "Change drawing settings";
        let mut rules = self.doc.rules();
        change(&mut rules);
        if rules == self.doc.rules() {
            return;
        }
        self.doc.begin();
        self.doc.set_rules(rules);
        let tx = self.doc.commit(LABEL);
        if continuing && self.history.undo_label() == Some(LABEL) {
            self.history.merge_into_last(tx);
        } else {
            self.history.push(tx);
        }
        self.sync();
    }

    pub fn set_units(&mut self, units: Units) {
        self.doc.begin();
        self.doc.set_units(units);
        self.commit("Change units");
    }

    /// Save the current state as a new option: the variable values, or with `whole`, a copy
    /// of the whole sketch. One undo step.
    pub fn save_option(&mut self, name: &str, whole: bool) -> VariantId {
        let name = name.trim();
        let option = if whole {
            Variant::sketch(name, &self.doc)
        } else {
            Variant::values(name, self.current_values())
        };
        self.doc.begin();
        let id = self.doc.add_variant(option);
        self.commit("Save option");
        id
    }

    /// Save the current variable values as a new option.
    #[cfg(any(test, feature = "test-support"))]
    pub fn save_variant(&mut self, name: &str) -> VariantId {
        self.save_option(name, false)
    }

    pub(super) fn current_values(&self) -> BTreeMap<VariableId, String> {
        self.doc
            .variables()
            .map(|(id, v)| (id, v.expr.clone()))
            .collect()
    }

    /// Store the current state in an option: its values, or the whole sketch for a
    /// whole-sketch option. One undo step.
    pub fn update_variant(&mut self, id: VariantId) {
        let Some(old) = self.doc.variant(id).cloned() else {
            return;
        };
        let option = if old.is_sketch() {
            Variant::sketch(old.name, &self.doc)
        } else {
            Variant::values(old.name, self.current_values())
        };
        self.doc.begin();
        self.doc.set_variant(id, option);
        self.commit("Update option");
    }

    pub fn rename_variant(&mut self, id: VariantId, name: &str) {
        let Some(mut variant) = self.doc.variant(id).cloned() else {
            return;
        };
        variant.name = name.trim().to_owned();
        self.doc.begin();
        self.doc.set_variant(id, variant);
        self.commit("Rename option");
    }

    pub fn remove_variant(&mut self, id: VariantId) {
        self.doc.begin();
        self.doc.remove_variant(id);
        self.commit("Delete option");
    }

    /// Apply an option (one undo step): its variable values (refused if the sketch can't
    /// take them), or the whole sketch it holds.
    pub fn apply_variant(&mut self, id: VariantId) -> Result<(), EditError> {
        let Some(variant) = self.doc.variant(id).cloned() else {
            return Err(EditError::Invalid(format!("{id} no longer exists")));
        };
        let label = format!("Apply {}", variant.name);
        if let Some(sketch) = &variant.sketch {
            self.doc.begin();
            self.doc.restore_sketch(sketch);
            let unlinked = self.unlink_lost_heights();
            self.selection.clear();
            self.selected_midpoints.clear();
            self.selected_instances.clear();
            self.selected_fills.clear();
            // (Its rooms are where it had them: they are followed from here on, however late.)
            self.note_rooms();
            if !self.commit(&label) {
                self.note_rooms();
                return Err(EditError::Conflict);
            }
            if let Some(said) = unlinked {
                self.out.inform(said);
            }
            return Ok(());
        }
        self.parameter_edit(&label, |doc| {
            for (var, expr) in &variant.values {
                if doc.variable(*var).is_some() {
                    doc.set_variable_expr(*var, expr)
                        .map_err(|e| EditError::Invalid(e.to_string()))?;
                }
            }
            Ok(())
        })
    }

    /// The option the drawing is in: the values option whose values match the current
    /// variables, or the whole-sketch option the sketch is the same as.
    pub fn active_variant(&self) -> Option<VariantId> {
        let revision = self.doc.revision();
        if let Some((r, active)) = self.active_option.get()
            && r == revision
        {
            return active;
        }
        let active = self.doc.variants().find_map(|(id, v)| {
            let matches = match &v.sketch {
                Some(sketch) => self.doc.same_sketch(sketch),
                None => {
                    !v.values.is_empty()
                        && v.values
                            .iter()
                            .all(|(var, e)| self.doc.variable(*var).is_none_or(|x| x.expr == *e))
                }
            };
            matches.then_some(id)
        });
        self.active_option.set(Some((revision, active)));
        active
    }

    /// An option's geometry, for drawing it as a ghost: a whole-sketch option's curves, or
    /// the sketch solved with a values option's values (on a copy).
    pub fn variant_geometry(&self, id: VariantId) -> Option<Vec<SketchItem>> {
        let variant = self.doc.variant(id)?;
        let curves = |doc: &Document| -> Vec<SketchItem> {
            doc.iter()
                .filter(|(_, e)| !e.kind.is_point() && e.style != LineKind::Construction)
                .filter_map(|(id, _)| doc.shape(id))
                .map(SketchItem::new)
                .collect()
        };
        if let Some(sketch) = &variant.sketch {
            return Some(curves(sketch));
        }
        let mut copy = Editor {
            doc: self.doc.sketch_copy(),
            ..Default::default()
        };
        copy.doc.begin();
        for (var, expr) in &variant.values {
            let _ = copy.doc.set_variable_expr(*var, expr);
        }
        copy.apply_parameters().ok()?;
        let report = copy.solve_commit();
        copy.follow_links();
        report.converged.then(|| curves(&copy.doc))
    }
}

/// What a slider writes for `value` (a `kind` in its stored unit): as the drawing shows it,
/// `5'-2"` in feet and inches, when that is the value (the slider stops at round numbers of
/// what is shown, and a value within rounding of zero is zero), else the value exactly
/// ([`Units::literal`](drift_core::units::Units::literal)). Never float noise (#742).
fn scrub_text(units: drift_core::units::Units, kind: Kind, value: f64) -> String {
    let shown = units.format(kind, value);
    let none = |_: &str| None;
    match drift_core::expr::evaluate_input(&shown, kind, units.length, &none) {
        Ok(e) if (e.value - value).abs() <= 1e-9 * value.abs().max(1.0) => e.text,
        _ => units.literal(kind, value),
    }
}
