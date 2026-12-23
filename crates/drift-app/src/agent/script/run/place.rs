//! `place`: copies of blocks, and of the built-in library's pieces by name, put at a point,
//! against a wall, beside another piece or in the middle of a room.

use drift_core::{Bounds, InstanceId};
use drift_edit::library::cabinets::body;

use super::super::parse::{Spot, What};
use super::*;
use crate::agent::{layout, library};

/// A stretch of wall to stand against: its ends, and the way into the room.
struct Stretch {
    ends: [DVec2; 2],
    into: DVec2,
}

/// What `place` says besides where.
pub(super) struct Look<'a> {
    pub angle: Option<&'a Expr>,
    pub mirror: bool,
    pub scale: Option<&'a Expr>,
    pub ty: Option<&'a str>,
    pub values: &'a [(String, Expr)],
}

/// Turned so that its back (+y) is to the wall and its front looks `into` the room.
fn turned_to(into: DVec2) -> f64 {
    let a = into.x.atan2(-into.y).to_degrees();
    if a.abs() < 1e-9 { 0.0 } else { a }
}

impl Runner<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place(
        &mut self,
        ln: usize,
        name: &str,
        what: &What,
        spot: &Spot,
        look: &Look<'_>,
    ) -> R<()> {
        let mut args = json!({ "op": "place", "mirror": look.mirror });
        let entry = match what {
            What::Library(text) => {
                let e = library::find(text, self.doc().units().length.is_metric())?;
                args["library"] = json!(e.name);
                Some(e)
            }
            What::Block(path) => {
                args["block"] = match self.objs.get(&path.root) {
                    Some(Obj::Block { id, .. }) => json!(id),
                    _ => json!(path.root),
                };
                None
            }
        };
        let scale = look
            .scale
            .map(|e| self.eval(e, VKind::Number))
            .transpose()?;
        let mut angle = look.angle.map(|a| self.eval(a, VKind::Angle)).transpose()?;
        if let Some(ty) = look.ty {
            args["type"] = json!(ty);
        }
        if !look.values.is_empty() {
            args["values"] = values_arg(look.values);
            args["plain_lengths_mm"] = json!(self.unit().mm_per_unit());
        }
        let at = match spot {
            Spot::At(p) => self.xy(p)?,
            spot => {
                let extent = self.extent(entry, &args, look)?;
                let k = scale.unwrap_or(1.0);
                let flip = |x: f64| if look.mirror { -x } else { x };
                let (a, b) = (flip(extent.min.x) * k, flip(extent.max.x) * k);
                let (x0, x1) = (a.min(b), a.max(b));
                let (front, back) = (extent.min.y * k, extent.max.y * k);
                match spot {
                    Spot::At(_) => DVec2::ZERO,
                    Spot::In(room) => {
                        let mid = DVec2::new((x0 + x1) / 2.0, (front + back) / 2.0);
                        let turn = DVec2::from_angle(angle.unwrap_or(0.0).to_radians());
                        self.centre_of(room)? - turn.rotate(mid)
                    }
                    Spot::Against(path, along) => {
                        let wall = self.stretch(path)?;
                        let turn = turned_to(wall.into);
                        angle = Some(turn);
                        // Along the wall to the right, facing it from the room.
                        let right = wall.into.perp();
                        let [p, q] = wall.ends.map(|e| e.dot(right));
                        let (lo, hi) = (p.min(q), p.max(q));
                        let left_edge = match along {
                            Along::Centred => (lo + hi - (x1 - x0)) / 2.0,
                            Along::Offset(by, from) => {
                                let d = self.len(by)?;
                                let away = self.looks(from).map_or(0.0, |v| v.dot(right));
                                let from = self.along_from(from, path, &wall)?.dot(right);
                                // To the side it looks to, where there is wall that way.
                                let to_right = if away > 1e-6 && hi - from > 1.0 {
                                    true
                                } else if away < -1e-6 && from - lo > 1.0 {
                                    false
                                } else {
                                    from <= (lo + hi) / 2.0
                                };
                                // (Past the wall's end it would stand by nothing.)
                                let wall_that_way = if to_right { hi - from } else { from - lo };
                                if d > 0.0 && d >= wall_that_way {
                                    return Err(format!(
                                        "{name} would be past the end of {path}: there isn't {} \
                                         of wall that way",
                                        by.text
                                    ));
                                }
                                if to_right {
                                    from + d
                                } else {
                                    from - d - (x1 - x0)
                                }
                            }
                        };
                        let on = wall.ends[0].dot(wall.into);
                        right * (left_edge - x0) + wall.into * (on + back)
                    }
                    Spot::Beside {
                        right: to_right,
                        of,
                        gap,
                    } => {
                        let next = self.copy_id(of)?;
                        let gap = gap
                            .as_ref()
                            .map(|g| self.len(g))
                            .transpose()?
                            .unwrap_or(0.0);
                        let doc = self.doc();
                        let turn = doc
                            .instance(next)
                            .map(|i| i.angle)
                            .ok_or_else(|| format!("{of} is gone"))?;
                        let corners = layout::footprint(doc, next)
                            .ok_or_else(|| format!("{of} has no size to stand beside"))?;
                        angle = Some(turn);
                        let right = DVec2::from_angle(turn.to_radians());
                        let rear = right.perp();
                        let along = corners.map(|c| c.dot(right));
                        let lo = along.into_iter().fold(f64::MAX, f64::min);
                        let hi = along.into_iter().fold(f64::MIN, f64::max);
                        let on = corners
                            .into_iter()
                            .map(|c| c.dot(rear))
                            .fold(f64::MIN, f64::max);
                        let left_edge = if *to_right {
                            hi + gap
                        } else {
                            lo - gap - (x1 - x0)
                        };
                        right * (left_edge - x0) + rear * (on - back)
                    }
                }
            }
        };
        args["at"] = xy(at);
        if let Some(a) = angle {
            args["angle"] = json!(a);
        }
        if let Some(sc) = scale {
            args["scale"] = json!(sc);
        }
        let v = self.exec("blocks", args)?;
        let copy = v["copy"]["id"]
            .as_str()
            .ok_or("the copy could not be placed")?
            .to_owned();
        if let Some(e) = entry {
            self.placed.insert(name.to_owned(), library::plain_name(e));
        }
        self.define(name, ln, Obj::Copy(copy));
        Ok(())
    }

    /// The extent of what `args` places, in its own coordinates. With values of its own,
    /// that is known only from the copy they make: one on a drawing like this one.
    fn extent(
        &self,
        entry: Option<&drift_edit::library::Entry>,
        args: &Value,
        look: &Look<'_>,
    ) -> R<Bounds> {
        let sized = |b: Bounds| {
            if b.is_empty() {
                return Err("that block has nothing in it to place by its size".to_owned());
            }
            Ok(b)
        };
        if look.values.is_empty() {
            let (b, set) = match entry {
                Some(e) => {
                    library::is_the_librarys(self.doc(), e)?;
                    (&e.block, e.set)
                }
                None => {
                    let id = crate::agent::args::block(self.doc(), &args["block"])?;
                    let b = self.doc().block(id).ok_or("that block is gone")?;
                    (b, drift_core::blocks::AS_DRAWN)
                }
            };
            let set = match look.ty {
                Some(t) => b
                    .type_named(t)
                    .ok_or_else(|| format!("the block {} has no type `{t}`", b.name))?,
                None => set,
            };
            return sized(body(b, set));
        }
        let mut trial = crate::agent::Session::new();
        trial.editor.doc = self.doc().clone();
        let mut args = args.clone();
        args["at"] = json!([0.0, 0.0]);
        let v = trial
            .run_call("blocks", &args, &mut None)
            .map_err(|e| e.trim_end_matches(" (nothing was changed)").to_owned())?;
        let doc = &trial.editor.doc;
        let i = crate::agent::args::instance(doc, &v["copy"]["id"])?;
        let b = doc
            .instance(i)
            .and_then(|i| Some(body(doc.block(i.block)?, i.set)))
            .ok_or("the copy could not be placed")?;
        sized(b)
    }

    /// The copy a name stands for.
    pub(super) fn copy_id(&self, path: &Path) -> R<InstanceId> {
        let id = match self.objs.get(&path.root) {
            Some(Obj::Copy(id)) => id.clone(),
            Some(Obj::Block { copy: Some(id), .. }) if !path.parts.is_empty() => id.clone(),
            Some(_) => return Err(format!("{path} isn't something placed")),
            None => path.root.clone(),
        };
        crate::agent::args::instance(self.doc(), &json!(id))
    }

    /// The side of a room, or face of a wall, to stand against.
    fn stretch(&mut self, path: &Path) -> R<Stretch> {
        // A room's side, between its own corners (a shared wall runs on past them).
        let room = match self.objs.get(&path.root) {
            Some(obj @ Obj::Rect { faces, outer, .. }) => match path.parts.as_slice() {
                [Part::Field(f)] => Self::side_index(f).map(|k| (obj, *faces, k, false)),
                [Part::Field(o), Part::Field(f)] if o == "outer" => outer
                    .as_ref()
                    .and_then(|(of, _)| Some((obj, *of, Self::side_index(f)?, true))),
                _ => None,
            },
            _ => None,
        };
        if let Some((obj, faces, k, outside)) = room {
            let ends = if matches!(obj, Obj::Rect { ring: Some(_), .. }) {
                [k, (k + 1) % 4].map(|i| self.corner_at(&faces, i))
            } else {
                let c = self.inside_of(obj);
                [c[k], c[(k + 1) % 4]]
            };
            // (Sides run counter-clockwise, the room to their left.)
            let left = (ends[1] - ends[0]).normalize_or_zero().perp();
            return Ok(Stretch {
                ends,
                into: if outside { -left } else { left },
            });
        }
        let f = self.host_face(path).map_err(|e| {
            if let Some(Part::Index(_)) = path.parts.last() {
                return e;
            }
            format!("{path} isn't a wall to stand against: write a room's side, like bed.north, or a wall's face, like w1.left")
        })?;
        let into = self
            .face_looks(f)
            .ok_or_else(|| format!("{path} isn't a straight wall to stand against"))?;
        // One piece of a side (bed.south[1]) is that piece, not the side.
        let ends = match self.resolve(path)? {
            Target::Line(_, a, b) => [a, b],
            _ => {
                let face = self.face_now(f);
                [face.start, face.end]
            }
        };
        Ok(Stretch {
            ends: ends.map(|p| self.at(p)),
            into,
        })
    }

    /// The way a wall's face looks: out of the wall.
    fn face_looks(&self, f: usize) -> Option<DVec2> {
        let is_left = self.faces[f].wall?.left;
        let face = self.face_now(f);
        let left = (self.at(face.end) - self.at(face.start))
            .try_normalize()?
            .perp();
        Some(if is_left { left } else { -left })
    }

    /// The way something set out from looks: a wall's face out of the wall, a jamb away from
    /// its opening. (A point or a plain line looks no way.)
    fn looks(&mut self, from: &Path) -> Option<DVec2> {
        if let (Some(Obj::Opening(o)), [Part::Field(f)]) =
            (self.objs.get(&from.root), from.parts.as_slice())
        {
            let [start, end] = self.jambs(*o).ok()?.map(|j| {
                let (a, b) = self.ends(j).ok()?;
                Some((self.at(a) + self.at(b)) / 2.0)
            });
            let out = (start? - end?).try_normalize()?;
            return Some(if f == "start" { out } else { -out });
        }
        let f = self.host_face(from).ok()?;
        self.face_looks(f)
    }

    /// Where along a wall something is set out from.
    fn along_from(&self, from: &Path, wall: &Path, on: &Stretch) -> R<DVec2> {
        let along = on.ends[1] - on.ends[0];
        match self.resolve(from)? {
            Target::Point(p) => Ok(self.at(p)),
            Target::Line(_, a, b) => {
                self.crossing(on.ends[0], along, self.at(a), self.at(b), wall, from)
            }
            Target::Face(f) => {
                let f = self.face_now(f);
                self.crossing(
                    on.ends[0],
                    along,
                    self.at(f.start),
                    self.at(f.end),
                    wall,
                    from,
                )
            }
            t => Err(format!(
                "{from} is {}; measure from a point or a line",
                Self::kind_words(&t)
            )),
        }
    }

    /// Say what is wrong with where the pieces this script placed ended up.
    pub(in super::super) fn check_layout(&mut self) {
        let mut copies: Vec<(InstanceId, &String)> = self
            .objs
            .iter()
            .filter_map(|(name, obj)| match obj {
                Obj::Copy(id) => Some((InstanceId(id[1..].parse().ok()?), name)),
                _ => None,
            })
            .collect();
        copies.sort_unstable();
        let ids: Vec<InstanceId> = copies.iter().map(|(id, _)| *id).collect();
        let ed = &self.s.editor;
        let copy = |id: InstanceId| match copies.iter().find(|(i, _)| *i == id) {
            Some((_, name)) => (*name).clone(),
            None => {
                let block = ed.doc.instance(id).and_then(|i| ed.doc.block(i.block));
                format!(
                    "{id}{}",
                    block.map(|b| format!(" ({})", b.name)).unwrap_or_default()
                )
            }
        };
        let opening = |id: drift_core::OpeningId| {
            self.objs
                .iter()
                .find(|(_, o)| matches!(o, Obj::Opening(i) if *i == id))
                .map_or_else(|| id.to_string(), |(name, _)| name.clone())
        };
        let found: Vec<Value> = layout::clashes(ed, &ids)
            .into_iter()
            .map(|(id, with)| {
                let name = copy(id);
                json!({
                    "line": self.lines_of.get(&name).copied().unwrap_or(0),
                    "warning": format!("{name} {}", with.text(copy, opening)),
                })
            })
            .collect();
        let hidden = self.hidden_fills();
        self.warnings.extend(found);
        self.warnings.extend(hidden);
    }

    /// The fills this script made that lie wholly under a piece on a layer above theirs,
    /// where a piece drawn solid hides them.
    fn hidden_fills(&self) -> Vec<Value> {
        let doc = self.doc();
        let ranks = doc.layer_ranks();
        let rank = |l: drift_core::LayerId| ranks.get(&l).copied().unwrap_or(0);
        let seen = |l| doc.layer(l).is_some_and(|l| l.visible);
        let mut out = Vec::new();
        for (line, name, id) in &self.filled {
            let Some(fill) = doc.fill(*id) else { continue };
            let b = (fill.boundary.iter())
                .filter_map(|e| Some(doc.shape(*e)?.bounds()))
                .reduce(Bounds::union);
            let Some(b) = b.filter(|b| !b.is_empty()) else {
                continue;
            };
            let corners = [
                b.min,
                DVec2::new(b.max.x, b.min.y),
                b.max,
                DVec2::new(b.min.x, b.max.y),
            ];
            let over = doc.instances().find(|(i, copy)| {
                let solid =
                    (doc.block(copy.block)).is_some_and(|b| !b.drawn(copy.set).1.is_empty());
                solid
                    && seen(copy.layer)
                    && rank(copy.layer) > rank(fill.layer)
                    && layout::footprint(doc, *i).is_some_and(|at| {
                        corners.iter().all(|c| {
                            // (Its corners go round one way, or the other when mirrored.)
                            let side = |k: usize| (at[(k + 1) % 4] - at[k]).perp_dot(*c - at[k]);
                            (0..4).all(|k| side(k) >= -1e-6) || (0..4).all(|k| side(k) <= 1e-6)
                        })
                    })
            });
            let Some((over, copy)) = over else { continue };
            let layer = doc.layer(copy.layer).map_or("", |l| l.name.as_str());
            let piece = (self.objs.iter())
                .find(|(_, o)| matches!(o, Obj::Copy(i) if *i == over.to_string()))
                .map_or_else(|| over.to_string(), |(name, _)| name.clone());
            out.push(json!({
                "line": line,
                "warning": format!(
                    "the fill of {name} is hidden under {piece}, whose layer {layer} is above its \
                     own: end the line that fills it with `on {}` to have it on top",
                    if layer.contains(' ') { format!("\"{layer}\"") } else { layer.to_owned() }
                ),
            }));
        }
        out
    }
}
