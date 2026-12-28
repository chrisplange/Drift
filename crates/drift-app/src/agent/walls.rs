//! `add_walls`, `set_walls` and `add_openings`: walls as the Wall tool makes them, and the
//! doors, windows and openings in them (#314).

use drift_core::{
    Amount, DVec2, Document, EntityId, FaceKey, Hand, Justify, Kind, LineKind, Opening, OpeningAt,
    OpeningId, Part, Path, SegEnd, Station, Symbol, Wall, WallFace, WallId,
};
use drift_edit::editor::Editor;
use drift_edit::library::{hosted, sizes};
use drift_geom::walls::{Seg, free_spans, regen::centreline};
use serde_json::{Value, json};

use super::args;
use super::{Res, Session};

/// Points this close are one (mm; more for far-off geometry).
fn same(a: DVec2, b: DVec2) -> bool {
    a.distance(b) <= 1e-6 * a.abs().max_element().max(1.0)
}

fn number_after(v: &Value, prefix: char) -> Option<u32> {
    v.as_str()?.strip_prefix(prefix)?.parse().ok()
}

pub(super) fn wall_id(doc: &Document, v: &Value) -> Result<WallId, String> {
    let id = WallId(number_after(v, 'w').ok_or(format!("expected a wall's id (\"w1\"), got {v}"))?);
    doc.wall(id)
        .map(|_| id)
        .ok_or(format!("{id} is not a wall"))
}

pub(super) fn opening_id(doc: &Document, v: &Value) -> Result<OpeningId, String> {
    let id = OpeningId(
        number_after(v, 'o').ok_or(format!("expected an opening's id (\"o1\"), got {v}"))?,
    );
    doc.opening(id)
        .map(|_| id)
        .ok_or(format!("{id} is not an opening"))
}

/// A length: a number (mm), or text as typed, with the text kept when it uses variables.
struct Length {
    mm: f64,
    text: Option<String>,
}

impl Length {
    /// It as text to put in an expression.
    fn written(&self) -> String {
        self.text.clone().unwrap_or(format!("{} mm", self.mm))
    }
}

fn length(ed: &Editor, v: &Value, what: &str) -> Result<Length, String> {
    let out = match v {
        Value::Number(n) => Length {
            mm: n.as_f64().unwrap_or(f64::NAN),
            text: None,
        },
        Value::String(t) => {
            let e = ed
                .evaluate_text(t, Kind::Length)
                .map_err(|e| format!("`{what}`: {e}"))?;
            Length {
                mm: e.value,
                text: (!e.references.is_empty()).then_some(e.text),
            }
        }
        _ => return Err(format!("`{what}` must be a number or text, got {v}")),
    };
    if !out.mm.is_finite() || out.mm.abs() > 1e9 {
        return Err(format!("`{what}` is out of range"));
    }
    Ok(out)
}

/// The point of a wall's centreline at `p` that a new wall's end shares, so the two join
/// there. Not where a third wall runs through: there each end tees onto that wall.
fn node_at(doc: &Document, p: DVec2) -> Option<EntityId> {
    let mut node = None;
    for (_, wall) in doc.walls() {
        let Ok((segs, points, _)) = centreline(doc, wall) else {
            continue;
        };
        let here = |id: &&EntityId| doc.point(**id).is_ok_and(|q| same(p, q));
        if let Some(id) = points.iter().find(here) {
            node = node.or(Some(*id));
        } else if segs.iter().any(|s| within(s, p)) {
            return None;
        }
    }
    node
}

/// Whether a wall to go through `at`, along `run`, joins one there is: at a point of either's
/// centreline, or where the two cross.
fn meets(doc: &Document, wall: &Wall, at: &[DVec2], run: &[Seg]) -> bool {
    let Ok((segs, points, _)) = centreline(doc, wall) else {
        return false;
    };
    let its: Vec<DVec2> = points.iter().filter_map(|p| doc.point(*p).ok()).collect();
    let on = |p: &DVec2| its.iter().any(|q| same(*p, *q)) || segs.iter().any(|s| within(s, *p));
    let across = |s: &Seg| wall.cross && segs.iter().any(|o| crossing(s, o));
    at.iter().any(on) || (run.iter()).any(|s| its.iter().any(|q| within(s, *q)) || across(s))
}

