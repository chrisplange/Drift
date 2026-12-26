//! Angles about a point in the file (54.15): as the angle between two lines, one from the corner to
//! each side point, which builds before them know and hold. Where the drawing has no such line, the
//! file carries one of construction, marked as only an *arm* of the angle.
//!
//! Only the file has them so. They are made as it is written ([`with_arms`]) and taken out again
//! before anything else reads it ([`take_arms`]), so an arm is no entity of the drawing's. Its id is
//! the one it had in the file the drawing was read from ([`Metadata::arms`](crate::Metadata::arms)),
//! or else one after the drawing's last.
//!
//! An older build shows arms as the construction lines they are, and can change what they join, or
//! the angle: what was made of them there is read as it is drawn. An arm it used for something else
//! is a line of the drawing's from then on.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{DVec2, Document, EntityId, EntityKind, LayerId, LineKind};
use serde_json::Value;

use crate::{ConstraintRecord, EntityRecord};

/// What an angle about a point is called between here and the rest of the reader and writer: in no
/// file.
pub(crate) const KIND: &str = "point_angle";

/// The parts of a record that say which angle it is.
pub(crate) struct Names<'a> {
    pub kind: &'a mut String,
    pub point: &'a mut Option<String>,
    pub a: &'a mut Option<String>,
    pub b: &'a mut Option<String>,
    pub by_points: &'a mut bool,
}

/// The lines angles are written between.
pub(crate) struct Arms<'a> {
    doc: &'a Document,
    /// The drawing's own lines by their ends (the lowest id of each).
    own: BTreeMap<[EntityId; 2], EntityId>,
    made: Vec<([EntityId; 2], EntityId)>,
    /// The ids arms had in the file the drawing was read from.
    kept: &'a BTreeMap<[EntityId; 2], EntityId>,
    /// What something else makes, or is a wall's: an older build makes it again, or cuts it from
    /// the arm.
    made_ones: drift_core::Owners,
    next: u32,
}

impl<'a> Arms<'a> {
    /// For the angles of `doc`; `None` where it has none to write.
    pub(crate) fn of(
        doc: &'a Document,
        kept: &'a BTreeMap<[EntityId; 2], EntityId>,
    ) -> Option<Self> {
        let is =
            |c: &drift_core::Constraint| matches!(c, drift_core::Constraint::PointAngle { .. });
        let on_sheets = || {
            let all = doc.sheets().flat_map(|(_, s)| s.annotations.values());
            all.filter_map(|a| match a {
                drift_core::SheetAnnotation::Dimension { measure, .. } => Some(measure),
                _ => None,
            })
            .any(is)
        };
        if !(doc.constraints().any(|(_, c)| is(c))
            || doc.measurements().any(|(_, c)| is(c))
            || on_sheets())
        {
            return None;
        }
        let owners = doc.wall_owners();
        let mut own = BTreeMap::new();
        for (id, e) in doc.iter().filter(|(id, _)| !owners.generated(*id)) {
            if let EntityKind::Line { a, b } = e.kind {
                own.entry([a.min(b), a.max(b)]).or_insert(id);
            }
        }
        let ids = doc.iter().map(|(id, _)| id);
        let copies = doc.block_refs_in_use().into_iter().map(|(id, _)| id);
        let all = ids.chain(copies).chain(kept.values().copied());
        let last = all.map(|id| id.0).max().unwrap_or(0);
        Some(Self {
            doc,
            own,
            made: Vec::new(),
            kept,
            made_ones: owners,
            next: last.saturating_add(1),
        })
    }

    /// Write the angle `r` names by three points as one between two lines. False where it can't be
    /// written so: on a point something else makes, or a wall's.
    pub(crate) fn name(&mut self, r: Names) -> bool {
        if r.kind != KIND {
            return true;
        }
        let id = |s: &Option<String>| crate::parse_id(s.as_deref()?).ok();
        let (Some(at), Some(a), Some(b)) = (id(r.point), id(r.a), id(r.b)) else {
            return false;
        };
        let made = |p: &EntityId| self.made_ones.generated(*p) || self.made_ones.build(*p);
        if [at, a, b].iter().any(made) {
            return false;
        }
        let lines = [a, b].map(|p| self.line(at, p).to_string());
        let [a, b] = lines;
        "angle".clone_into(r.kind);
        (*r.point, *r.a, *r.b) = (None, Some(a), Some(b));
        *r.by_points = true;
        true
    }

