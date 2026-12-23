//! The built-in block library for assistants: `library` lists what it has, and a name in
//! ordinary words finds a piece to place (see `blocks` place, and Drift script's `place`).

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use drift_core::blocks::AS_DRAWN;
use drift_core::{Bounds, Document};
use drift_edit::library::{self, Category, Entry};
use serde_json::{Value, json};

use super::args::{self, num};
use super::{Res, Session};

/// The categories an assistant places from. (Doors and windows are openings in walls.)
fn placed(c: Category) -> bool {
    !matches!(c, Category::Doors | Category::Windows)
}

/// `text` in words and numbers, lower case: `Sink Base – 36" Double Bowl` is sink, base, 36,
/// double, bowl.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !w.is_empty() && !matches!(*w, "x" | "by" | "in" | "a" | "with" | "and" | "for")
        })
        .map(str::to_owned)
        .collect()
}

/// Whether a word asked for is one a name has: a number as it is, a word by its start, one
/// or many (`table`, `tables`).
fn is_word(asked: &str, has: &str) -> bool {
    if asked.starts_with(|c: char| c.is_ascii_digit()) {
        return asked == has;
    }
    has.starts_with(asked)
        || asked
            .strip_suffix('s')
            .is_some_and(|one| one.len() > 2 && has.starts_with(one))
}

/// An entry's name to ask for it by: without inch marks, which a script's quotes can't hold.
pub(super) fn plain_name(e: &Entry) -> String {
    e.name.replace('"', "")
}

/// The sizes a drawing is offered: a family in metric and US sizes comes in the drawing's.
fn suits(e: &Entry, metric: bool) -> bool {
    e.metric.is_none_or(|m| m == metric)
}

/// Whether `has` has every word of `asked`, a number as often as it is asked for (200 × 200
/// isn't 90 × 200).
fn has_all(asked: &[String], has: &[String]) -> bool {
    let times = |n: &String, of: &[String]| of.iter().filter(|w| *w == n).count();
    asked.iter().all(|a| {
        if a.starts_with(|c: char| c.is_ascii_digit()) {
            times(a, has) >= times(a, asked)
        } else {
            has.iter().any(|h| is_word(a, h))
        }
    })
}

/// What a name is of, without what comes with it: a desk with a chair is a desk.
fn head(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    words(text.split(" with ").next().unwrap_or(&text))
}

/// The entry `name` asks for, in a metric drawing or not: of the family it names, the first
/// that has what else it says. A name that fits several families is refused.
pub(super) fn find(name: &str, metric: bool) -> Result<&'static Entry, String> {
    if let Some(e) = library::all()
        .iter()
        .find(|e| placed(e.category) && (e.name == name || plain_name(e) == name))
    {
        return Ok(e);
    }
    let asked = words(name);
    let mut found: Vec<&'static Entry> = library::all()
        .iter()
        .filter(|e| !asked.is_empty() && has_all(&asked, &words(&e.name)))
        .collect();
    if !found.is_empty() && found.iter().all(|e| !placed(e.category)) {
        return Err(format!(
            "`{name}` is a door or a window: those go in walls, with `door` and `window` (or \
             `add_openings`)"
        ));
    }
    found.retain(|e| placed(e.category));
    if found.iter().any(|e| suits(e, metric)) {
        found.retain(|e| suits(e, metric));
    }
    if found.is_empty() {
        return Err(not_found(name, &asked, metric));
    }
    // The families it names outright ("Desk" is no Chair – Desk), and those that are a kind
    // of what it says ("Table" may be a Dining Table, never a Table Lamp).
    let of = head(name);
    let said = |w: &String| of.iter().any(|a| is_word(a, w));
    let named: Vec<&'static Entry> = found
        .iter()
        .copied()
        .filter(|e| head(e.family).iter().all(said))
        .collect();
    if !named.is_empty() {
        let kind = |e: &&'static Entry| head(e.family).last().is_some_and(said);
        let others: Vec<_> = found
            .iter()
            .copied()
            .filter(|e| !named.iter().any(|n| n.family == e.family))
            .filter(kind)
            .collect();
        if others.is_empty() {
            // ("Desk chair" names two: the one that says least besides.)
            let least = named.iter().map(|e| words(&e.name).len()).min();
            let best: BTreeSet<&str> = named
                .iter()
                .filter(|e| Some(words(&e.name).len()) == least)
                .map(|e| e.family)
                .collect();
            found = named;
            found.retain(|e| best.contains(e.family));
        } else {
            found = named;
            found.extend(others);
        }
    }
    let families: BTreeSet<&str> = found.iter().map(|e| e.family).collect();
    if families.len() > 1 {
        let names: Vec<String> = families
            .iter()
            .filter_map(|f| found.iter().find(|e| e.family == *f))
            .map(|e| format!("\"{}\"", plain_name(e)))
            .collect();
        return Err(format!(
            "`{name}` could be several things in the library: {}",
            names.join(", ")
        ));
    }
    // (Whole words before the starts of others.)
    let starts = |e: &Entry| {
        let has = words(&e.name);
        asked.iter().filter(|a| !has.contains(a)).count()
    };
    found
        .into_iter()
        .min_by_key(|e| starts(e))
        .ok_or_else(|| not_found(name, &asked, metric))
}