/// Whether two straight segments cross between their ends.
fn crossing(s: &Seg, o: &Seg) -> bool {
    let (Seg::Line { a, b }, Seg::Line { a: c, b: d }) = (*s, *o) else {
        return false;
    };
    let side = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// Whether `p` is on a straight segment, between its ends.
fn within(s: &Seg, p: DVec2) -> bool {
    let Seg::Line { a, b } = *s else {
        return false;
    };
    let Some(d) = (b - a).try_normalize() else {
        return false;
    };
    let u = (p - a).dot(d);
    u > 0.0 && u < a.distance(b) && same(p, a + d * u)
}

/// The wall whose centreline runs through `p`, and which of its segments.
fn host_at(doc: &Document, p: DVec2) -> Option<(WallId, u16)> {
    doc.walls().find_map(|(id, wall)| {
        let (segs, ..) = centreline(doc, wall).ok()?;
        let k = segs.iter().position(|s| within(s, p))?;
        Some((id, k as u16))
    })
}

/// Where a wall drawn from `from` to `end` meets the centreline of the wall `end` is at the
/// face of, or in. None where it is in none, or runs along it.
fn onto_wall(doc: &Document, end: DVec2, from: DVec2) -> Option<DVec2> {
    let u = (end - from).try_normalize()?;
    let mut found: Option<DVec2> = None;
    for (_, wall) in doc.walls() {
        let Ok((segs, ..)) = centreline(doc, wall) else {
            continue;
        };
        let (left, right) = wall.offsets();
        for s in segs {
            let Seg::Line { a, b } = s else { continue };
            let Some(d) = (b - a).try_normalize() else {
                continue;
            };
            let eps = 1e-6 * end.abs().max_element().max(1.0);
            let off = d.perp_dot(end - a);
            // (Beyond a sharp angle, the centreline is too far on to be what was meant.)
            if off > left + eps || off < right - eps || u.perp_dot(d).abs() < 0.2 {
                continue;
            }
            let Some(x) = drift_geom::intersect::line_line(end, u, a, b - a) else {
                continue;
            };
            let on = (x.at - a).dot(d);
            if on < -eps || on > a.distance(b) + eps || (x.at - from).dot(u) <= eps {
                continue;
            }
            // (The nearest, where it is in two.)
            if found.is_none_or(|f| x.at.distance(end) < f.distance(end)) {
                found = Some(x.at);
            }
        }
    }
    found
}

/// Which side of its line a wall lies on, as its record has it (the line is then its other
/// face).
fn justify(side: Option<&str>) -> Result<Justify, String> {
    Ok(match side.unwrap_or("centre") {
        "centre" | "center" => Justify::Centre,
        "left" => Justify::Right,
        "right" => Justify::Left,
        other => return Err(format!("unknown side `{other}` (left, right or centre)")),
    })
}

fn side_name(j: Justify) -> &'static str {
    match j {
        Justify::Centre => "centre",
        Justify::Right => "left",
        Justify::Left => "right",
    }
}

fn thickness(ed: &Editor, v: &Value) -> Result<Length, String> {
    let t = length(ed, v, "thickness")?;
    if t.mm <= 0.0 {
        return Err("a wall's thickness must be more than 0".into());
    }
    Ok(t)
}

/// The `height` of a wall being added or changed: its own, or none where it is null (as the
/// drawing's walls are).
fn own_height(ed: &Editor, a: &Value) -> Result<Option<Option<Amount>>, String> {
    match a.get("height") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(v) => {
            let h = length(ed, v, "height")?;
            let h = Amount {
                value: h.mm,
                expr: h.text,
            };
            if !h.is_height() {
                return Err("a wall's height must be more than 0".into());
            }
            Ok(Some(Some(h)))
        }
    }
}

fn refused(ed: &mut Editor, or: &str) -> String {
    ed.out.notice.take().unwrap_or_else(|| or.to_owned())
}

pub(super) fn add_walls(s: &mut Session, a: &Value) -> Res {
    let list = args::array(a, "walls")?;
    if list.is_empty() {
        return Err("`walls` is empty".into());
    }
    let mut made = Vec::new();
    let mut added = 0;
    for (i, w) in list.iter().enumerate() {
        let (v, n) = add_wall(s, w).map_err(|e| format!("walls[{i}]: {e}"))?;
        made.push(v);
        added += n;
    }
    Ok(json!({ "walls": made, "relations_added": added }))
}

