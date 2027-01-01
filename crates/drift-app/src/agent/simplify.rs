//! `simplify`: Drift's Simplify on the drawing or on some of its curves, as mending a
//! drawing made in another program needs it, and what it did.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{EntityId, LineKind};
use drift_edit::editor::Editor;
use drift_edit::simplify::Simplified;
use drift_geom::simplify::{Options, Pass};
use serde_json::{Value, json};

use super::args::{self, num, pt};
use super::{Res, Session};

/// What the picture a Simplify comes with shows.
pub(super) const PICTURE_NUMBERED: &str = "the result as it is drawn, each closed area with its \
     number (`regions`) in red, over an amber band where curves changed, with an amber dot at \
     each end of every curve that was there (a string of dots is a curve that was in pieces)";

/// The most closed areas listed and numbered in a picture: the largest.
pub(super) const MOST_AREAS: usize = 60;

/// The curves that bound areas: the solid ones that show.
pub(super) fn outlines(ed: &Editor) -> Vec<drift_core::Shape> {
    let doc = &ed.doc;
    doc.iter()
        .filter(|(id, e)| !e.kind.is_point() && e.style == LineKind::Solid && doc.is_visible(*id))
        .filter_map(|(id, _)| doc.shape(id))
        .collect()
}

/// The most open ends listed.
const MOST_ENDS: usize = 40;

/// The ends of solid curves that meet nothing: no other curve ends there, and none passes
/// through. Each with how far it is from the nearest other curve.
fn open_ends(ed: &Editor) -> Vec<Value> {
    let doc = &ed.doc;
    let mut uses: BTreeMap<EntityId, (usize, EntityId)> = BTreeMap::new();
    let mut shapes = Vec::new();
    for (id, e) in doc.iter() {
        if e.kind.is_point() || e.style != LineKind::Solid {
            continue;
        }
        let Some(shape) = doc.shape(id) else { continue };
        shapes.push((id, shape));
        for p in e.kind.ends().into_iter().flatten() {
            uses.entry(p).or_insert((0, id)).0 += 1;
        }
    }
    let index = drift_geom::BoxIndex::new(shapes.iter().map(|(_, s)| s.bounds()));
    let mut open = Vec::new();
    for (p, (n, own)) in uses {
        let Ok(at) = doc.point(p) else { continue };
        if n != 1 {
            continue;
        }
        let same = drift_core::tolerance::same(at.abs().max_element());
        // (The nearest curve by its box first: near enough to say how wide the gap is.)
        let reach = drift_core::Bounds {
            min: at - drift_core::DVec2::splat(1.0),
            max: at + drift_core::DVec2::splat(1.0),
        };
        let gap = index
            .near(&reach)
            .into_iter()
            .map(|k| &shapes[k])
            .filter(|(id, _)| *id != own)
            .map(|(_, s)| drift_geom::nearest_point(s, at).distance(at))
            .fold(f64::INFINITY, f64::min);
        if gap > same {
            let mut end = json!({ "point": args::id(p), "at": pt(at), "curve": args::id(own) });
            if gap.is_finite() {
                end["gap"] = num(gap);
            }
            open.push(end);
        }
    }
    open
}

/// What a Simplify did, for a tool's result.
pub(super) fn report(ed: &mut Editor, done: &Simplified, tolerance: f64) -> Value {
    let plan = &done.plan;
    let units = ed.doc.units();
    let mut summary = drift_edit::simplify::summary(plan, |mm| units.format_length(mm));
    if done.strays > 0 && plan.is_empty() {
        summary = String::from("Simplified:");
    }
    if done.strays > 0 {
        summary += &format!(" {} stray point(s) removed.", done.strays);
    }
    let mut v = json!({
        "summary": summary,
        "tolerance": num(tolerance),
        "removed": {
            "no_length": plan.removed(Pass::Degenerate),
            "drawn_twice": plan.removed(Pass::Duplicates),
            "overlapping": plan.removed(Pass::Overlaps),
            "joined_end_to_end": plan.removed(Pass::Join),
            "stray_points": done.strays,
        },
        "curves_made": {
            "arcs": plan.made(Pass::Arcs),
            "smooth": plan.made(Pass::Curves),
            "from_segments": plan.removed(Pass::Arcs) + plan.made(Pass::Arcs)
                + plan.removed(Pass::Curves) + plan.made(Pass::Curves),
        },
        "ends_joined": plan.removed(Pass::Gaps),
        "ends_stretched": plan.stretched,
        "moved": num(plan.moved()),
        "sag": num(plan.sag()),
    });
    if let Some(m) = plan.mirror {
        v["symmetric_about"] = json!({ if m.level { "y" } else { "x" }: num(m.at) });
    }
    v
}

