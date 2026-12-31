//! Build Geometry (walls, and the openings in them) is apart from sketch geometry (#313): it
//! solves only against other Build Geometry. The two never share a point, and no driving
//! relation or dimension names both; a reference dimension may measure between them.
//!
//! The tools and the relation gate ([`Editor::refused_on_walls`]) don't make such ties. What
//! gets past them (a wall made along lines that others still meet, a mirror line, a drawing
//! an older build saved) is cut by [`Editor::cut_ties`], at the end of every edit and on
//! opening a drawing.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use drift_core::{Constraint, EntityId, Owners};

use crate::editor::Editor;

/// Why a relation between a wall and sketch geometry can't drive.
pub const SANDBOX: &str = "Walls and openings relate only to other walls and openings";

/// Said when an edit removed angles about a point ([`Editor::drop_made_angles`]).
pub const ANGLES_GONE: &str = "An angle by three points was removed: walls, offsets and arrays \
                               can't have one";

/// What [`Editor::cut_ties`] cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cut {
    /// Points walls shared with sketch geometry, now two.
    pub points: usize,
    /// Relations removed. (Not one the edit itself inferred, such as a trimmed wall's end
    /// kept on the line that cut it: nothing is lost.)
    pub relations: usize,
    /// Driving dimensions made reference dimensions.
    pub dimensions: usize,
    /// Angles about a point removed ([`Editor::drop_made_angles`]).
    pub angles: usize,
}