fn add_wall(s: &mut Session, w: &Value) -> Result<(Value, usize), String> {
    let closed = args::opt_bool(w, "closed")?.unwrap_or(false);
    let auto = args::opt_bool(w, "auto_relations")?.unwrap_or(true);
    let t = thickness(
        &s.editor,
        w.get("thickness").ok_or("`thickness` is required")?,
    )?;
    let height = own_height(&s.editor, w)?.flatten();
    let side = justify(args::opt_str(w, "side")?)?;
    let doc = &s.editor.doc;
    let mut layer = args::opt_layer(doc, w, "layer")?.unwrap_or(doc.current_layer());
    // Where each point is: a place, or a point's (whose place it takes).
    let list = args::array(w, "points")?;
    let least = if closed { 3 } else { 2 };
    if list.len() < least || list.len() > 1000 {
        return Err(format!("`points` needs {least} to 1000 points"));
    }
    let mut at = Vec::with_capacity(list.len());
    for v in list {
        at.push(if v.is_string() {
            let id = args::entity(doc, v)?;
            doc.point(id).map_err(|_| format!("{id} is not a point"))?
        } else {
            args::vec2(v)?
        });
    }
    let n = at.len();
    if !closed {
        // An end at another wall's face, or inside it, runs on to its centreline and joins
        // it, as the Wall tool's do.
        for (end, before) in [(0, 1), (n - 1, n - 2)] {
            if let Some(p) = onto_wall(doc, at[end], at[before]) {
                at[end] = p;
            }
        }
    }
    let next = |i: usize| (i + 1) % n;
    let sides = if closed { n } else { n - 1 };
    // On the layer of a wall it joins, if that is one of those named and not locked.
    let (mut matched, mut met) = (None, Vec::new());
    if w.get("with_layer_of").is_some() {
        let run: Vec<Seg> = (0..sides)
            .map(|i| Seg::Line {
                a: at[i],
                b: at[next(i)],
            })
            .collect();
        for v in args::array(w, "with_layer_of")? {
            let other = wall_id(doc, v)?;
            let Some(wall) = doc.wall(other).filter(|wall| meets(doc, wall, &at, &run)) else {
                continue;
            };
            met.push((other, wall.layer));
            if matched.is_none() && doc.layer(wall.layer).is_some_and(|l| !l.locked) {
                layer = wall.layer;
                matched = Some(other);
            }
        }
    }
    met.retain(|(_, on)| *on != layer);
    if (0..sides).any(|i| same(at[i], at[next(i)])) {
        return Err("two points in a row are in the same place".into());
    }
    let nodes: Vec<Option<EntityId>> = at.iter().map(|p| node_at(doc, *p)).collect();
    let hosts = [0, n - 1].map(|i| {
        (!closed && nodes[i].is_none())
            .then(|| host_at(doc, at[i]))
            .flatten()
    });

    let ed = &mut s.editor;
    let poche = ed.wall_poche_now();
    ed.doc.begin();
    let points: Vec<EntityId> = at
        .iter()
        .zip(&nodes)
        .map(|(p, node)| node.unwrap_or_else(|| ed.doc.add_point(*p)))
        .collect();
    let build = (|| -> Result<(WallId, Vec<EntityId>), drift_core::DocumentError> {
        let mut curves = Vec::with_capacity(sides);
        for i in 0..sides {
            let line = ed.doc.add_line(points[i], points[next(i)])?;
            ed.doc.set_style(line, LineKind::Construction);
            ed.doc.set_entity_layer(line, layer)?;
            curves.push(line);
        }
        let centre = ed.doc.add_path(Path {
            curves: curves.clone(),
            closed,
        })?;
        let mut wall = Wall::new(centre, t.mm, layer);
        wall.thickness_expr = t.text.clone();
        wall.height = height;
        wall.justify = side;
        wall.poche = poche;
        for (end, host) in wall.ends.iter_mut().zip(hosts) {
            end.tee = host;
        }
        Ok((ed.doc.add_wall(wall)?, curves))
    })();
    let (id, curves) = match build {
        Ok(made) => made,
        Err(e) => {
            ed.doc.rollback();
            ed.sync();
            return Err(e.to_string());
        }
    };
    if !ed.commit("Wall") || ed.doc.wall(id).is_none() {
        return Err(refused(ed, "the wall could not be made"));
    }
    // (Once it is the wall's: a wall relates only to walls, #313.)
    let mut added = 0;
    if auto {
        for (i, &line) in curves.iter().enumerate() {
            let d = at[next(i)] - at[i];
            if let Some(c) = drift_core::rules::axis_relation(line, d)
                && ed.add_constraints("Relation", &[c]).is_ok()
            {
                added += 1;
            }
        }
        ed.out.pending_driven = None;
    }
    let names = |v: &[EntityId]| v.iter().map(|e| args::id(*e)).collect::<Vec<_>>();
    let joined: Vec<Value> = [0, n - 1]
        .into_iter()
        .filter(|i| nodes[*i].is_some())
        .map(|i| args::id(points[i]))
        .collect();
    let mut v = json!({
        "id": id.to_string(), "centreline": names(&curves), "points": names(&points),
    });
    if !joined.is_empty() {
        v["joined_at"] = json!(joined);
    }
    if let Some(other) = matched {
        v["on_layer_of"] = json!(other.to_string());
    }
    if !met.is_empty() {
        let ids: Vec<String> = met.iter().map(|(w, _)| w.to_string()).collect();
        v["parted_from"] = json!(ids);
    }
    Ok((v, added))
}