/// The state of the drawing's outlines: its curves, closed areas and open ends.
pub(super) fn state(ed: &mut Editor) -> Value {
    let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
    let regions = ed.regions().len();
    let open = open_ends(ed);
    let mut v = json!({ "curves": curves, "regions": regions, "open_ends": open.len() });
    if !open.is_empty() {
        v["open_at"] = json!(open.iter().take(MOST_ENDS).collect::<Vec<_>>());
    }
    v
}

/// [`state`] without where the open ends are: for the drawing before it is mended.
pub(super) fn counts(ed: &mut Editor) -> Value {
    let mut v = state(ed);
    if let Some(o) = v.as_object_mut() {
        o.remove("open_at");
    }
    v
}

/// The line the curves of `only` (all, if none) are nearly the same on both sides of, if
/// `a.symmetric` says to look (`unless_told`: it does unless it is false). To be asked of
/// the curves as they came: mended, a curve's pieces end in other places on each side.
pub(super) fn near_mirror(
    ed: &Editor,
    only: Option<&BTreeSet<EntityId>>,
    a: &Value,
    unless_told: bool,
) -> Result<Option<drift_geom::simplify::Mirror>, String> {
    if !args::opt_bool(a, "symmetric")?.unwrap_or(unless_told) {
        return Ok(None);
    }
    Ok(ed.near_mirror(only))
}

/// Make the curves of `only` (all, if none) exactly the same on both sides of `mirror`, if
/// there is one, and say what was done. `a.keep` says which half is kept (top, bottom, left
/// or right).
pub(super) fn symmetric(
    ed: &mut Editor,
    only: Option<&BTreeSet<EntityId>>,
    a: &Value,
    mirror: Option<drift_geom::simplify::Mirror>,
    near: f64,
) -> Result<Option<Value>, String> {
    let keep = args::opt_str(a, "keep")?;
    let Some(mirror) = mirror else {
        return match keep {
            Some(_) => Err(
                "`keep` is for a drawing that is nearly the same on both sides of a \
                            line, and this one isn't"
                    .into(),
            ),
            None => Ok(None),
        };
    };
    let positive = match (keep, mirror.level) {
        (None, _) => None,
        (Some("top"), true) | (Some("right"), false) => Some(true),
        (Some("bottom"), true) | (Some("left"), false) => Some(false),
        (Some(other), level) => {
            let halves = if level {
                "top or bottom"
            } else {
                "left or right"
            };
            return Err(format!(
                "`keep` is {halves} here (the drawing is the same on both sides of a {} line), \
                 not \"{other}\"",
                if level { "level" } else { "upright" }
            ));
        }
    };
    // Not told which half: each is tried, and the one kept that leaves more closed areas
    // (slivers apart), then fewer ends that meet nothing, then fewer curves; the top or the
    // right where they come to the same. Going by how the halves were drawn alone, two
    // files of the same thing a hair apart kept different halves (#1002).
    let positive = positive.or_else(|| {
        let mut tried = |side: bool| -> Option<(usize, std::cmp::Reverse<(usize, usize)>)> {
            let before = ed.history.recorded();
            let made = ed.make_symmetric(only, mirror, Some(side), near);
            let areas = super::regions::numbered(&outlines(ed)).len();
            let open = open_ends(ed).len();
            let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
            if ed.history.recorded() > before {
                ed.undo();
                ed.history.forget_redo();
            }
            made.ok()
                .map(|_| (areas, std::cmp::Reverse((open, curves))))
        };
        let (upper, lower) = (tried(true), tried(false));
        Some(upper? >= lower?)
    });
    let done = ed.make_symmetric(only, mirror, positive, near)?;
    let kept = match (mirror.level, done.positive) {
        (true, true) => "top",
        (true, false) => "bottom",
        (false, true) => "right",
        (false, false) => "left",
    };
    Ok(Some(json!({
        "about": { if mirror.level { "y" } else { "x" }: num(mirror.at) },
        "kept": kept,
        "curves_removed": done.removed,
        "curves_cut": done.cut,
        "curves_mirrored": done.mirrored,
        "differed": num(done.differed),
    })))
}