impl Cut {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The notice, on opening a drawing or after an edit: "Walls no longer solve with sketch geometry: ...".
    pub fn notice(&self) -> String {
        let count = |n: usize, one: &str, many: &str| match n {
            0 => None,
            1 => Some(format!("1 {one}")),
            n => Some(format!("{n} {many}")),
        };
        if self.points + self.relations + self.dimensions == 0 {
            return ANGLES_GONE.to_owned();
        }
        let parts: Vec<String> = [
            count(self.points, "shared point split", "shared points split"),
            count(self.relations, "relation removed", "relations removed"),
            count(
                self.dimensions,
                "dimension made a reference",
                "dimensions made references",
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        format!(
            "Walls no longer solve with sketch geometry: {}",
            parts.join(", ")
        )
    }
}

/// Whether `c` names both Build Geometry and something else.
fn crosses(owners: &Owners, c: &Constraint) -> bool {
    c.entities().any(|e| owners.build(e)) && c.entities().any(|e| !owners.build(e))
}

impl Editor {
    /// Whether `id` is Build Geometry: a wall's centreline (its curves and points), or what a
    /// wall or an opening makes.
    pub fn is_build(&self, id: EntityId) -> bool {
        self.doc.has_walls() && self.wall_owners().build(id)
    }

    /// Whether `c` would tie Build Geometry to sketch geometry.
    pub(crate) fn crosses_sandbox(&self, c: &Constraint) -> bool {
        self.doc.has_walls() && crosses(&self.wall_owners(), c)
    }

    /// Cut every tie between Build Geometry and sketch geometry, inside the open transaction.
    /// Nothing moves:
    ///
    /// - A point both use becomes two in one place: the wall keeps it and the sketch gets a
    ///   new one. A relation on it goes with the side of what else it names (the wall's, when
    ///   it names nothing else); one that fixes it in place holds both.
    /// - A relation between the two sides is removed, and a driving dimension becomes a
    ///   reference one.
    pub(crate) fn cut_ties(&mut self) -> Cut {
        let mut cut = Cut::default();
        if !self.doc.has_walls() {
            return cut;
        }
        let owners = self.wall_owners();
        let shared = self.shared_with_sketch(&owners);
        let mut split: BTreeMap<EntityId, EntityId> = BTreeMap::new();
        for (point, users) in shared {
            let Some(twin) = self.split_from_wall(point, &users) else {
                continue;
            };
            split.insert(point, twin);
            cut.points += 1;
        }
        if !split.is_empty() {
            self.share_out_relations(&owners, &split);
        }
        let ties: Vec<(drift_core::ConstraintId, bool)> = self
            .doc
            .constraints()
            // (An angle about a point goes altogether: see `drop_made_angles`.)
            .filter(|(_, c)| !matches!(c, Constraint::PointAngle { .. }))
            .filter(|(id, c)| !self.doc.is_driven(*id) && crosses(&owners, c))
            .map(|(id, c)| (id, c.is_dimension()))
            .collect();
        for (id, dimension) in ties {
            if dimension {
                self.doc.set_expression(id, None);
                if self.doc.set_driven(id, true).is_ok() {
                    cut.dimensions += 1;
                    continue;
                }
            }
            if self.doc.constraint_was_before_transaction(id) {
                cut.relations += 1;
            }
            self.doc.remove_constraint(id);
        }
        cut
    }

    /// Remove the angles about a point that name one something makes, or a wall's: a corner made a
    /// wall's end since, an offset's or an array's. The file can't have them (see
    /// `drift_io`'s `point_angles`). How many, of those from before the edit and on sheets.
    pub(crate) fn drop_made_angles(&mut self) -> usize {
        let is = |c: &Constraint| matches!(c, Constraint::PointAngle { .. });
        let on_sheet = |a: &drift_core::SheetAnnotation| {
            let drift_core::SheetAnnotation::Dimension { measure, .. } = a else {
                return None;
            };
            Some(*measure).filter(is)
        };
        let doc = &self.doc;
        let sheets: Vec<_> = (doc.sheets())
            .flat_map(|(s, sheet)| sheet.annotations.iter().map(move |(id, a)| (s, *id, a)))
            .filter_map(|(s, id, a)| Some((s, id, on_sheet(a)?)))
            .collect();
        let own: Vec<_> = doc
            .constraints()
            .filter(|(_, c)| is(c))
            .map(|(id, c)| (id, *c))
            .collect();
        let measured: Vec<_> = doc
            .measurements()
            .filter(|(_, c)| is(c))
            .map(|(id, c)| (id, *c))
            .collect();
        if sheets.is_empty() && own.is_empty() && measured.is_empty() {
            return 0;
        }
        let made = |c: &Constraint| c.entities().any(|e| self.is_build(e) || self.is_made(e));
        let own: Vec<_> = own.into_iter().filter(|(_, c)| made(c)).collect();
        let measured: Vec<_> = measured.into_iter().filter(|(_, c)| made(c)).collect();
        let sheets: Vec<_> = sheets.into_iter().filter(|(.., c)| made(c)).collect();
        let mut gone = 0;
        for (id, _) in own {
            gone += usize::from(self.doc.constraint_was_before_transaction(id));
            self.doc.remove_constraint(id);
        }
        for (id, _) in measured {
            self.doc.remove_measurement(id);
        }
        for (sheet, id, _) in sheets {
            gone += 1;
            self.doc.remove_sheet_annotation(sheet, id);
        }
        gone
    }

    /// [`cut_ties`](Self::cut_ties) in the sketches whole-sketch options hold, inside the open
    /// transaction (opening a drawing: later ones are saved from a sketch already cut).
    pub(crate) fn cut_ties_in_options(&mut self) -> Cut {
        let mut all = Cut::default();
        let options: Vec<_> = self.doc.variants().map(|(id, v)| (id, v.clone())).collect();
        for (id, option) in options {
            let Some(sketch) = option.sketch.as_ref().filter(|s| s.has_walls()) else {
                continue;
            };
            let mut held = Editor::bare(sketch.sketch_copy(), self.prefs.clone());
            held.doc.begin();
            let cut = held.cut_ties();
            let gone = held.drop_made_angles();
            all.angles += gone;
            held.doc.commit("Load");
            if cut.is_empty() && gone == 0 {
                continue;
            }
            all.points += cut.points;
            all.relations += cut.relations;
            all.dimensions += cut.dimensions;
            self.doc
                .set_variant(id, drift_core::Variant::sketch(option.name, &held.doc));
        }
        all
    }

    /// The Build points that sketch curves use too, each with those curves. After an edit
    /// that touched no wall or centreline, only the curves it touched can be new to one.
    fn shared_with_sketch(&self, owners: &Owners) -> BTreeMap<EntityId, Vec<EntityId>> {
        let mut out: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        let mut look = |id: EntityId, kind: &drift_core::EntityKind| {
            // (An offset's pieces and a sweep's follow what they are along, and are never solver
            // unknowns.)
            let follows = owners.offset(id).is_some() || owners.sweep(id).is_some();
            if kind.is_point() || owners.build(id) || follows {
                return;
            }
            let points: BTreeSet<EntityId> = kind.points().filter(|p| owners.build(*p)).collect();
            for p in points {
                out.entry(p).or_default().push(id);
            }
        };
        let touched = self.doc.entities_touched_in_transaction();
        let (walls, paths) = self.doc.walls_and_paths_touched_in_transaction();
        let walls_changed =
            !walls.is_empty() || !paths.is_empty() || touched.iter().any(|id| owners.build(*id));
        if walls_changed || !self.doc.in_transaction() || touched.is_empty() {
            for (id, e) in self.doc.iter() {
                look(id, &e.kind);
            }
        } else {
            for id in touched {
                if let Some(e) = self.doc.get(id) {
                    look(id, &e.kind);
                }
            }
        }
        out
    }

    /// Give the sketch curves `users` a point of their own where `point`, a wall's, is.
    fn split_from_wall(&mut self, point: EntityId, users: &[EntityId]) -> Option<EntityId> {
        let at = self.doc.point(point).ok()?;
        let layer = self.doc.get(*users.first()?)?.layer;
        let twin = self.doc.add_point(at);
        let _ = self.doc.set_entity_layer(twin, layer);
        for &user in users {
            let Some(mut kind) = self.doc.get(user).map(|e| e.kind) else {
                continue;
            };
            kind.replace_point(point, twin);
            // (Exactly: nothing moves, and an arc's ends stay where they are.)
            let _ = self.doc.set_entity_kind_exact(user, kind);
        }
        Some(twin)
    }

    /// Relations on split points (`split`: each wall's point to the sketch's), each to the
    /// side of what else it names.
    fn share_out_relations(&mut self, owners: &Owners, split: &BTreeMap<EntityId, EntityId>) {
        let named: Vec<(drift_core::ConstraintId, Constraint)> = self
            .doc
            .constraints()
            .filter(|(_, c)| c.entities().any(|e| split.contains_key(&e)))
            .map(|(id, c)| (id, *c))
            .collect();
        for (id, c) in named {
            let rest: HashSet<EntityId> = c.entities().filter(|e| !split.contains_key(e)).collect();
            let twin = c.map_entities(|e| split.get(&e).copied().unwrap_or(e));
            if rest.is_empty() {
                if matches!(
                    c,
                    Constraint::Fix { .. } | Constraint::FixX { .. } | Constraint::FixY { .. }
                ) {
                    let _ = self.doc.add_constraint(twin);
                }
            } else if rest.iter().all(|e| !owners.build(*e))
                && self.doc.set_constraint(id, twin).is_err()
            {
                self.doc.remove_constraint(id);
            }
        }
    }
}

#[cfg(test)]
#[path = "sandbox_tests.rs"]
mod tests;