/// Refuse a piece whose block's name the drawing already has for a block of its own (or for
/// the library's, since changed): placing it would place that one.
pub(super) fn is_the_librarys(doc: &Document, e: &Entry) -> Result<(), String> {
    let Some(id) = doc.block_named(&e.block.name) else {
        return Ok(());
    };
    let Some(b) = doc.block(id) else {
        return Ok(());
    };
    let set = match e.block.sets.get(&e.set) {
        Some(ty) => b.type_named(&ty.name),
        None => Some(AS_DRAWN),
    };
    let same = |a: Bounds, b: Bounds| {
        (a.min - b.min).abs().max_element() < 0.1 && (a.max - b.max).abs().max_element() < 0.1
    };
    if b.name == e.block.name
        && set.is_some_and(|set| same(b.bounds_of(set), e.block.bounds_of(e.set)))
    {
        return Ok(());
    }
    Err(format!(
        "the drawing has a block of its own called {}, which isn't the library's {}: place it \
         as {id}, or rename it to place the library's",
        b.name,
        plain_name(e)
    ))
}

fn not_found(name: &str, asked: &[String], metric: bool) -> String {
    // What has some of the words.
    let mut near: Vec<(usize, &Entry)> = library::all()
        .iter()
        .filter(|e| placed(e.category) && suits(e, metric))
        .filter_map(|e| {
            let has = words(&e.name);
            let n = asked
                .iter()
                .filter(|a| has.iter().any(|h| is_word(a, h)))
                .count();
            (n > 0).then_some((n, e))
        })
        .collect();
    near.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    let names: Vec<String> = near
        .iter()
        .take(6)
        .map(|(_, e)| format!("\"{}\"", plain_name(e)))
        .collect();
    if names.is_empty() {
        format!("the library has no `{name}`: the `library` tool lists what it has")
    } else {
        format!("the library has no `{name}`. It has: {}", names.join(", "))
    }
}

/// What a piece is to the ones round it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// Stands on the floor.
    Floor,
    /// A chair or stool, which goes under tables and desks.
    Seat,
    /// A table, desk or island, which seats go under.
    Top,
    /// Above, or on something else: ceiling lights, wall cabinets, table lamps.
    Above,
}

/// What the block `name` is, if it is one of the library's.
pub(super) fn role(name: &str) -> Option<Role> {
    static ROLES: OnceLock<HashMap<&'static str, Role>> = OnceLock::new();
    let roles = ROLES.get_or_init(|| {
        library::all()
            .iter()
            .filter(|e| placed(e.category))
            .map(|e| {
                let role = match e.family {
                    "Chair" | "Stool" => Role::Seat,
                    "Dining Table" | "Desk" | "Table" | "Island" => Role::Top,
                    "Wall Cabinet" | "Grab Bar" | "Table Lamp" => Role::Above,
                    "Floor Lamp" => Role::Floor,
                    _ if e.category == Category::Lighting => Role::Above,
                    _ => Role::Floor,
                };
                (e.block.name.as_str(), role)
            })
            .collect()
    });
    roles.get(name).copied()
}

/// `library`: the families that match a search, with their sizes.
pub(super) fn list(s: &Session, a: &Value) -> Res {
    let metric = s.editor.doc.units().length.is_metric();
    let search = args::opt_str(a, "search")?.unwrap_or("");
    let asked = words(search);
    let mut families: Vec<(&'static str, Vec<&'static Entry>)> = Vec::new();
    for e in library::all() {
        let mut has = words(&e.name);
        has.extend(words(e.category.label()));
        if !placed(e.category)
            || !suits(e, metric)
            || !asked.iter().all(|a| has.iter().any(|h| is_word(a, h)))
        {
            continue;
        }
        match families.iter_mut().find(|(f, _)| *f == e.family) {
            Some((_, v)) => v.push(e),
            None => families.push((e.family, vec![e])),
        }
    }
    let families: Vec<Value> = families
        .into_iter()
        .map(|(family, entries)| {
            let sizes: Vec<Value> = entries
                .iter()
                .map(|e| {
                    let b = library::cabinets::body(&e.block, e.set);
                    let mut v = json!({
                        "name": plain_name(e),
                        "size_mm": [num(b.max.x - b.min.x), num(b.max.y - b.min.y)],
                    });
                    // (One with no list of sizes: what it takes to be another.)
                    if let Some(sketch) = &e.block.sketch
                        && e.block.sets.is_empty()
                    {
                        v["values"] = sketch
                            .variables()
                            .map(|(_, v)| {
                                // (A plain yes/no value is true or false.)
                                let is = match (v.kind, v.expr.trim()) {
                                    (drift_core::Kind::YesNo, "1") => json!(true),
                                    (drift_core::Kind::YesNo, "0") => json!(false),
                                    _ => json!(v.expr),
                                };
                                json!({ "name": v.name, "is": is })
                            })
                            .collect();
                    }
                    v
                })
                .collect();
            // (Its back is on the wall where nothing of it is behind its base point.)
            let wall = entries[0].bounds().max.y < 1.0;
            json!({
                "family": family, "category": entries[0].category.label(),
                "stands": if wall { "against a wall" } else { "free" },
                "sizes": sizes,
            })
        })
        .collect();
    let mut v = json!({ "families": families });
    if families_empty(&v) {
        v["note"] = json!(format!(
            "nothing matches `{search}`; leave `search` out to list everything"
        ));
    }
    Ok(v)
}

fn families_empty(v: &Value) -> bool {
    v["families"].as_array().is_some_and(Vec::is_empty)
}