    fn line(&mut self, at: EntityId, p: EntityId) -> EntityId {
        let ends = [at.min(p), at.max(p)];
        if let Some(id) = self.own.get(&ends) {
            return *id;
        }
        let same = |([a, b], _): &&([EntityId; 2], EntityId)| [*a.min(b), *a.max(b)] == ends;
        if let Some((_, id)) = self.made.iter().find(same) {
            return *id;
        }
        // (One an entity has taken since is that one's.)
        let kept = self.kept.get(&[at, p]).copied();
        let id = kept.filter(|id| self.doc.get(*id).is_none() && !self.doc.is_block_ref(*id));
        let id = id.unwrap_or_else(|| {
            let id = EntityId(self.next);
            self.next = self.next.saturating_add(1);
            id
        });
        self.made.push(([at, p], id));
        id
    }

    /// The arms that were made, each on its corner's layer: or on another, if that is locked (a line
    /// there would hold its ends where they are) or has a fill bounded by construction lines (an
    /// older build takes every such line of its layer for that fill's).
    pub(crate) fn records(self) -> Vec<EntityRecord> {
        let doc = self.doc;
        let bounded: BTreeSet<LayerId> = (doc.fills())
            .filter(|(_, f)| {
                let mut edges = f.boundary.iter().filter_map(|e| doc.get(*e));
                edges.any(|e| e.style == LineKind::Construction)
            })
            .map(|(_, f)| f.layer)
            .collect();
        let locked = |l: LayerId| doc.layer(l).is_none_or(|l| l.locked);
        let layer = |at: EntityId| {
            let own = doc.get(at).map_or(LayerId::DEFAULT, |e| e.layer);
            let all = || std::iter::once(own).chain(doc.layers().map(|(id, _)| id));
            let free = all().find(|l| !locked(*l) && !bounded.contains(l));
            free.or_else(|| all().find(|l| !locked(*l))).unwrap_or(own)
        };
        let made = self.made.iter().map(|([at, p], id)| {
            let kind = EntityKind::Line { a: *at, b: *p };
            let mut e = drift_core::Entity::new(kind);
            (e.style, e.layer) = (LineKind::Construction, layer(*at));
            let mut r = crate::record(*id, &e);
            if let EntityRecord::Line { arm, .. } = &mut r {
                *arm = true;
            }
            r
        });
        made.collect()
    }
}

/// The value of an angle about a point as an angle between lines has it, which are the same half a
/// turn round: and the whole of it, where that isn't it.
pub(crate) fn halved(r: &mut ConstraintRecord) {
    if let Some(d) = r.degrees.filter(|d| *d >= 180.0) {
        (r.degrees, r.reads) = (Some(d - 180.0), Some(d));
    }
}

/// The angle records of a file: relations, measurements and what sheets' dimensions measure.
fn records<'a>(file: &'a mut Value, each: &mut dyn FnMut(&'a mut serde_json::Map<String, Value>)) {
    let Some(file) = file.as_object_mut() else {
        return;
    };
    for (key, table) in file.iter_mut() {
        let rows = table.as_array_mut().into_iter().flatten();
        match key.as_str() {
            "constraints" | "measurements" => {
                rows.filter_map(Value::as_object_mut).for_each(&mut *each);
            }
            "sheets" => {
                for sheet in rows {
                    let own = sheet.get_mut("annotations").and_then(Value::as_array_mut);
                    let measures = own
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a.get_mut("measure"));
                    measures
                        .filter_map(Value::as_object_mut)
                        .for_each(&mut *each);
                }
            }
            _ => {}
        }
    }
}

fn text<'a>(r: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    r.get(key)?.as_str()
}

/// What is written in a file in someone's own words, or worked out: `e4` there is no entity.
const WORDS: [&str; 41] = [
    "name",
    "text",
    "title",
    "number",
    "notes",
    "note",
    "description",
    "words",
    "label",
    "mark",
    "prefix",
    "suffix",
    "above",
    "below",
    "expr",
    "width_expr",
    "offset_expr",
    "values",
    "value",
    "fields",
    "custom",
    "company",
    "client",
    "address",
    "author",
    "checked",
    "status",
    "date",
    "material",
    "key",
    "type",
    "type_name",
    "family",
    "title_text",
    "file_names",
    "rows",
    "font",
    "drawing",
    "by",
    "rev",
    "sheet",
];