pub(super) fn set_walls(s: &mut Session, a: &Value) -> Res {
    let ids: Vec<WallId> = args::array(a, "ids")?
        .iter()
        .map(|v| wall_id(&s.editor.doc, v))
        .collect::<Result<_, _>>()?;
    let t = match a.get("thickness") {
        None | Some(Value::Null) => None,
        Some(v) => Some(thickness(&s.editor, v)?),
    };
    let side = match args::opt_str(a, "side")? {
        Some(x) => Some(justify(Some(x))?),
        None => None,
    };
    let fill = match a.get("fill") {
        None | Some(Value::Null) => None,
        Some(f) if args::opt_str(f, "kind")? == Some("none") => Some(None),
        Some(f) => Some(Some(super::edit::fill_style(s, f)?)),
    };
    let height = own_height(&s.editor, a)?;
    if t.is_none() && height.is_none() && side.is_none() && fill.is_none() {
        return Err("give a `thickness`, a `height`, a `side` or a `fill`".into());
    }
    let ed = &mut s.editor;
    ed.out.notice = None;
    let changed = ed.edit_walls(&ids, "Walls", |w| {
        if let Some(t) = &t {
            w.thickness = t.mm;
            w.thickness_expr = t.text.clone();
        }
        if let Some(h) = &height {
            w.height = h.clone();
        }
        if let Some(j) = side {
            w.justify = j;
        }
        if let Some(f) = &fill {
            w.poche = f.clone();
        }
    });
    if !changed && ed.out.notice.is_some() {
        return Err(refused(ed, ""));
    }
    Ok(json!({ "walls": ids.iter().map(|w| w.to_string()).collect::<Vec<_>>() }))
}

/// The library family a statement's word and width mean, and the sizes it comes in: the row
/// of just that width, or else of the nearest.
fn size_row(
    set: &'static sizes::SizeSet,
    kind: &str,
    family: Option<&str>,
    width: f64,
) -> Result<Option<(&'static sizes::SizeRow, bool)>, String> {
    let widest = |f: &str| set.rows_of(f).map(|r| r.leaf.0).fold(0.0, f64::max);
    let family = match (family, kind) {
        (Some(f), _) => {
            hosted::family(f)
                .ok_or_else(|| {
                    let known: Vec<&str> = hosted::FAMILIES.iter().map(|f| f.id).collect();
                    format!("unknown family `{f}` ({})", known.join(", "))
                })?
                .id
        }
        (None, "door") if width > widest("door.single") + 1.0 => "door.double",
        (None, "door") => "door.single",
        (None, "window") if set.metric => "window.fixed",
        (None, "window") => "window.double-hung",
        (None, "opening") => return Ok(None),
        (None, other) => {
            return Err(format!("unknown kind `{other}` (door, window or opening)"));
        }
    };
    let row = set
        .rows_of(family)
        .min_by(|a, b| {
            (a.leaf.0 - width)
                .abs()
                .total_cmp(&(b.leaf.0 - width).abs())
        })
        .ok_or_else(|| format!("the drawing's size set has no `{family}`"))?;
    Ok(Some((row, (row.leaf.0 - width).abs() < 0.5)))
}

