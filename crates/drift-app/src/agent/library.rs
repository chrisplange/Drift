//! The built-in block library for assistants: `library` lists what it has, and a name in
//! ordinary words finds a piece to place (see `blocks` place, and Drift script's `place`).

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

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

/// The entry `name` asks for, in a metric drawing or not. The one that says least besides
/// what was asked; where a family's sizes fit equally well, its first.
pub(super) fn find(name: &str, metric: bool) -> Result<&'static Entry, String> {
    if let Some(e) = library::all()
        .iter()
        .find(|e| placed(e.category) && (e.name == name || plain_name(e) == name))
    {
        return Ok(e);
    }
    let asked = words(name);
    let score = |e: &Entry| -> Option<usize> {
        let has = words(&e.name);
        let all = asked.iter().all(|a| has.iter().any(|h| is_word(a, h)));
        // (Whole words before the starts of others.)
        let whole = asked.iter().filter(|a| has.contains(a)).count();
        (all && !asked.is_empty()).then(|| 2 * has.len() + asked.len() - whole)
    };
    let found: Vec<(usize, &'static Entry)> = library::all()
        .iter()
        .filter_map(|e| Some((score(e)?, e)))
        .collect();
    if found.iter().all(|(_, e)| !placed(e.category)) && !found.is_empty() {
        return Err(format!(
            "`{name}` is a door or a window: those go in walls, with `door` and `window` (or \
             `add_openings`)"
        ));
    }
    let mut found: Vec<_> = found
        .into_iter()
        .filter(|(_, e)| placed(e.category))
        .collect();
    if found.iter().any(|(_, e)| suits(e, metric)) {
        found.retain(|(_, e)| suits(e, metric));
    }
    let Some(best) = found.iter().map(|(s, _)| *s).min() else {
        return Err(not_found(name, &asked, metric));
    };
    let best: Vec<&'static Entry> = found
        .iter()
        .filter(|(s, _)| *s == best)
        .map(|(_, e)| *e)
        .collect();
    let families: BTreeSet<&str> = best.iter().map(|e| e.family).collect();
    if families.len() > 1 {
        let names: Vec<String> = families
            .iter()
            .filter_map(|f| best.iter().find(|e| e.family == *f))
            .map(|e| format!("\"{}\"", plain_name(e)))
            .collect();
        return Err(format!(
            "`{name}` could be several things in the library: {}",
            names.join(", ")
        ));
    }
    Ok(best[0])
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
                    let b = e.bounds();
                    json!({
                        "name": plain_name(e),
                        "size_mm": [num(b.max.x - b.min.x), num(b.max.y - b.min.y)],
                    })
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