/// What is so where it is one word: a list, or a record, there names what it is of.
const ONE_WORD: [&str; 3] = ["source", "group", "to"];

/// How often each of `of` is named anywhere in `v`, but in [`WORDS`].
fn count(v: &Value, of: &mut BTreeMap<String, usize>) {
    match v {
        Value::String(s) => {
            if let Some(n) = of.get_mut(s) {
                *n += 1;
            }
        }
        Value::Array(all) => all.iter().for_each(|v| count(v, of)),
        Value::Object(all) => count_row(all, "", of),
        _ => {}
    }
}

/// [`count`] in a record, but for its `except`.
fn count_row(r: &serde_json::Map<String, Value>, except: &str, of: &mut BTreeMap<String, usize>) {
    for (key, v) in r {
        let word = ONE_WORD.contains(&key.as_str()) && v.is_string();
        if key == except || word || WORDS.contains(&key.as_str()) {
            continue;
        }
        count(v, of);
        if let Some(n) = of.get_mut(key) {
            *n += 1;
        }
    }
}

/// The arms' ids in a file, each by its angle's corner and side point.
pub(crate) type Ids = BTreeMap<[EntityId; 2], EntityId>;

/// `file` without what this build writes angles about a point with, in it or in a sketch in it: to
/// see whether a file has anything else that this build doesn't write for it. An arm an older build
/// left with no angle, or a mark on what is no such angle now, is nothing a newer one wrote.
pub(crate) fn unmarked(file: &str) -> Option<String> {
    fn strip(v: &mut Value) {
        match v {
            Value::Array(all) => {
                all.retain(|r| r.get("arm") != Some(&Value::Bool(true)));
                all.iter_mut().for_each(strip);
            }
            Value::Object(r) => {
                if r.get("type").is_some_and(|t| t == "angle") {
                    r.remove("by_points");
                    r.remove("reads");
                }
                r.values_mut().for_each(strip);
            }
            _ => {}
        }
    }
    if !(file.contains("\"arm\"") || file.contains("\"by_points\"")) {
        return None;
    }
    let mut v = serde_json::from_str(file).ok()?;
    strip(&mut v);
    serde_json::to_string(&v).ok()
}