pub(super) fn add_openings(s: &mut Session, a: &Value) -> Res {
    let list = args::array(a, "openings")?;
    if list.is_empty() {
        return Err("`openings` is empty".into());
    }
    let made = list
        .iter()
        .enumerate()
        .map(|(i, o)| add_opening(s, o).map_err(|e| format!("openings[{i}]: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "openings": made }))
}

fn add_opening(s: &mut Session, o: &Value) -> Res {
    let ed = &mut s.editor;
    let wall = wall_id(&ed.doc, o.get("wall").ok_or("`wall` is required")?)?;
    let seg = args::opt_f64(o, "segment")?.unwrap_or(0.0);
    let host = (seg >= 0.0 && seg < f64::from(u16::MAX) && seg.fract() == 0.0)
        .then(|| ed.opening_host(wall, seg as u16))
        .flatten()
        .ok_or_else(|| format!("{wall} has no segment {seg} (they count from 0)"))?;
    let seg = seg as u16;
    let len = host.seg.length();
    let kind = args::str_(o, "kind")?;
    let size = length(ed, o.get("width").ok_or("`width` is required")?, "width")?;
    if size.mm <= 0.0 {
        return Err("`width` must be more than 0".into());
    }
    let row = size_row(ed.size_set(), kind, args::opt_str(o, "family")?, size.mm)?;
    // The cut is wider than the door by its frame.
    let frame = row.map_or(0.0, |(r, _)| r.opening.0 - r.leaf.0);
    let cut = size.mm + frame;
    let cut_text = size.text.as_ref().map(|t| {
        if frame == 0.0 {
            t.clone()
        } else {
            format!("({t}) + {frame} mm")
        }
    });
    let at = place(ed, o.get("at"), cut, cut_text.as_deref())?;
    // Where a wall's length or another opening leaves room for it.
    let start = at.start_on(len, cut);
    let free = free_spans(&ed.doc, wall, seg, None);
    if !free
        .iter()
        .any(|(a, b)| start >= a - 1e-6 && start + cut <= b + 1e-6)
    {
        let units = ed.doc.units();
        let longest = free.iter().map(|(a, b)| b - a).fold(0.0, f64::max);
        return Err(format!(
            "a {} opening there doesn't fit: it would run past the end of the wall or into \
             another opening (the longest free stretch of that wall is {})",
            units.format_length(cut),
            units.format_length(longest)
        ));
    }
    let layer = args::opt_layer(&ed.doc, o, "layer")?;
    let sill = match o.get("sill") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let l = length(ed, v, "sill")?;
            let sill = Amount {
                value: l.mm,
                expr: l.text,
            };
            if !sill.is_sill() {
                return Err("an opening's sill can't be below the floor".into());
            }
            Some(sill)
        }
    };
    let mut op = Opening::new(wall, seg, cut);
    // (The wall's own layer isn't set: the opening follows it.)
    op.layer = layer.filter(|l| ed.doc.wall(wall).is_some_and(|w| w.layer != *l));
    op.at = at;
    op.width_expr = cut_text;
    op.leaf = size.mm;
    op.sill = sill;
    if let Some((r, exact)) = row {
        op.height = r.opening.1;
        op.symbol = Symbol::Library {
            family: r.family.to_owned(),
            type_name: if exact { r.name.clone() } else { String::new() },
        };
    }
    op.facing = match args::opt_str(o, "swing")?.unwrap_or("left") {
        "left" => WallFace::Left,
        "right" => WallFace::Right,
        other => return Err(format!("unknown swing `{other}` (left or right)")),
    };
    // The record has the hinge as seen from the face it swings to.
    let first = match args::opt_str(o, "hinge")?.unwrap_or("start") {
        "start" => true,
        "end" => false,
        other => return Err(format!("unknown hinge `{other}` (start or end)")),
    };
    op.hand = if (op.facing == WallFace::Right) == first {
        Hand::Left
    } else {
        Hand::Right
    };
    ed.doc.begin();
    let id = match ed.doc.add_opening(op) {
        Ok(id) => id,
        Err(e) => {
            ed.doc.rollback();
            ed.sync();
            return Err(e.to_string());
        }
    };
    if !ed.commit("Opening") || ed.doc.opening(id).is_none() {
        return Err(refused(ed, "the opening could not be made"));
    }
    let jambs: Vec<Value> = jambs(&ed.doc, id).iter().map(|e| args::id(*e)).collect();
    Ok(json!({
        "id": id.to_string(), "cut": args::num(cut), "jambs": jambs,
        "family": row.map(|(r, _)| r.family),
    }))
}

/// Where along its segment an opening goes, from the `at` argument.
fn place(
    ed: &Editor,
    at: Option<&Value>,
    cut: f64,
    cut_text: Option<&str>,
) -> Result<OpeningAt, String> {
    let at = match at {
        None | Some(Value::Null) => return Ok(OpeningAt::Centred),
        Some(v) if v.as_str() == Some("centred") => return Ok(OpeningAt::Centred),
        Some(v) if v.is_object() => v,
        Some(v) => return Err(format!("`at` is \"centred\" or an object, got {v}")),
    };
    let end = match args::opt_str(at, "from")?.unwrap_or("start") {
        "start" => SegEnd::Start,
        "end" => SegEnd::End,
        other => return Err(format!("unknown end `{other}` (start or end)")),
    };
    if let Some(v) = at.get("offset") {
        let l = length(ed, v, "offset")?;
        return Ok(OpeningAt::From {
            end,
            offset: l.mm,
            expr: l.text,
        });
    }
    let ab = args::array(at, "between")
        .map_err(|_| "`at` needs an `offset`, or two distances `between` which to centre it")?;
    let [a, b] = ab.as_slice() else {
        return Err("`between` is two distances".into());
    };
    let (a, b) = (length(ed, a, "between")?, length(ed, b, "between")?);
    let linked = a.text.is_some() || b.text.is_some() || cut_text.is_some();
    let cut_written = cut_text.map_or(format!("{cut} mm"), str::to_owned);
    Ok(OpeningAt::From {
        end,
        offset: (a.mm + b.mm - cut) / 2.0,
        expr: linked.then(|| {
            format!(
                "(({}) + ({}) - ({cut_written})) / 2",
                a.written(),
                b.written()
            )
        }),
    })
}

/// An opening's jambs: the edges across the wall where its cut starts and ends.
pub(super) fn jambs(doc: &Document, id: OpeningId) -> Vec<EntityId> {
    let Some(o) = doc.opening(id) else {
        return Vec::new();
    };
    let Some(w) = doc.wall(o.wall) else {
        return Vec::new();
    };
    (0..2)
        .filter_map(|k| {
            w.made
                .curves
                .get(&FaceKey {
                    seg: o.seg,
                    part: Part::Jamb,
                    from: Station::Jamb(id, k),
                })
                .copied()
        })
        .collect()
}

/// The walls and openings, for `drawing_info`.
pub(super) fn list(ed: &Editor) -> (Vec<Value>, Vec<Value>) {
    let doc = &ed.doc;
    let walls = doc
        .walls()
        .map(|(id, w)| {
            let centre: Vec<Value> = ed.wall_curves(id).iter().map(|e| args::id(*e)).collect();
            let mut v = json!({
                "id": id.to_string(), "thickness_mm": args::num(w.thickness),
                "side": side_name(w.justify), "centreline": centre,
            });
            if let Some(h) = doc.height_of(w) {
                v["height_mm"] = args::num(h);
            }
            v
        })
        .collect();
    let openings = doc
        .openings()
        .map(|(id, o)| {
            let mut v = json!({
                "id": id.to_string(), "wall": o.wall.to_string(), "segment": o.seg,
                "width_mm": args::num(o.leaf), "cut_mm": args::num(o.width),
                "family": match &o.symbol {
                    Symbol::Library { family, .. } => json!(family),
                    Symbol::Void => Value::Null,
                },
            });
            if let Some(s) = &o.sill {
                v["sill_mm"] = args::num(s.value);
            }
            v
        })
        .collect();
    (walls, openings)
}
