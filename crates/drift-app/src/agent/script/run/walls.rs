//! Rooms with walls, walls, and the doors, windows and openings in them (#314): lowered to
//! `add_walls` and `add_openings`, so they are the Wall tool's walls. A room's walls run
//! along its outline as written; one beside another room ends on that room's wall.

use drift_core::{FaceKey, Part as WallPart, WallId};
use drift_geom::walls::regen::centreline;

use super::*;
use crate::agent::walls::jambs;

/// A face of a wall: one side of one segment of its centreline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WallFace {
    pub wall: WallId,
    pub seg: u16,
    pub left: bool,
}

/// The walls round a room.
#[derive(Clone, Debug, Default)]
pub(super) struct Ring {
    /// Each side's own wall and segment; None where it is another room's wall.
    own: [Option<(WallId, u16)>; 4],
    /// Another room's walls carried on past their ends.
    extra: Vec<WallId>,
}

/// A stretch of a room's side that is another wall's face.
#[derive(Clone, Copy, Debug)]
struct Cover {
    lo: f64,
    hi: f64,
    face: WallFace,
}

/// A room's outline from its lower-left corner, counter-clockwise.
fn outline(c: DVec2, w: f64, h: f64) -> [DVec2; 4] {
    [
        c,
        c + DVec2::new(w, 0.0),
        c + DVec2::new(w, h),
        c + DVec2::new(0.0, h),
    ]
}

const NAMES: [&str; 4] = ["south", "east", "north", "west"];

fn same(a: DVec2, b: DVec2) -> bool {
    a.distance(b) <= 1e-6 * a.abs().max_element().max(1.0)
}

fn wid(v: &Value) -> R<WallId> {
    v.as_str()
        .and_then(|s| s.strip_prefix('w')?.parse().ok())
        .map(WallId)
        .ok_or_else(|| format!("expected a wall's id, got {v}"))
}

/// Where a room beside another goes: the side it shares, the face there, and the room.
struct Beside {
    here: usize,
    base: usize,
    side: Side,
    faces: [usize; 4],
}