/// Take the arms out of `file` (as it was read), and name the angles between them by their points.
/// One whose lines no longer meet at a corner is the angle between them.
pub(crate) fn take_arms(file: &mut Value) -> Ids {
    let mut ids = Ids::new();
    // (Most drawings have none: their every line and point is not looked up for them.)
    let mut any = false;
    records(file, &mut |r| any |= r.contains_key("by_points"));
    let Some(rows) = file.get("entities").and_then(Value::as_array) else {
        return ids;
    };
    if !any && !rows.iter().any(|r| r.get("arm").is_some()) {
        return ids;
    }
    let mut lines: BTreeMap<String, [String; 2]> = BTreeMap::new();
    let mut points: BTreeMap<String, DVec2> = BTreeMap::new();
    // (Each arm, and how often it is named.)
    let mut arms: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows.iter().filter_map(Value::as_object) {
        let Some(id) = text(r, "id") else { continue };
        if let (Some("line"), Some(a), Some(b)) = (text(r, "type"), text(r, "a"), text(r, "b")) {
            lines.insert(id.to_owned(), [a.to_owned(), b.to_owned()]);
            if r.get("arm") == Some(&Value::Bool(true)) {
                arms.insert(id.to_owned(), 0);
            }
        }
        let at = r.get("at").and_then(Value::as_array);
        if let Some([x, y]) = at.map(Vec::as_slice)
            && let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
        {
            points.insert(id.to_owned(), DVec2::new(x, y));
        }
    }
    // (But not in the sketch of an option or a block, whose ids are its own.)
    if let Some(tables) = file.as_object() {
        for (key, table) in tables {
            let rows = table
                .as_array()
                .filter(|_| key == "options" || key == "blocks");
            let Some(rows) = rows else {
                count(table, &mut arms);
                continue;
            };
            for row in rows.iter().filter_map(Value::as_object) {
                count_row(row, "sketch", &mut arms);
            }
        }
    }
    // (An arm is named by itself, and by each angle it is of: by anything more, it is a line.)
    let mut named: BTreeMap<String, usize> = arms.keys().map(|id| (id.clone(), 1)).collect();
    records(file, &mut |r| {
        if r.remove("by_points") != Some(Value::Bool(true)) || text(r, "type") != Some("angle") {
            return;
        }
        let reads = r.remove("reads").and_then(|v| v.as_f64());
        let ends = |key| lines.get(text(r, key)?);
        let (Some(la), Some(lb)) = (ends("a"), ends("b")) else {
            return;
        };
        let shared: Vec<&String> = la.iter().filter(|p| lb.contains(p)).collect();
        let [at] = shared[..] else { return };
        let side = |l: &[String; 2]| l.iter().find(|p| *p != at).cloned();
        let (Some(a), Some(b)) = (side(la), side(lb)) else {
            return;
        };
        for (key, p) in [("a", &a), ("b", &b)] {
            let Some(id) = text(r, key) else { continue };
            if let Some(n) = named.get_mut(id) {
                *n += 1;
                let parsed = [at.as_str(), p, id].map(|s| crate::parse_id(s).ok());
                if let [Some(at), Some(p), Some(id)] = parsed {
                    ids.insert([at, p], id);
                }
            }
        }
        if let Some(d) = r.get("degrees").and_then(Value::as_f64) {
            let place = |p: &String| points.get(p).copied();
            let drawn = (|| {
                let c = place(at)?;
                let (u, v) = (place(&a)? - c, place(&b)? - c);
                Some(u.perp_dot(v).atan2(u.dot(v)).to_degrees())
            })();
            r.insert("degrees".into(), whole(d, reads, drawn).into());
        }
        let corner = Value::String(at.clone());
        r.insert("type".into(), KIND.into());
        r.insert("point".into(), corner);
        r.insert("a".into(), a.into());
        r.insert("b".into(), b.into());
    });
    let Some(rows) = file.get_mut("entities").and_then(Value::as_array_mut) else {
        return ids;
    };
    rows.retain_mut(|r| {
        let id = r.get("id").and_then(Value::as_str).unwrap_or_default();
        let Some(times) = arms.get(id) else {
            return true;
        };
        let only = named.get(id).is_some_and(|n| times <= n);
        if !only && let Some(r) = r.as_object_mut() {
            r.remove("arm");
        }
        !only
    });
    ids
}

/// The angle about a point that `degrees` between its lines is: that or half a turn more, whichever
/// is nearer to how it is `drawn`; to the last digit where it is what the file says it `reads`.
fn whole(degrees: f64, reads: Option<f64>, drawn: Option<f64>) -> f64 {
    let turn = drift_core::constraint::full_turn;
    let apart = |x: f64, y: f64| {
        let d = turn(x - y);
        d.min(360.0 - d)
    };
    let half = degrees.rem_euclid(180.0);
    let drawn = drawn.or(reads).unwrap_or(degrees);
    let is = if apart(half, drawn) <= apart(half + 180.0, drawn) {
        half
    } else {
        half + 180.0
    };
    match reads {
        Some(r) if apart(r, is) < 1e-9 => turn(r),
        _ => turn(is),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_angle_is_the_one_drawn() {
        assert_eq!(whole(30.0, None, Some(29.0)), 30.0);
        assert_eq!(whole(30.0, Some(210.1), Some(211.0)), 210.0);
        let exact = 210.123_456_789_012_3;
        assert_eq!(whole(exact - 180.0, Some(exact), Some(-150.0)), exact);
        // An older build has it as it was typed there, or worked out: any number.
        assert_eq!(whole(210.0, Some(200.0), Some(210.0)), 210.0);
        assert_eq!(whole(-30.0, None, Some(330.0)), 330.0);
        assert_eq!(whole(400.0, None, Some(41.0)), 40.0);
        // Round the circle: nothing is near the whole of it, not half.
        assert_eq!(whole(0.0, None, Some(359.99)), 0.0);
        assert_eq!(whole(0.0, Some(180.0), Some(180.0)), 180.0);
    }
}