/// The options a tool simplifies with: every pass, stray points too, within `tolerance`.
pub(super) fn options(tolerance: f64) -> Options {
    drift_edit::simplify::repair_options(tolerance)
}

/// `a.tolerance`, if it is given: a length in mm, more than nothing.
pub(super) fn tolerance_arg(a: &Value) -> Result<Option<f64>, String> {
    match args::opt_f64(a, "tolerance")? {
        Some(t) if t > 0.0 => Ok(Some(t)),
        Some(_) => Err("`tolerance` must be more than 0 (mm)".into()),
        None => Ok(None),
    }
}

/// A picture of the drawing (of `region`, or all of it) with `before`, the curves a
/// Simplify changed as they were, dashed in amber over it: what differs can be seen. Left
/// out where it can't be drawn.
/// `marks` are written over it: the numbers of the drawing's closed areas, each in its
/// area.
pub(super) fn picture_with(
    s: &mut Session,
    before: Vec<drift_core::Shape>,
    marks: Vec<(drift_core::DVec2, String)>,
    region: Option<[f64; 4]>,
    image: &mut Option<Vec<u8>>,
) {
    s.ghost = before;
    s.marks = marks;
    let mut look = json!({
        "labels": "none", "relations": false, "dof_colors": false, "dimensions": false,
        "points": false,
    });
    if let Some(region) = region {
        look["region"] = json!(region);
    }
    let mut made = None;
    if super::render::render(s, &look, &mut made).is_ok() {
        *image = made;
    }
    s.ghost = Vec::new();
    s.marks = Vec::new();
}

pub(super) fn simplify(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let only: Option<BTreeSet<EntityId>> = match a.get("ids") {
        None | Some(Value::Null) => None,
        Some(_) => Some(
            args::entities_at(&s.editor.doc, a, "ids")?
                .into_iter()
                .collect(),
        ),
    };
    if only.as_ref().is_some_and(BTreeSet::is_empty) {
        return Err("`ids` is empty (leave it out for the whole drawing)".into());
    }
    let ed = &mut s.editor;
    let (curves, _) = ed.simplify_curves(only.as_ref());
    let tolerance = match tolerance_arg(a)? {
        Some(t) => t,
        None => Editor::repair_tolerance(&curves),
    };
    let before = counts(ed);
    let done = ed.simplify(only.as_ref(), &options(tolerance))?;
    let mut v = report(ed, &done, tolerance);
    v["before"] = before;
    v["after"] = state(ed);
    // The closed areas there are now, numbered, to fill by (add_fill at each one's `at`).
    let areas = super::regions::numbered(&outlines(&s.editor));
    if !areas.is_empty() {
        let units = s.editor.doc.units();
        let most = &areas[..areas.len().min(MOST_AREAS)];
        v["regions"] = super::regions::listing(most, units, |_| None);
    }
    if !done.before.is_empty() && args::opt_bool(a, "picture")?.unwrap_or(true) {
        let most = &areas[..areas.len().min(MOST_AREAS)];
        picture_with(s, done.before, super::regions::marks(most), None, image);
        v["picture"] = json!(PICTURE_NUMBERED);
    }
    Ok(v)
}