impl Runner<'_> {
    /// Note something that is as asked now but won't stay so.
    pub(in super::super) fn note(&mut self, line: usize, note: String) {
        self.notes.push(json!({ "line": line, "note": note }));
    }

    fn wall_face(&mut self, wall: WallId, seg: usize, left: bool) -> usize {
        self.faces.push(Face {
            pieces: Vec::new(),
            start: EntityId(0),
            end: EntityId(0),
            partner: None,
            wall: Some(WallFace {
                wall,
                seg: seg as u16,
                left,
            }),
        });
        self.faces.len() - 1
    }

    /// The ends of a wall's segment: their positions and points.
    fn segment(&self, wall: WallId, seg: u16) -> Option<([DVec2; 2], [EntityId; 2])> {
        let doc = self.doc();
        let (segs, points, _) = centreline(doc, doc.wall(wall)?).ok()?;
        let k = usize::from(seg);
        let s = segs.get(k)?;
        let ends = [*points.get(k)?, *points.get((k + 1) % points.len())?];
        Some(([s.start(), s.end()], ends))
    }

    /// A face as it is now: a wall's is made again with each edit, in the pieces its joins
    /// and openings leave. Its ends are the centreline's points where they are in the same
    /// place (a corner on the line the wall was drawn along), as those can be related.
    pub(super) fn face_now(&self, f: usize) -> Face {
        match self.faces[f].wall {
            Some(w) => Face {
                partner: self.faces[f].partner,
                ..self.face_of(w)
            },
            None => self.faces[f].clone(),
        }
    }

    fn face_of(&self, w: WallFace) -> Face {
        let mut face = Face {
            pieces: Vec::new(),
            start: EntityId(0),
            end: EntityId(0),
            partner: None,
            wall: Some(w),
        };
        let doc = self.doc();
        let Some(((ends, nodes), wall)) = self.segment(w.wall, w.seg).zip(doc.wall(w.wall)) else {
            return face;
        };
        let along = (ends[1] - ends[0]).normalize_or_zero();
        let part = if w.left {
            WallPart::Left
        } else {
            WallPart::Right
        };
        let made = |k: &FaceKey| k.seg == w.seg && k.part == part;
        // Each piece, with its ends the way the centreline runs.
        let mut pieces: Vec<(f64, f64, EntityId, EntityId, EntityId)> = wall
            .made
            .curves
            .iter()
            .filter(|(k, _)| made(k))
            .filter_map(|(_, &id)| {
                let (a, b) = self.ends(id).ok()?;
                let (ta, tb) = (self.at(a).dot(along), self.at(b).dot(along));
                Some(if ta <= tb {
                    (ta, tb, id, a, b)
                } else {
                    (tb, ta, id, b, a)
                })
            })
            .collect();
        pieces.sort_by(|x, y| x.0.total_cmp(&y.0));
        let node = |p: EntityId| {
            let at = self.at(p);
            nodes
                .into_iter()
                .find(|n| same(self.at(*n), at))
                .unwrap_or(p)
        };
        match (pieces.first(), pieces.last()) {
            (Some(a), Some(b)) => {
                (face.start, face.end) = (node(a.3), node(b.4));
                face.pieces = pieces.iter().map(|p| p.2).collect();
            }
            // (Covered whole by its joins: its centreline stands for it.)
            _ => {
                (face.start, face.end) = (nodes[0], nodes[1]);
                face.pieces = self
                    .s
                    .editor
                    .wall_curves(w.wall)
                    .get(usize::from(w.seg))
                    .copied()
                    .into_iter()
                    .collect();
            }
        }
        face
    }

    /// The corners of a room by its faces: corner `i` is where side `i` starts or the side
    /// before it ends, whichever is its own (another room's wall runs on past it).
    pub(super) fn ring_corners(&self, faces: &[usize; 4], ring: &Ring) -> [EntityId; 4] {
        [0, 1, 2, 3].map(|i| {
            let before = (i + 3) % 4;
            let (here, last) = (self.face_now(faces[i]), self.face_now(faces[before]));
            if ring.own[i].is_some() {
                return here.start;
            }
            if ring.own[before].is_some() {
                return last.end;
            }
            // Two other rooms' walls: the point of either there.
            let at = self.corner_at(faces, i);
            [&here, &last]
                .into_iter()
                .flat_map(|f| &f.pieces)
                .filter_map(|p| self.ends(*p).ok())
                .flat_map(|(a, b)| [a, b])
                .find(|p| same(self.at(*p), at))
                .unwrap_or(here.start)
        })
    }

    /// Where a room's side `i` meets the side before it.
    pub(super) fn corner_at(&self, faces: &[usize; 4], i: usize) -> DVec2 {
        let line = |f: usize| {
            let f = self.face_now(f);
            (self.at(f.start), self.at(f.end))
        };
        let ((a, b), (c, d)) = (line(faces[i]), line(faces[(i + 3) % 4]));
        drift_geom::intersect::line_line(a, b - a, c, d - c).map_or(a, |x| x.at)
    }

    /// Whether relations can hold `p` to a wall: a point of a wall's centreline.
    fn is_node(&self, p: EntityId) -> bool {
        self.s.editor.is_build(p) && !self.s.editor.is_made(p)
    }

    /// Say so where a wall starts from a point it can't be held to.
    fn note_loose(&mut self, ln: usize, name: &str, p: &Pos) -> R<()> {
        if let Pos::Ref(path) = p
            && !self.is_node(self.point(path)?)
        {
            self.note(
                ln,
                format!(
                    "{name} is placed at {path} but won't follow it: walls relate only to other walls"
                ),
            );
        }
        Ok(())
    }

    fn add_wall(&mut self, points: Vec<Value>, closed: bool, t: Value, side: &str) -> R<Value> {
        let with = self.walls_to_match(None);
        let v = self.wall_with(points, closed, t, side, with)?;
        self.matched(&v);
        Ok(v)
    }

    /// Add a wall, on the layer of whichever of `with` it joins.
    fn wall_with(
        &mut self,
        points: Vec<Value>,
        closed: bool,
        t: Value,
        side: &str,
        with: Option<Vec<String>>,
    ) -> R<Value> {
        let mut wall = json!({ "points": points, "closed": closed, "thickness": t, "side": side });
        if let Some(with) = with {
            wall["with_layer_of"] = json!(with);
        }
        let v = self.exec("add_walls", json!({ "walls": [wall] }))?;
        Ok(v["walls"][0].clone())
    }

    fn length_dim(&self, a: EntityId, b: EntityId, value: &Expr) -> Value {
        json!({ "type": "distance", "a": s(a), "b": s(b), "value": self.val(value) })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn walled_room(
        &mut self,
        ln: usize,
        name: &str,
        w: &Expr,
        h: &Expr,
        place: &Place,
        (thick, side): (&Expr, WallSide),
        fixed: bool,
    ) -> R<()> {
        let (wv, hv, tv) = (self.len(w)?, self.len(h)?, self.len(thick)?);
        // (The outline runs counter-clockwise: outside it is to its right.)
        let (lies, inset) = match side {
            WallSide::Inside => ("left", tv),
            WallSide::Centre => ("centre", tv / 2.0),
            _ => ("right", 0.0),
        };
        if 2.0 * inset >= wv.min(hv) {
            return Err("the walls leave no room inside".into());
        }
        let t = self.val(thick);
        let (ring, base) = match place {
            Place::At(p) => {
                self.note_loose(ln, name, p)?;
                let points = outline(self.xy(p)?, wv, hv).map(xy).to_vec();
                let v = self.add_wall(points, true, t, lies)?;
                let pts = ids(&v["points"])?;
                self.dims(vec![
                    self.length_dim(pts[0], pts[1], w),
                    self.length_dim(pts[0], pts[3], h),
                ])?;
                if fixed {
                    self.fix(ln, pts[0])?;
                }
                let wall = wid(&v["id"])?;
                let ring = Ring {
                    own: [0, 1, 2, 3].map(|k| Some((wall, k))),
                    extra: Vec::new(),
                };
                (ring, [None; 4])
            }
            Place::Beside(at, other) => {
                let b = self.beside(*at, other)?;
                let outline = outline(self.corner_beside(&b, wv, hv, inset), wv, hv);
                if self.faces[b.base].wall.is_some() {
                    self.ring_beside(ln, name, &b, outline, (w, h), (thick, inset, lies))?
                } else {
                    let wall =
                        self.ring_by_lines(ln, name, &b, other, outline, (w, h), (t, lies))?;
                    let first = b.here + 1;
                    let own = [0, 1, 2, 3]
                        .map(|k| (k != b.here).then(|| (wall, ((k + 4 - first) % 4) as u16)));
                    let mut base = [None; 4];
                    base[b.here] = Some(b.base);
                    (
                        Ring {
                            own,
                            extra: Vec::new(),
                        },
                        base,
                    )
                }
            }
        };
        let mut faces = [0; 4];
        let mut outer = [0; 4];
        for k in 0..4 {
            if let Some((wall, seg)) = ring.own[k] {
                faces[k] = self.wall_face(wall, usize::from(seg), true);
                outer[k] = self.wall_face(wall, usize::from(seg), false);
                self.pair(faces[k], outer[k]);
            } else if let Some(b) = base[k] {
                faces[k] = b;
                outer[k] = self.faces[b].partner.unwrap_or(b);
            }
        }
        self.rooms.push(name.to_owned());
        self.define(
            name,
            ln,
            Obj::Rect {
                faces,
                corners: self.ring_corners(&faces, &ring),
                outer: Some((outer, self.ring_corners(&outer, &ring))),
                ring: Some(ring),
            },
        );
        Ok(())
    }

    fn beside(&self, side: Side, other: &Path) -> R<Beside> {
        let Some(Obj::Rect { faces, outer, .. }) = self.objs.get(&other.root) else {
            return Err(format!("{other} isn't a room"));
        };
        let (k, here) = match side {
            Side::Right => (1, 3),
            Side::Left => (3, 1),
            Side::Above => (2, 0),
            Side::Below => (0, 2),
        };
        let outer = outer.map(|(of, _)| of);
        Ok(Beside {
            here,
            base: outer.map_or(faces[k], |of| of[k]),
            side,
            faces: *faces,
        })
    }

    /// The outline's lower-left corner of a room beside another: against the face, its
    /// inside (`inset` in from the outline) lined up with the other's.
    fn corner_beside(&self, b: &Beside, w: f64, h: f64, inset: f64) -> DVec2 {
        let on = self.at(self.face_now(b.base).start);
        // The other room's inside, by its south and west faces.
        let south = self.at(self.face_now(b.faces[0]).start).y - inset;
        let west = self.at(self.face_now(b.faces[3]).start).x - inset;
        match b.side {
            Side::Right => DVec2::new(on.x, south),
            Side::Left => DVec2::new(on.x - w, south),
            Side::Above => DVec2::new(west, on.y),
            Side::Below => DVec2::new(west, on.y - h),
        }
    }

    /// The walls whose faces lie along a room's side, from `a` to `b` (the room to its left):
    /// each with the stretch of the side it covers, in order.
    fn covers(&self, a: DVec2, b: DVec2) -> Vec<Cover> {
        let len = a.distance(b);
        let u = (b - a).normalize_or_zero();
        let mut out = Vec::new();
        for (wall, w) in self.doc().walls() {
            let segs = self.s.editor.wall_curves(wall).len() as u16;
            for seg in 0..segs {
                let Some((ends, _)) = self.segment(wall, seg) else {
                    continue;
                };
                let d = (ends[1] - ends[0]).normalize_or_zero();
                if d.perp_dot(u).abs() > 1e-9 {
                    continue;
                }
                let (left, right) = w.offsets();
                for (is_left, offset) in [(true, left), (false, right)] {
                    let on = ends[0] + d.perp() * offset;
                    // The face looks into the room, along the side's line.
                    let looks = if is_left { d.perp() } else { -d.perp() };
                    if looks.dot(u.perp()) < 0.5
                        || (on - a).perp_dot(u).abs() > 1e-6 * on.abs().max_element().max(1.0)
                    {
                        continue;
                    }
                    let face = WallFace {
                        wall,
                        seg,
                        left: is_left,
                    };
                    let now = self.face_of(face);
                    let (p, q) = (self.at(now.start), self.at(now.end));
                    let (p, q) = ((p - a).dot(u), (q - a).dot(u));
                    let (lo, hi) = (p.min(q), p.max(q));
                    if hi.min(len) - lo.max(0.0) > 1e-3 {
                        out.push(Cover { lo, hi, face });
                    }
                }
            }
        }
        out.sort_by(|x, y| x.lo.total_cmp(&y.lo));
        out
    }

    /// Carry a wall's centreline on, past the end nearest `to`, as far as `to` is along it.
    /// Where it ends then.
    fn carry_on(&mut self, face: WallFace, to: DVec2, extra: &mut Vec<WallId>) -> R<()> {
        let lost = "a wall the room goes against is gone";
        let (ends, nodes) = self.segment(face.wall, face.seg).ok_or(lost)?;
        let record = self.doc().wall(face.wall).ok_or(lost)?;
        let side = match record.justify {
            drift_core::Justify::Centre => "centre",
            drift_core::Justify::Left => "right",
            drift_core::Justify::Right => "left",
        };
        let t = record
            .thickness_expr
            .clone()
            .map_or(json!(record.thickness), Value::from);
        let height = record.height.clone();
        let u = (ends[1] - ends[0]).normalize_or_zero();
        let at = (to - ends[0]).dot(u);
        let len = ends[0].distance(ends[1]);
        let eps = 1e-6 * len.max(1.0);
        // (The way the wall runs, so that it lies on the same side.)
        let points = if at > len + eps {
            vec![s(nodes[1]), xy(ends[0] + u * at)]
        } else if at < -eps {
            vec![xy(ends[0] + u * at), s(nodes[0])]
        } else {
            return Ok(());
        };
        let with = self.walls_to_match(Some(face.wall));
        let v = self.wall_with(points, false, t, side, with)?;
        if let Some(h) = height {
            let h = h.expr.map_or(json!(h.value), Value::from);
            self.exec("set_walls", json!({ "ids": [v["id"]], "height": h }))?;
        }
        extra.push(wid(&v["id"])?);
        Ok(())
    }

    /// The walls of a room beside another: one along each side no other room's wall is on
    /// already, ending on those that are. Where such a wall stops short of the room's
    /// corner, it is carried on to it. Returns the ring, and the face of each side that is
    /// another's.
    #[allow(clippy::type_complexity)]
    fn ring_beside(
        &mut self,
        ln: usize,
        name: &str,
        b: &Beside,
        outline: [DVec2; 4],
        (w, h): (&Expr, &Expr),
        (thick, inset, lies): (&Expr, f64, &str),
    ) -> R<(Ring, [Option<usize>; 4])> {
        let base = self.faces[b.base]
            .wall
            .ok_or_else(|| format!("the wall {name} goes against is gone"))?;
        // The inside: in from the outline, but for the side against the other room.
        let normal = |k: usize| {
            (outline[(k + 1) % 4] - outline[k])
                .normalize_or_zero()
                .perp()
        };
        let inside = |k: usize| {
            let before = (k + 3) % 4;
            let d = |k: usize| if k == b.here { 0.0 } else { inset };
            outline[k] + normal(k) * d(k) + normal(before) * d(before)
        };
        let covers: [Vec<Cover>; 4] =
            [0, 1, 2, 3].map(|k| self.covers(inside(k), inside((k + 1) % 4)));
        if !covers[b.here].iter().any(|c| c.face == base) {
            return Err(format!(
                "{name} doesn't overlap the wall it is meant to share"
            ));
        }
        let mut ring = Ring::default();
        let mut shared = [None; 4];
        for k in 0..4 {
            if covers[k].is_empty() {
                continue;
            }
            let longest = |c: &&Cover| c.face == base || k != b.here;
            let span = inside(k).distance(inside((k + 1) % 4));
            let length = |c: &Cover| c.hi.min(span) - c.lo.max(0.0);
            let main = covers[k]
                .iter()
                .filter(longest)
                .max_by(|x, y| length(x).total_cmp(&length(y)))
                .copied();
            let Some(main) = main else { continue };
            shared[k] = Some(if k == b.here {
                b.base
            } else {
                let [left, right] =
                    [true, false].map(|l| self.wall_face(main.face.wall, main.face.seg.into(), l));
                self.pair(left, right);
                if main.face.left { left } else { right }
            });
        }
        // Where the room's corner `k` is on the centreline of the wall on side `side`.
        let foot = |r: &Self, side: usize, k: usize| -> Option<(DVec2, WallFace)> {
            let c = if k == side {
                covers[side].first()?
            } else {
                covers[side].last()?
            };
            let (ends, _) = r.segment(c.face.wall, c.face.seg)?;
            let u = (ends[1] - ends[0]).normalize_or_zero();
            Some((ends[0] + u * (outline[k] - ends[0]).dot(u), c.face))
        };
        // Carry walls on over the gaps they leave, and to the corners.
        let feet: Vec<[Option<(DVec2, WallFace)>; 2]> = (0..4)
            .map(|k| [foot(self, k, k), foot(self, k, (k + 1) % 4)])
            .collect();
        for k in 0..4 {
            for (to, face) in feet[k].into_iter().flatten() {
                self.carry_on(face, to, &mut ring.extra)?;
            }
            for pair in covers[k].windows(2) {
                let t = self
                    .doc()
                    .wall(pair[0].face.wall)
                    .map_or(0.0, |w| w.thickness);
                if pair[1].lo - pair[0].hi > t + 1e-3
                    && let Some((ends, _)) = self.segment(pair[1].face.wall, pair[1].face.seg)
                {
                    let a = inside(k);
                    let near = if ends[0].distance(a) < ends[1].distance(a) {
                        ends[0]
                    } else {
                        ends[1]
                    };
                    self.carry_on(pair[0].face, near, &mut ring.extra)?;
                }
            }
        }
        // Its own walls: each run of sides with none, from the wall before it to the one
        // after.
        let t = self.val(thick);
        let mut lines: [Option<EntityId>; 4] = [None; 4];
        for first in 0..4 {
            if shared[first].is_some() || shared[(first + 3) % 4].is_none() {
                continue;
            }
            let run: Vec<usize> = (0..4)
                .map(|i| (first + i) % 4)
                .take_while(|k| shared[*k].is_none())
                .collect();
            let after = (first + run.len()) % 4;
            let (Some((from, _)), Some((to, _))) = (feet[(first + 3) % 4][1], feet[after][0])
            else {
                return Err(format!("the walls {name} goes against don't meet it"));
            };
            let mut points = vec![xy(from)];
            points.extend(run[1..].iter().map(|k| xy(outline[*k])));
            points.push(xy(to));
            let v = self.add_wall(points, false, t.clone(), lies)?;
            let (wall, curves) = (wid(&v["id"])?, ids(&v["centreline"])?);
            for (i, k) in run.into_iter().enumerate() {
                ring.own[k] = Some((wall, i as u16));
                lines[k] = curves.get(i).copied();
            }
        }
        // Its size, between each side and the one opposite. (Two sides that are other
        // rooms' walls have theirs.)
        for (k, size) in [(0, h), (3, w)] {
            let far = (k + 2) % 4;
            if shared[k].is_some() && shared[far].is_some() {
                continue;
            }
            let mut text = self.text_for_sum(size)?;
            let ends = [k, far].map(|k| match (lines[k], shared[k]) {
                (Some(line), _) => Some(line),
                (None, Some(f)) => {
                    // (Measured to its face, which is the inside.)
                    if k != b.here && inset > 0.0 {
                        let part = self.text_for_sum(thick).unwrap_or_default();
                        let share = if lies == "centre" { "0.5 * " } else { "" };
                        text = format!("{text} - {share}({part})");
                    }
                    self.face_now(f).pieces.first().copied()
                }
                _ => None,
            });
            let [Some(x), Some(y)] = ends else { continue };
            let plain = size.plain().is_some() && !text.contains(" - ");
            let value = if plain { self.val(size) } else { json!(text) };
            // (From the shared wall's face, where there is one.)
            let (x, y) = if shared[far].is_some() {
                (y, x)
            } else {
                (x, y)
            };
            self.dim_unless_held(
                ln,
                name,
                json!({ "type": "distance", "a": s(x), "b": s(y), "value": value }),
            )?;
        }
        // Its bottom (or left) side in line with the other room's.
        let k = match b.side {
            Side::Right | Side::Left => 0,
            Side::Above | Side::Below => 3,
        };
        if let Some((wall, seg)) = ring.own[k] {
            let mine = WallFace {
                wall,
                seg,
                left: true,
            };
            let (mine, theirs) = (self.face_of(mine), self.face_now(b.faces[k]));
            self.relations(
                ln,
                vec![json!({ "type": "collinear", "a": s(mine.pieces[0]), "b": s(theirs.pieces[0]) })],
            )?;
        }
        Ok((ring, shared))
    }

    /// A length as text to use in a sum.
    fn text_for_sum(&self, e: &Expr) -> R<String> {
        Ok(match e.plain() {
            Some(_) => format!("{} mm", self.len(e)?),
            None => format!("({})", self.text_of(e)),
        })
    }

    /// Add a dimension, unless the walls beside it hold that size already.
    fn dim_unless_held(&mut self, ln: usize, name: &str, d: Value) -> R<()> {
        match self.dims(vec![d]) {
            Ok(_) => Ok(()),
            Err(e) if e.contains("already defined") => {
                self.calls.pop();
                self.skipped.push(json!({
                    "line": ln,
                    "why": format!("a size of {name} already follows from the walls it shares"),
                }));
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// The three walls of a room against one drawn with lines, which can't hold them.
    #[allow(clippy::too_many_arguments)]
    fn ring_by_lines(
        &mut self,
        ln: usize,
        name: &str,
        b: &Beside,
        other: &Path,
        outline: [DVec2; 4],
        (w, h): (&Expr, &Expr),
        (t, lies): (Value, &str),
    ) -> R<WallId> {
        let start = (b.here + 1) % 4;
        let points = (0..4).map(|k| xy(outline[(start + k) % 4])).collect();
        let v = self.add_wall(points, false, t, lies)?;
        let pts = ids(&v["points"])?;
        let (across, middle, level) = match b.side {
            Side::Right | Side::Left => (w, h, "vertical"),
            Side::Above | Side::Below => (h, w, "horizontal"),
        };
        self.dims(vec![
            self.length_dim(pts[1], pts[2], middle),
            self.length_dim(pts[0], pts[1], across),
        ])?;
        self.relations(
            ln,
            vec![json!({ "type": level, "a": s(pts[0]), "b": s(pts[3]) })],
        )?;
        self.note(
            ln,
            format!(
                "{name} is placed against {other} but won't follow it: {other} has no walls, and \
                 walls relate only to other walls"
            ),
        );
        wid(&v["id"])
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn wall(
        &mut self,
        ln: usize,
        name: &str,
        from: &Pos,
        to: &Pos,
        thick: &Expr,
        side: WallSide,
        length: Option<&Expr>,
        fixed: bool,
    ) -> R<()> {
        let lies = match side {
            WallSide::Left => "left",
            WallSide::Right => "right",
            _ => "centre",
        };
        self.note_loose(ln, name, from)?;
        self.note_loose(ln, name, to)?;
        let points = vec![self.pos_arg(from)?, self.pos_arg(to)?];
        let v = self.add_wall(points, false, self.val(thick), lies)?;
        let (wall, pts) = (wid(&v["id"])?, ids(&v["points"])?);
        if let Some(l) = length {
            self.dims(vec![self.length_dim(pts[0], pts[1], l)])?;
        }
        if fixed {
            self.fix(ln, pts[0])?;
        }
        let faces = [true, false].map(|left| self.wall_face(wall, 0, left));
        self.pair(faces[0], faces[1]);
        self.define(name, ln, Obj::Wall { faces, wall });
        Ok(())
    }

    /// The wall face a door is asked for in: a named one, or one by its id.
    pub(super) fn host_face(&mut self, host: &Path) -> R<usize> {
        let not_a_wall =
            || format!("{host} has no wall behind it (give the room walls, or use a wall)");
        match self.resolve(host)? {
            Target::Face(f) if self.faces[f].wall.is_some() => Ok(f),
            Target::Face(_) => Err(not_a_wall()),
            Target::Line(id, ..) => {
                let found = self.doc().walls().find_map(|(wall, w)| {
                    let (k, _) = w.made.curves.iter().find(|(_, e)| **e == id)?;
                    let left = match k.part {
                        WallPart::Left => true,
                        WallPart::Right => false,
                        _ => return None,
                    };
                    Some((wall, usize::from(k.seg), left))
                });
                let (wall, seg, left) = found.ok_or_else(not_a_wall)?;
                Ok(self.wall_face(wall, seg, left))
            }
            t => Err(format!(
                "{host} is {}; an opening goes in a wall's face, like bed.south or w1.left",
                Self::kind_words(&t)
            )),
        }
    }

    /// The room a path names a side of: its faces on that side of the walls, its ring, and
    /// which side.
    fn room_side(&self, path: &Path) -> Option<([usize; 4], Ring, usize)> {
        let Some(Obj::Rect {
            faces,
            outer,
            ring: Some(ring),
            ..
        }) = self.objs.get(&path.root)
        else {
            return None;
        };
        match path.parts.as_slice() {
            [Part::Field(o), Part::Field(f), ..] if o == "outer" => {
                Some((outer.as_ref()?.0, ring.clone(), Self::side_index(f)?))
            }
            [Part::Field(f), ..] => Some((*faces, ring.clone(), Self::side_index(f)?)),
            _ => None,
        }
    }

    /// A wall's thickness as text to put in an expression.
    fn thickness_text(&self, f: usize) -> Option<(f64, Option<String>)> {
        let w = self.doc().wall(self.faces[f].wall?.wall)?;
        Some((w.thickness, w.thickness_expr.clone()))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn opening(
        &mut self,
        ln: usize,
        kind: OpeningKind,
        name: &str,
        width: &Expr,
        host: &Path,
        along: &Along,
        (hinge_left, swing_in): (Option<bool>, Option<bool>),
    ) -> R<()> {
        let f = self.host_face(host)?;
        let lost = || format!("the wall of {host} is gone");
        let on = self.faces[f].wall.ok_or_else(lost)?;
        let (ends, _) = self.segment(on.wall, on.seg).ok_or_else(lost)?;
        let w = self.len(width)?;
        self.warn_small(ln, name, width, w);
        let u = (ends[1] - ends[0]).normalize_or_zero();
        let len = ends[0].distance(ends[1]);
        let now = self.face_now(f);
        let (p0, p1) = (self.at(now.start), self.at(now.end));
        let (t0, t1) = ((p0 - ends[0]).dot(u), (p1 - ends[0]).dot(u));
        let room = self.room_side(host);
        // Which end of the segment its near jamb is nearer.
        let mut near_start = None;
        let at = match along {
            Along::Centred => match room {
                Some((ref faces, ref ring, k)) if ring.own[k].is_none() => {
                    self.centred_in_shared(ln, name, host, faces, k, (ends[0], u, len))?
                }
                _ => json!("centred"),
            },
            Along::Offset(by, from) => {
                let d = self.len(by)?;
                let q = match self.resolve(from)? {
                    Target::Point(p) => self.at(p),
                    Target::Line(_, a, b) => {
                        self.crossing(p0, u, self.at(a), self.at(b), host, from)?
                    }
                    Target::Face(g) => {
                        let g = self.face_now(g);
                        self.crossing(p0, u, self.at(g.start), self.at(g.end), host, from)?
                    }
                    t => {
                        return Err(format!(
                            "{from} is {}; measure from a point or a line",
                            Self::kind_words(&t)
                        ));
                    }
                };
                let tq = (q - ends[0]).dot(u);
                let start = tq <= (t0 + t1) / 2.0;
                near_start = Some(start);
                // From the segment's end to the point measured from, along the wall.
                let corner = if start { tq } else { len - tq };
                let eps = 1e-6 * len.max(1.0);
                let at_corner = (tq - if start { t0 } else { t1 }).abs() <= eps;
                let held = at_corner
                    .then(|| self.corner_text(corner, room.as_ref(), start, eps))
                    .flatten();
                let offset = match held {
                    Some(None) => self.val(by),
                    Some(Some(c)) => {
                        let by_text = match by.plain() {
                            Some(_) => format!("{d} mm"),
                            None => self.text_of(by),
                        };
                        json!(format!("({by_text}) + {c}"))
                    }
                    None => {
                        self.note(
                            ln,
                            format!(
                                "{name} is placed {} from {from} but won't follow it: an opening \
                                 is held only by the corners of its own wall",
                                by.text
                            ),
                        );
                        json!(corner + d)
                    }
                };
                json!({ "from": if start { "start" } else { "end" }, "offset": offset })
            }
        };
        let word = match kind {
            OpeningKind::Door => "door",
            OpeningKind::Window => "window",
            OpeningKind::Opening => "opening",
        };
        let mut o = json!({
            "kind": word, "wall": on.wall.to_string(), "segment": on.seg,
            "width": self.val(width), "at": at,
        });
        if kind == OpeningKind::Door {
            // From the side named, looking at the wall: its left end is the segment's end
            // on the left face, and its start on the right.
            let start = match (hinge_left, near_start) {
                (Some(left), _) => left != on.left,
                (None, Some(start)) => start,
                (None, None) => !on.left,
            };
            o["hinge"] = json!(if start { "start" } else { "end" });
        }
        // (A window's room side, too.)
        let left = swing_in.unwrap_or(true) == on.left;
        o["swing"] = json!(if left { "left" } else { "right" });
        if self.layer_said {
            o["layer"] = json!(self.layer_arg(self.doc().current_layer()));
        }
        let v = self
            .exec("add_openings", json!({ "openings": [o] }))
            .map_err(|e| e.trim_start_matches("openings[0]: ").to_owned())?;
        let id = v["openings"][0]["id"]
            .as_str()
            .and_then(|s| s.strip_prefix('o')?.parse().ok())
            .map(drift_core::OpeningId)
            .ok_or("the opening wasn't made")?;
        self.define(name, ln, Obj::Opening(id));
        Ok(())
    }

    pub(super) fn crossing(
        &self,
        p: DVec2,
        u: DVec2,
        a: DVec2,
        b: DVec2,
        host: &Path,
        from: &Path,
    ) -> R<DVec2> {
        drift_geom::intersect::line_line(p, u, a, b - a)
            .map(|x| x.at)
            .ok_or_else(|| {
                format!(
                    "{from} runs along {host}, so a distance from it says nothing about where the opening is"
                )
            })
    }

    /// How far a face's corner is from its segment's end, as text that follows the walls'
    /// thickness: `Some(None)` where they are in one place, None where nothing says.
    fn corner_text(
        &self,
        corner: f64,
        room: Option<&([usize; 4], Ring, usize)>,
        start: bool,
        eps: f64,
    ) -> Option<Option<String>> {
        if corner.abs() <= eps {
            return Some(None);
        }
        let (faces, ring, k) = room?;
        ring.own[*k]?;
        // The wall round that corner: the room's next side, or the one before.
        let next = faces[if start { (k + 3) % 4 } else { (k + 1) % 4 }];
        let (t, text) = self.thickness_text(next)?;
        let share = [1.0, 0.5, -0.5, -1.0]
            .into_iter()
            .find(|x| (corner - x * t).abs() <= eps)?;
        Some(Some(match text {
            Some(text) => format!("({share}) * ({text})"),
            None => format!("({corner} mm)"),
        }))
    }

    /// The middle of the stretch of another room's wall that is this room's side.
    fn centred_in_shared(
        &mut self,
        ln: usize,
        name: &str,
        host: &Path,
        faces: &[usize; 4],
        k: usize,
        (origin, u, len): (DVec2, DVec2, f64),
    ) -> R<Value> {
        // The stretch between the sides either side of it.
        let [ta, tb] = [k, (k + 1) % 4].map(|i| (self.corner_at(faces, i) - origin).dot(u));
        let (lo, hi) = (ta.min(tb).max(0.0), ta.max(tb).min(len));
        let eps = 1e-6 * len.max(1.0);
        if lo <= eps && hi >= len - eps {
            return Ok(json!("centred"));
        }
        self.note(
            ln,
            format!(
                "{name} is centred in {host} as it is now: that wall is shared with a longer one, \
                 so it won't stay centred if the room changes size"
            ),
        );
        Ok(json!({ "from": "start", "between": [lo, hi] }))
    }

    /// Smaller than any real door or window: most likely a unit slip.
    fn warn_small(&mut self, ln: usize, name: &str, width: &Expr, w: f64) {
        if w >= 300.0 {
            return;
        }
        let units = self.s.editor.doc.units();
        let mut warning = format!("{name} is only {} wide", units.format_length(w));
        if width.plain().is_some() {
            warning.push_str(&format!(
                "; a plain number is in the drawing's unit ({}), so for inches write {}\" and for feet {}'",
                self.unit().symbol(),
                width.text,
                width.text
            ));
        }
        self.warnings
            .push(json!({ "line": ln, "warning": warning }));
    }

    /// An opening's jambs, where its cut starts and ends.
    pub(super) fn jambs(&self, id: drift_core::OpeningId) -> R<[EntityId; 2]> {
        jambs(self.doc(), id)
            .try_into()
            .map_err(|_| "that opening isn't in its wall any more".to_owned())
    }

    /// The ends of a room's side: two points, or, where those are only corners the walls
    /// make, the faces of the sides next to it, which a dimension can hold.
    pub(super) fn side_span(&self, path: &Path) -> Option<([EntityId; 2], [EntityId; 2])> {
        let (faces, ring, k) = self.room_side(path)?;
        if path
            .parts
            .last()
            .is_some_and(|p| matches!(p, Part::Index(_)))
        {
            return None;
        }
        let corners = self.ring_corners(&faces, &ring);
        let ends = [corners[k], corners[(k + 1) % 4]];
        let next = [(k + 3) % 4, (k + 1) % 4].map(|i| self.face_now(faces[i]).pieces[0]);
        Some((
            ends,
            if ends.iter().all(|p| self.is_node(*p)) {
                ends
            } else {
                next
            },
        ))
    }

    /// The walls of a room or a wall, by their ids.
    pub(super) fn walls_of(&self, obj: &Obj) -> Vec<WallId> {
        match obj {
            Obj::Rect {
                ring: Some(ring), ..
            } => {
                let own = ring.own.iter().flatten().map(|(w, _)| *w);
                let mut walls: Vec<WallId> = own.chain(ring.extra.iter().copied()).collect();
                walls.sort_unstable();
                walls.dedup();
                walls
            }
            Obj::Wall { wall, .. } => vec![*wall],
            _ => Vec::new(),
        }
    }

    /// Each room's sides and corners, a wall's faces and ends, as ids now.
    pub(super) fn put_walls(&self, name: &str, obj: &Obj, put: &mut dyn FnMut(String, EntityId)) {
        let face = |put: &mut dyn FnMut(String, EntityId), key: String, f: usize| {
            let now = self.face_now(f);
            if let [one] = now.pieces.as_slice() {
                put(key, *one);
            } else {
                for (k, p) in now.pieces.iter().enumerate() {
                    put(format!("{key}[{}]", k + 1), *p);
                }
            }
        };
        match obj {
            Obj::Rect {
                faces,
                outer,
                corners,
                ring,
            } => {
                let sides = [("", Some(*faces)), ("outer.", outer.map(|o| o.0))];
                for (at, faces) in sides {
                    let Some(faces) = faces else { continue };
                    let corners = ring
                        .as_ref()
                        .map_or(*corners, |r| self.ring_corners(&faces, r));
                    for i in 0..4 {
                        face(put, format!("{name}.{at}{}", NAMES[i]), faces[i]);
                        let c = ["sw", "se", "ne", "nw"][i];
                        put(format!("{name}.{at}{c}"), corners[i]);
                    }
                }
            }
            Obj::Wall { faces, wall } => {
                face(put, format!("{name}.left"), faces[0]);
                face(put, format!("{name}.right"), faces[1]);
                if let Some((_, [a, b])) = self.segment(*wall, 0) {
                    put(format!("{name}.start"), a);
                    put(format!("{name}.end"), b);
                }
                if let Some(axis) = self.axis(*wall) {
                    put(format!("{name}.axis"), axis);
                }
            }
            _ => {}
        }
    }

    /// A centred wall's centreline.
    pub(super) fn axis(&self, wall: WallId) -> Option<EntityId> {
        let w = self.doc().wall(wall)?;
        (w.justify == drift_core::Justify::Centre)
            .then(|| self.s.editor.wall_curves(wall).first().copied())
            .flatten()
    }

    /// An end of a wall made by `wall`: the point of its centreline there.
    pub(super) fn wall_end(&self, wall: WallId, end: usize) -> R<EntityId> {
        self.segment(wall, 0)
            .map(|(_, ends)| ends[end])
            .ok_or_else(|| "that wall is gone".to_owned())
    }
}
