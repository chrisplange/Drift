//! `dim plan` and `dim bed`: the dimensions of a floor plan, put in once all else is drawn.

use drift_core::{Constraint, ConstraintId};

use super::*;
use crate::agent::clear_spot;
use crate::agent::plan_dims::{self, Compass};

/// A size of its own that a room or a wall was drawn with, as a dimension that drives it.
pub(super) struct OwnSize {
    /// The room's or wall's name.
    of: String,
    id: String,
}

/// Plan dimensions waiting for the rest of the script.
#[derive(Default)]
pub(super) struct WaitingDims {
    /// The rows outside: the statement that asks and its line, and the sides.
    plan: Vec<([usize; 2], Vec<Compass>)>,
    /// The rooms' sizes: the statement and its line, the room and its outline as it was then.
    rooms: Vec<([usize; 2], Path, Vec<DVec2>)>,
}

/// How plan dimensions are drawn, whatever the drawing's own style: with ticks, and the
/// number over its line.
fn drawn_as(mut d: Value) -> Value {
    let (arrows, _) = plan_dims::drawn_as();
    d["arrows"] = json!(arrows.key());
    d["text_at"] = json!("above");
    d
}

impl Runner<'_> {
    /// Note the dimensions a room or a wall was given for its sizes.
    pub(super) fn note_sizes(&mut self, added: &Value) {
        let Some(of) = &self.sizing else { return };
        let ids = added["added"].as_array().into_iter().flatten();
        let own = ids.filter_map(|d| d["id"].as_str()).map(|id| OwnSize {
            of: of.clone(),
            id: id.to_owned(),
        });
        self.own_sizes.extend(own);
    }

    pub(super) fn dim_plan(&mut self, line: usize, sides: &[Compass]) -> R<()> {
        if self.objs.contains_key("plan") {
            return Err(
                "`dim plan` dimensions the whole plan, but something here is called plan: give \
                 that another name"
                    .into(),
            );
        }
        self.dims_later
            .plan
            .push(([self.step, line], sides.to_vec()));
        Ok(())
    }

    pub(super) fn dim_room(&mut self, line: usize, of: &Path) -> R<()> {
        match self.resolve(of) {
            Ok(Target::Area(outline)) if self.rooms.contains(&of.root) => {
                // (Said twice, it is once.)
                if !(self.dims_later.rooms.iter()).any(|(_, o, _)| o.root == of.root) {
                    self.dims_later
                        .rooms
                        .push(([self.step, line], of.clone(), outline));
                }
                Ok(())
            }
            Err(e) => Err(e),
            _ => Err(format!(
                "a dimension needs `= <value>`, or `ref` to show it only (write it as: \
                 dim {of} = 3.6 m); without either, `dim` takes a room, or `plan`"
            )),
        }
    }

    /// Put the plan's dimensions in. (While some are put in,
    /// [`step`](Self::step) is the statement that asked.)
    pub fn place_dims(&mut self) -> R<()> {
        let later = std::mem::take(&mut self.dims_later);
        self.sizing = None;
        // Whether rows say how far across (and up) the plan's parts are.
        let mut said = [false; 2];
        for ([step, line], sides) in later.plan {
            self.step = step;
            let of = self.plan_rows(line, &sides)?;
            said = [said[0] || of[0], said[1] || of[1]];
        }
        let mut shown = Vec::new();
        for ([step, line], of, outline) in later.rooms {
            self.step = step;
            shown.extend(self.room_sizes(line, &of, outline)?);
        }
        // The rooms' and walls' own sizes that way are what the rows say.
        let hide: Vec<String> = (self.own_sizes.iter())
            .filter(|o| !shown.contains(&o.id))
            .filter(|o| {
                self.size_at(&o.id).is_some_and(|(_, run, _)| {
                    (said[0] && run.y.abs() <= 1e-3) || (said[1] && run.x.abs() <= 1e-3)
                })
            })
            .map(|o| o.id.clone())
            .collect();
        for id in hide {
            self.exec("set_dimension", json!({ "id": id, "hidden": true }))?;
        }
        Ok(())
    }

    /// A distance's value, how it runs, and the middle of what it measures.
    fn size_at(&self, id: &str) -> Option<(f64, DVec2, DVec2)> {
        let id = ConstraintId(id.strip_prefix('c')?.parse().ok()?);
        let c = self.doc().constraint(id)?;
        let (from, value) = match *c {
            Constraint::Distance { a, value, .. }
            | Constraint::HorizontalDistance { a, value, .. }
            | Constraint::VerticalDistance { a, value, .. } => (a, value),
            // (A room beside another: from its corner to the wall between them.)
            Constraint::PointLineDistance { point, value, .. } => (point, value),
            _ => return None,
        };
        let middle = drift_edit::labels::dimension_anchor(self.doc(), c)?;
        // (A line stands for its middle.)
        let from = self.doc().ref_point(from)?;
        Some((value, (middle - from) * 2.0, middle))
    }

    /// Put rows on some sides. Returns whether they measure across, and up.
    fn plan_rows(&mut self, line: usize, sides: &[Compass]) -> R<[bool; 2]> {
        let now: BTreeSet<_> = self.doc().walls().map(|(id, _)| id).collect();
        let made: BTreeSet<_> = now.difference(&self.walls_before).copied().collect();
        let rows = plan_dims::rows(&self.s.editor, &made, sides);
        if rows.askew {
            self.note(
                line,
                "some outside walls are curved or at an angle: `dim plan` measures across and up \
                 between corners, and not along those"
                    .into(),
            );
        }
        if rows.sides.is_empty() {
            return Err(if now.is_empty() {
                "there are no walls to dimension: `dim plan` goes round a plan's outside walls \
                 (`room … walls`, `wall`)"
            } else {
                "`dim plan` found no outside of a building to dimension: its walls need to go all \
                 the way round, level and plumb"
            }
            .into());
        }
        let style = self.doc().draft_style();
        if style.brackets {
            self.note(
                line,
                "the rows' numbers are in brackets, as this drawing has its reference dimensions: \
                 turn that off in Drawing settings, Drafting, Values, or use the Architectural style"
                    .into(),
            );
        }
        // Sizes the walls had before this script, which it leaves as they are.
        let own: BTreeSet<&str> = self.own_sizes.iter().map(|o| o.id.as_str()).collect();
        let others: Vec<String> = (rows.sizes.iter())
            .map(ConstraintId::to_string)
            .filter(|id| !own.contains(id.as_str()))
            .collect();
        if !others.is_empty() {
            self.note(
                line,
                format!(
                    "the walls have sizes from before that still show ({}), and may be in the rows' \
                     way: `set_dimension` with `hidden` hides one, and it still drives",
                    others.join(", ")
                ),
            );
        }
        let mut said = [false; 2];
        for side in rows.sides {
            let name = side.side.name();
            let same =
                |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() <= 1.0 && (a[1] - b[1]).abs() <= 1.0;
            // What is there of rows is these (but for what goes in only where there is room,
            // which another scale changes), or was made before the plan changed: then none
            // go in, as they would be among the old ones.
            if !side.there.is_empty() {
                let mut now: Vec<([f64; 2], bool)> = (side.dims.iter().map(|d| (d.span, d.slight)))
                    .chain(side.left_out.iter().map(|s| (*s, true)))
                    .collect();
                // (Two rows may measure one place: each there stands for one.)
                let known = (side.there.iter()).all(|(_, s)| {
                    let k = now.iter().position(|(n, _)| same(*s, *n));
                    k.map(|k| now.remove(k)).is_some()
                });
                if known && now.iter().all(|(_, slight)| *slight) {
                    said[usize::from(!side.side.level())] = true;
                    continue;
                }
                let ids: Vec<String> = side.there.iter().map(|(id, _)| id.to_string()).collect();
                self.note(
                    line,
                    format!(
                        "the {name} side has rows from before the plan changed ({}), so none were \
                         added there: delete them all and say `dim plan {name}` for new ones",
                        ids.join(", ")
                    ),
                );
                continue;
            }
            if side.open {
                self.note(
                    line,
                    format!(
                        "the {name} side has no overall size: the building ends there in something \
                         that isn't a corner to measure to"
                    ),
                );
            }
            said[usize::from(!side.side.level())] |= !side.dims.is_empty();
            let kind = if side.side.level() {
                "horizontal"
            } else {
                "vertical"
            };
            let dims: Vec<Value> = (side.dims.iter())
                .map(|d| {
                    let mut v = drawn_as(json!({
                        "type": kind, "a": s(d.a), "b": s(d.b), "driven": true,
                        "label_offset": xy(d.offset),
                    }));
                    if d.starts != [None, None] {
                        v["extension_starts"] = json!(d.starts);
                    }
                    if let Some(at) = d.spot {
                        v["label_spot"] = xy(at);
                    }
                    v
                })
                .collect();
            if !dims.is_empty() {
                self.dims(dims)?;
            }
        }
        Ok(said)
    }

    /// A room's clear width and depth, inside it. Returns those of its own sizes that now
    /// show them.
    fn room_sizes(&mut self, line: usize, of: &Path, outline: Vec<DVec2>) -> R<Vec<String>> {
        let room = self.room_now(of, outline);
        let [sw, se, _, nw] = match (&room.outline[..], room.trims.is_empty()) {
            ([a, b, c, d], true) => [*a, *b, *c, *d],
            _ => {
                self.note(
                    line,
                    format!("{of} has been trimmed, so its width and depth weren't dimensioned"),
                );
                return Ok(Vec::new());
            }
        };
        let height = self.doc().draft_style().text_world_height();
        let mut shown = Vec::new();
        let mut placed: Vec<clear_spot::Band> = Vec::new();
        for (a, b, level) in [(sw, se, true), (sw, nw, false)] {
            let d = b - a;
            let straight = if level { d.y } else { d.x }.abs() <= 1e-3;
            if !straight {
                self.note(
                    line,
                    format!("{of} isn't square to the drawing, so it wasn't dimensioned"),
                );
                return Ok(shown);
            }
            let (Some(p), Some(q)) = (self.corner_near(a), self.corner_near(b)) else {
                self.note(
                    line,
                    format!("{of} has a corner cut away, so a size of it wasn't dimensioned"),
                );
                continue;
            };
            let wide = plan_dims::number_width(self.doc(), d.length(), true);
            let band = clear_spot::clear_band(
                &self.s.editor,
                &room,
                &placed,
                level,
                height,
                wide + height,
            );
            let Some(band) = band else {
                self.note(
                    line,
                    format!(
                        "{of} is too small to show its {} inside it at this scale",
                        if level { "width" } else { "depth" }
                    ),
                );
                continue;
            };
            let at = band.at;
            self.dim_bands.push(band.outline.clone());
            placed.push(band);
            let to = |anchor: DVec2| {
                if level {
                    DVec2::new(0.0, at - anchor.y)
                } else {
                    DVec2::new(at - anchor.x, 0.0)
                }
            };
            // Its own size, where that is this one: it can be typed into to change the room.
            let own = (self.own_sizes.iter().filter(|o| o.of == of.root)).find_map(|o| {
                let (value, run, middle) = self.size_at(&o.id)?;
                let along = if level { run.y } else { run.x }.abs() <= 1e-3;
                let is = along && (value - d.length()).abs() <= 0.01;
                is.then(|| (o.id.clone(), middle))
            });
            if let Some((id, anchor)) = own {
                self.exec(
                    "set_dimension",
                    drawn_as(json!({ "id": id, "hidden": false, "label_offset": xy(to(anchor)) })),
                )?;
                shown.push(id);
            } else {
                let kind = if level { "horizontal" } else { "vertical" };
                self.dims(vec![drawn_as(json!({
                    "type": kind, "a": s(p), "b": s(q), "driven": true,
                    "label_offset": xy(to((a + b) / 2.0)),
                }))])?;
            }
        }
        Ok(shown)
    }

    /// The point of a wall or a line that is at a place.
    fn corner_near(&self, p: DVec2) -> Option<EntityId> {
        let doc = self.doc();
        let walls = (doc.walls()).flat_map(|(_, w)| w.made.points.values().copied());
        let lines = (doc.iter())
            .filter(|(_, e)| e.kind.is_point())
            .map(|(id, _)| id);
        walls
            .chain(lines)
            .find(|id| doc.point(*id).is_ok_and(|q| q.distance(p) <= 0.01))
    }
}
