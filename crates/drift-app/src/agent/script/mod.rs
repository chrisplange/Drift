//! Drift script: intent written once, by name, instead of many tool calls.
//!
//! ```text
//! let W = 3.6 m
//! room bed W x 1.25*W at 0,0 walls 200 fixed
//! door d1 900 in bed.south centred
//! ```
//!
//! A script is parsed and its names checked before anything changes. Then each statement is
//! lowered to the ordinary tools (`add_geometry`, `add_relations`, `add_dimensions`, `offset`,
//! …) and run in order, the ids they return bound to the script's names. The whole script is
//! one undo step, and all or nothing, exactly as a `batch` of those calls would be;
//! `explain` returns that batch.

mod errors;
mod flow;
mod lex;
mod names;
mod parse;
mod run;

use std::time::Duration;

use serde_json::{Value, json};
use web_time::Instant;

use super::{Session, ToolOutput};

/// The tool's description: the language in brief.
pub const DESCRIPTION: &str = "\
Run a Drift script: geometry, relations and dimensions written by name, as one undo step (all or nothing). \
Prefer it to separate calls for building or changing a drawing. One statement per line; `#` comments; `\\` continues a line.
Values: 3.6 m, 360 cm, 3600 mm, 12'6\", 6 1/2\", 30°, or expressions of variables (W/2 + 100). A plain number is in the drawing's \
unit, as when typed into Drift: mm in a metric drawing, inches in a feet-and-inches one (see drawing_info), also when added to a length; \
write units when in doubt. Dimensions keep the text, so they follow variables. \
Positions are rough (`0,0` or `(W, 0)`) or a named point (`bed.ne`); the solver makes them exact.
  scale 1:50   |   scale 1/4\" = 1'-0\"    (first, in a plan: what text and dimensions are sized for. Without it a new drawing gets one that suits)
  layers plan   |   layers plan aia    (in a floor plan, next: makes its layers, Walls, Doors, Windows, Fixtures, Furniture, Lighting and Text, and Grid for grids (or A-WALL, A-DOOR …), and puts \
what follows in this script on them by what it is, so no `on` is needed: say it in every script that adds to the plan. Lines, shapes, fills and blocks of yours aren't sorted: they stay on the current layer, beneath these, so a fill to be seen on furniture needs `on Furniture`. \
`on X` still says otherwise, from there on, until `layers plan` again)
  let W = 3.6 m                               variable (add `number` or `angle` for other kinds)
  layer Walls color #333333 weight 0.5 line center   |   on Walls   |   any statement ending `on Walls`
  point p at 0,0 [fixed]
  [construction] line l from p to 4200,0 [length 4.2 m] [fixed]
  [construction] polyline site (0,0) (30 m,0) (30 m,20 m) closed
  [construction] rect r [about] 4200 x 3600 at 0,0 [fixed]    (`centred at` for the centre; sizes become dimensions unless `about`)
  [construction] circle c r 225 at 0,0 [fixed]    (or `d 450`)
  [construction] arc a centre 0,0 from 1000,0 to 0,1000
  room bed W x D at 0,0 [walls 200 [outside|inside|centre]] [fixed]   inside size W x D
  room bath 2400 x D right of bed walls 200    (left of / above / below: shares every wall it lies against; `above bed` is north of it)
  wall w1 from 0,0 to 8 m,0 thick 200 [centre|left|right] [length 8 m] [fixed]    (an end on another wall joins it: `from w1.end`)
  door d1 900 in bed.south [centred | offset 600 from bed.sw] [hinge left|right] [swing in|out]    (900 is the door itself; its cut is wider by the frame. \
Swings into the room named and hinges by the nearer corner unless told; left and right are as seen from that room, facing the wall. A wide one is a double door)
  window w1 1200 in bed.north [centred | offset …]   |   opening o1 2 m in bed.east [centred | offset …]    (an opening is a plain cut)
  grid cols A..E every 6 m length 30 m [at 0,0] [fixed]    (rows 1..4; `spacing 6 m, 7.5 m` for uneven)
  array cols of col 5 x 6 m [, 4 x 7.2 m] [up]   |   array a of x 4 by 1000,500   |   array ring of x 8 around 0,0 [angle 180]   |   array posts of x 6 along road   |   array posts of x 20 x 2 m along road [level]    (`along`: spread evenly over a curve and what joins it, or that far apart, as many as fit; turned with it unless `level`)
    (a last word `plain` makes copies that don't follow. Otherwise an array follows its original, and its counts (of `number` variables), spacings and angles follow variables, though not the numbers of `by`; change it later with edit_array, by the id in the result's `arrays`. Where a later line uses one of its copies, `cols[3]`, it is plain copies instead, and `notes` says so)
  parallel a b | perpendicular a b | equal a b [c…] | collinear a b | tangent a b | concentric a b | coincident p q
  horizontal l (or p q) | vertical l | symmetric p q about axis | midpoint p of l | on p curve | fix p [at 0,0]
  dim bed.south = 3.6 m | dim a to b = 1200 [horizontal|vertical] | dim r c = 225 | dim d c = 450 | dim angle a b = 30° | dim angle a to b at p = 60°    (points: about p, counter-clockwise from a to b, up to 360°) | dim x ref
  dim plan [south east north west]   |   dim bed    (a floor plan's rows of dimensions outside it: openings, walls, overall; and a room's clear width and depth inside it. Prefer these to dimensioning a plan's walls one by one)
  label bed \"BEDROOM 1\" [centred]    (a room's goes where it covers nothing, near the middle, once all else is drawn: don't work out a place for it with `text`)
  text \"N\" at 0,12 m [align centre] [angle 90] [font \"Gotham\"] [bold] [italic]    (sized for the drawing's scale; `height 250` only for a size of its own; the texts made come back as `texts`, with their ids and the box each takes up)
  hatch bed.walls ANSI31 [scale 2] [angle 45]   |   fill bed #f0f0f0 [opacity 0.5]    (`.walls`: what the walls are filled with; they come solid. A shape is filled whole, every closed area inside its outline, and opaque unless `opacity` says otherwise)
  trim slab inside bay   |   trim bay outside slab    (removes what lies inside/outside the closed shape, cut by it alone; union: trim A inside B, trim B inside A; notch A minus B: trim A inside B, trim B outside A; overlap: outside, outside)
  use e12 as north_wall    (existing geometry; raw ids like e12 also work wherever a name does)
  block chair of seat, back [base seat.start]    (Make block: the shapes become block `chair` and a copy, `chair.copy`, takes their place; the shapes' names are gone. Shapes with relations or dims among them make a parametric block: it keeps them and the variables their dims use, so `let W = 600 mm` then `dim top.south = W` before `block` makes W a value each copy can have its own of)
  place c1 chair at 2 m,0 [angle 90] [mirror] [scale 0.5] [type \"Queen\"] [with W = 900 mm, D = 450]    (a copy of a block made here or in the drawing, by name or id b1; copies take no relations or dimensions; `type` makes a parametric block's copy of one of its types, by name; `with` draws it with its own values)
  place queen \"Bed Queen\" against bed.north [centred | offset 600 from bed.nw]    (a name in quotes is a piece of the built-in library, drawn to real size: beds, sofas, tables, cabinets, \
appliances, toilets, tubs, lights …; the `library` tool lists them. `against` a room's side or a wall's face turns it to face the room, so never work out the angle yourself)
  place dw \"Dishwasher\" right of sink [gap 20 mm]   |   place t \"Dining table 6 seats\" in kitchen [angle 90]    (beside a piece, as seen facing the wall, backs in line; or in the middle of a room. A block of yours can go there too)
  type c1 \"King\"   |   type c1 none   |   type c1 save \"Wide\"    (a parametric block's copy becomes of another of its block's types, or of none; `save` makes its values a new type of the block, which it is then of)
  values c1 W = 900 mm, D = 450   |   values c1 reset    (change the values a parametric block's copy is drawn with, or go back to the block's; also chair.copy or an id like i5; a yes/no value, which shows or hides part of the block, is `Knob = yes` or `Knob = no`; a value the block can't be drawn with fails the script)
  insert chair from \"chair.drift\" [block \"Dining chair\"] [linked]    (a .drift, .dwg or .dxf file as a block to place: its only block, the whole drawing, or the block named; its parametric blocks keep their variables, types and limits; `linked`: the block follows the file, and is drawn again when the file is saved again)
  save chair to \"chair.drift\" [type \"Wide\"]    (a block, by name or id b1, to a file of its own: .drift keeps all of it, .dwg and .dxf its shape; written once every line has succeeded)
  explode c1 [to group]    (c1 becomes curves c1[1] … that later lines can use; also explode chair.copy or an id like i5)
  for i in 1..N [by 2]  …  end    (each line in it once for each number, `end` on a line of its own; i is that number in values, `{i}` and `{i-1}` in names, which each turn needs its own of: `line t{i} from 0,i*280 to 900,i*280`, and in quotes: `label r{i} \"ROOM {i}\"`. A script with loops is given up, and changes nothing, after 10 s or 2000 lines written out: some hundred shapes)
  if N > 3 and W <= 2 m  …  else if …  …  else  …  end    (= != < <= > >=, and, or; a yes/no value alone. Loops and conditions go by the variables' values when the script runs: what they made doesn't follow them later. For copies that follow a count, use `array`)
  selection    (what the user has picked in Drift, by id: `equal selection`, `selection[1].start`, `for c in selection` with `{c}` or `c` for each; the curves, or the points if no curve is picked; `.curves`, `.points`, `.copies` for those alone, `selection.count`)
Parts: line .start .end; rect/room .south .east .north .west (.bottom .right .top .left), .sw .se .ne .nw, .width .depth, .inside; \
room with walls also .outer.<side or corner>, .walls; wall .left .right (faces) .start .end (points) (.axis when centred); door .start .end (jambs); \
grid .A .3; circle .center; arc .center .start .end; array [1] … [n] (then .center); polyline [k] .start .end; \
block .copy; an exploded copy [1] … [n]. \
After an opening, or where another wall meets it, a face is in pieces: bed.south[2]. y is up: north is +y.
Walls and openings are Drift's own, with joins, fills and symbols. They relate only to other walls: one placed from a grid line, a point or a line \
goes there but doesn't follow it (the result's `notes` say so), and a relation or driving dimension between a wall and other geometry fails (`dim … ref` measures).
The result lists every name's id, each line's reading, the unit plain numbers were read in (`plain_numbers_in`), skipped relations, warnings (a door only millimetres wide, or a piece from the library that overlaps another, goes into a wall or stands in a doorway or a door's swing: move it), which piece of the library each name got (`from_library`), notes (what is placed but not held), room areas and the sketch's degrees of freedom. \
Errors give the line, what it was read as, and change nothing.";

/// The tool's arguments.
pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "script": { "type": "string", "description": "The Drift script" },
            "check": { "type": "boolean", "description": "Run it, report, and keep nothing (a dry run)" },
            "explain": { "type": "boolean", "description": "Also return the tool calls it made, as a batch takes them" },
            "render": { "type": "boolean", "description": "Attach a render of the result" }
        },
        "required": ["script"]
    })
}

/// `run_script` as one of a batch's calls: its changes are part of the batch's one undo step,
/// and the files it saves are written once the whole batch has succeeded.
pub(super) fn in_batch(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> super::Res {
    let out = call(s, a);
    if out.is_error {
        // (Where in the script, and how to fix it, go in the batch's one message.)
        let mut said = match &out.json["error"] {
            Value::String(e) => e.clone(),
            e => e.to_string(),
        };
        if let Some(more) = out.json.as_object().map(|o| {
            let rest = o.iter().filter(|(k, _)| *k != "error");
            rest.map(|(k, v)| (k.clone(), v.clone()))
                .collect::<serde_json::Map<_, _>>()
        }) && !more.is_empty()
        {
            said = format!("{said} {}", Value::Object(more));
        }
        return Err(said);
    }
    if out.image.is_some() {
        *image = out.image;
    }
    Ok(out.json)
}

fn failed(json: Value) -> ToolOutput {
    ToolOutput {
        json,
        image: None,
        is_error: true,
    }
}

/// How long a script with loops may run (and as long again where it is first tried for its
/// scale), or all those of a batch. The window waits for it, and a few lines can ask for more
/// than anyone would wait for; a script written out by hand takes the time it takes.
pub(super) const LONGEST: Duration = Duration::from_secs(10);

/// Whether a script with loops has run past `deadline`.
fn late(statements: &[parse::Statement], deadline: Instant) -> bool {
    Instant::now() >= deadline && statements.iter().any(|st| st.within.is_some())
}

fn too_long(line: usize, source: &str) -> errors::ScriptError {
    errors::ScriptError::new(
        line,
        source,
        format!(
            "a script with loops has {} s, and this one wasn't done by then",
            LONGEST.as_secs()
        ),
    )
    .hint("loop fewer times, use `array` for copies of one thing, or split it into scripts")
}

/// `run_script`.
pub(super) fn call(s: &mut Session, a: &Value) -> ToolOutput {
    let deadline = (s.scripts_by).unwrap_or_else(|| Instant::now() + LONGEST);
    call_by(s, a, deadline)
}

/// [`call`], a script with loops being given up at `deadline`.
fn call_by(s: &mut Session, a: &Value, deadline: Instant) -> ToolOutput {
    let Some(text) = a.get("script").and_then(Value::as_str) else {
        return failed(json!({ "error": "`script` (the script's text) is required" }));
    };
    let flag = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
    let (check, explain, render) = (flag("check"), flag("explain"), flag("render"));
    let picks = s.live.is_some().then(|| picks(s));
    let picks = picks.as_ref().ok_or(
        "there is no `selection` here: it is what the user has picked in Drift, and this is the server's own drawing",
    );
    let read = lex::lines(text)
        .and_then(|lines| flow::expand(lines, &s.editor.doc, picks, deadline))
        .and_then(|lines| parse::statements(&lines));
    let statements = match read {
        Ok(st) => st,
        Err(e) => return failed(e.json()),
    };
    if let Err(e) = names::check(&statements, &s.editor.doc).and(scale_first(&statements)) {
        return failed(e.json());
    }
    // A new drawing is at 1:1, where a plan's text is too small to read: run once to see how
    // big it comes out, then for the scale that suits.
    if wants_scale(&statements, sizes).is_some() && untouched(&s.editor.doc) {
        // (Apart, so that the drawing's ids are as if it ran once.)
        let mut trial = Session::new();
        trial.editor.doc = s.editor.doc.clone();
        trial.editor.prefs = s.editor.prefs.clone();
        trial.root = s.root.clone();
        trial.path = s.path.clone();
        trial.plain_arrays = s.plain_arrays;
        let mut size = None;
        let out = run_at(
            &mut trial,
            &statements,
            None,
            [true, false, false],
            deadline,
            &mut size,
        );
        if out.is_error && late(&statements, deadline) {
            return out;
        }
        if !out.is_error {
            // (That it was tried first isn't its doing.)
            let deadline = match s.scripts_by {
                Some(by) => by,
                None => Instant::now() + LONGEST,
            };
            let n = size.map_or(1.0, |b| suiting(b, dims_plan(&statements), &s.editor.doc));
            let n = (n > 1.0).then_some(n);
            return run_at(
                s,
                &statements,
                n,
                [check, explain, render],
                deadline,
                &mut None,
            );
        }
    }
    run_at(
        s,
        &statements,
        None,
        [check, explain, render],
        deadline,
        &mut None,
    )
}

/// What is picked in the window.
fn picks(s: &Session) -> flow::Picks {
    let (ed, doc) = (&s.editor, &s.editor.doc);
    let (points, curves) = (ed.selection.iter().copied())
        .filter(|id| doc.contains(*id))
        .partition(|id| doc.get(*id).is_some_and(|e| e.kind.is_point()));
    let copies = ed.selected_instances.iter().copied();
    flow::Picks {
        curves,
        points,
        copies: copies.filter(|id| doc.instance(*id).is_some()).collect(),
    }
}

/// Whether there is nothing in a drawing yet, and it is at the scale it started at.
fn untouched(doc: &drift_core::Document) -> bool {
    blank(doc) && doc.draft_style().scale == 1.0
}

/// Whether there is nothing in a drawing yet.
fn blank(doc: &drift_core::Document) -> bool {
    doc.is_empty()
        && doc.instances().next().is_none()
        && doc.texts().next().is_none()
        && doc.underlays().next().is_none()
        && doc.sheets().next().is_none()
}

/// Whether a statement asks for text or dimensions, sized for the drawing's scale.
fn annotates(st: &parse::Stmt) -> bool {
    use parse::Stmt::{Dim, DimPlan, DimRoom, Grid, Label, Text};
    matches!(
        st,
        Label { height: None, .. }
            | Text { height: None, .. }
            | Grid { .. }
            | Dim { .. }
            | DimPlan { .. }
            | DimRoom { .. }
    )
}

/// Whether a statement makes any, with the dimensions a shape's sizes become.
fn sizes(st: &parse::Stmt) -> bool {
    use parse::Stmt::{Circle, Line, Rect, Room, Wall};
    annotates(st)
        || matches!(
            st,
            Rect { about: false, .. }
                | Room { .. }
                | Circle { .. }
                | Line {
                    length: Some(_),
                    ..
                }
                | Wall {
                    length: Some(_),
                    ..
                }
        )
}

/// The first line that needs a scale, by `needs`, in a script that sets none.
fn wants_scale(
    statements: &[parse::Statement],
    needs: impl Fn(&parse::Stmt) -> bool,
) -> Option<usize> {
    let set = |st: &parse::Statement| matches!(st.stmt, parse::Stmt::Scale { .. });
    if statements.iter().any(set) {
        return None;
    }
    let first = statements.iter().find(|st| needs(&st.stmt));
    first.map(|st| st.line)
}

/// `scale` comes before anything is drawn: text is sized for it as it is made, and
/// dimensions' labels are set out by it.
fn scale_first(statements: &[parse::Statement]) -> Result<(), errors::ScriptError> {
    use parse::Stmt::{Insert, Layer, Let, On, PlanLayers, Scale, Use};
    let draws = |st: &parse::Statement| {
        !matches!(
            st.stmt,
            Scale { .. }
                | Let { .. }
                | Layer { .. }
                | PlanLayers { .. }
                | On(_)
                | Use { .. }
                | Insert { .. }
        )
    };
    let Some(first) = statements.iter().position(draws) else {
        return Ok(());
    };
    let late = statements[first..]
        .iter()
        .find(|st| matches!(st.stmt, Scale { .. }));
    late.map_or(Ok(()), |st| {
        Err(errors::ScriptError::new(
            st.line,
            &st.source,
            format!(
                "`scale` goes first, before anything is drawn for it: line {} draws already",
                statements[first].line
            ),
        ))
    })
}

/// Whether a script puts rows of dimensions round a plan.
fn dims_plan(statements: &[parse::Statement]) -> bool {
    let rows = |st: &parse::Statement| matches!(st.stmt, parse::Stmt::DimPlan { .. });
    statements.iter().any(rows)
}

/// The scale at which something of size `b` goes on a letter or A4 page, either way up, with
/// room for a plan's rows of dimensions round it (`rows`).
fn suiting(b: drift_core::Bounds, rows: bool, doc: &drift_core::Document) -> f64 {
    if b.is_empty() {
        return 1.0;
    }
    // (Three rows on each side.)
    let round = if rows { 66.0 } else { 0.0 };
    let imperial = !doc.units().length.is_metric();
    [(270.0, 180.0), (180.0, 270.0)]
        .map(|(w, h)| {
            drift_core::sheets::fit_scale(
                b.size(),
                drift_core::DVec2::new(w - round, h - round),
                imperial,
            )
        })
        .into_iter()
        .fold(f64::MAX, f64::min)
        .max(1.0)
}

/// Run a script's statements, at 1 : `scale` if given; `size` gets the drawing's extent.
fn run_at(
    s: &mut Session,
    statements: &[parse::Statement],
    scale: Option<f64>,
    [check, explain, render]: [bool; 3],
    deadline: Instant,
    size: &mut Option<drift_core::Bounds>,
) -> ToolOutput {
    let before = s.editor.history.recorded();
    let was = s.point_places();
    let picked = s.picked();
    // (In a batch, the files of the calls before it are held already.)
    let outer = s.to_write.replace(Vec::new());
    let result = {
        let new = blank(&s.editor.doc);
        let mut r = run::Runner::new(s);
        r.sources = statements
            .iter()
            .map(|st| (st.line, st.source.clone()))
            .collect();
        r.note_uses(statements);
        let mut outcome = Ok(());
        // Where each loop's line is in the report.
        let mut told: std::collections::HashMap<usize, usize> = Default::default();
        // (A new drawing of a floor plan is drawn as architects draw them.)
        if new && dims_plan(statements) {
            let _ = r.architectural();
        }
        if let Some(n) = scale {
            // (A drawing with nothing in it takes any scale.)
            let _ = r.scale(0, n, &drift_core::sheets::scale_label(n, false));
        }
        for (step, st) in statements.iter().enumerate() {
            r.step = step;
            if late(statements, deadline) {
                outcome = Err(too_long(st.line, &st.source).within(st.within.clone()));
                break;
            }
            if let Err(m) = r.statement(st) {
                outcome = Err(r.error(st, m));
                break;
            }
            // (A loop's line is told once, with how many times it ran.)
            if st.within.is_some()
                && let Some(d) = told.get(&st.line).and_then(|k| r.did.get_mut(*k))
            {
                d["times"] = json!(d["times"].as_u64().unwrap_or(1) + 1);
                continue;
            }
            if st.within.is_some() {
                told.insert(st.line, r.did.len());
            }
            r.did
                .push(json!({ "line": st.line, "did": run::meant(&st.stmt) }));
        }
        if outcome.is_ok() {
            r.check_layout();
            if let Err(m) = r.place_dims().and_then(|()| r.place_labels()) {
                outcome = Err(match statements.get(r.step) {
                    Some(st) => r.error(st, m),
                    None => errors::ScriptError::new(0, "", m),
                });
            }
        }
        *size = Some(r.size());
        outcome.map(|()| {
            let mut v = json!({
                "names": r.names(),
                "arrays": r.arrays(),
                "lines": r.did,
                "rooms": r.rooms(),
                "plain_numbers_in": r.unit().symbol(),
                "scale": r.scale_label(),
            });
            if !r.texts.is_empty() {
                v["texts"] = json!(r.texts);
            }
            if let Some(line) = wants_scale(statements, annotates) {
                if scale.is_some() {
                    r.note(line, format!(
                        "no `scale` was given, so the drawing was set to {}, which suits its size: \
                         write `scale {0}` first to choose another", r.scale_label()));
                } else if let Some(n) = r.too_small() {
                    r.warnings.push(json!({ "line": line, "warning": format!(
                        "the drawing is at {}, so text and dimensions are too small to read at \
                         this size: `scale {n}` first would suit it", r.scale_label()) }));
                }
            }
            if !r.skipped.is_empty() {
                v["skipped"] = json!(r.skipped);
            }
            if !r.warnings.is_empty() {
                v["warnings"] = json!(r.warnings);
            }
            if !r.placed.is_empty() {
                v["from_library"] = json!(r.placed);
            }
            if !r.notes.is_empty() {
                v["notes"] = json!(r.notes);
            }
            if explain {
                v["calls"] = json!(r.calls);
            }
            v
        })
    };
    // The files it saves: once all of it has run, and not on a dry run.
    let held = std::mem::replace(&mut s.to_write, outer);
    let result = result.and_then(|v| {
        if !check {
            if let Some(outer) = &mut s.to_write {
                // (Written when the whole batch has succeeded.)
                outer.extend(held.unwrap_or_default());
                return Ok(v);
            }
            s.to_write = held;
            s.write_held().map_err(|e| {
                let st = statements
                    .iter()
                    .rfind(|st| matches!(st.stmt, parse::Stmt::Save { .. }));
                let (line, source) = st.map_or((0, ""), |st| (st.line, st.source.as_str()));
                errors::ScriptError::new(line, source, e)
            })?;
        }
        Ok(v)
    });
    let label = "Assistant: script";
    let keep = result.is_ok() && !check;
    if s.editor.doc.in_transaction() {
        s.editor.doc.rollback();
    }
    let n = (s.editor.history.recorded() - before) as usize;
    let status = s.status();
    {
        let ed = &mut s.editor;
        if keep {
            ed.history.squash_last(n, label);
        } else {
            ed.history.discard_last(n, &mut ed.doc);
            ed.out.notice = None;
            ed.out.info = None;
            picked.put_back(ed);
        }
        ed.sync();
    }
    match result {
        Ok(mut v) => {
            if check {
                v["checked"] = json!("it runs; nothing was kept");
                v["sketch"] = status;
            } else {
                v["sketch"] = s.status();
                if let Some(by) = s.shifted_whole(&was) {
                    v["sketch_moved"] = json!({
                        "by": [by.x, by.y],
                        "note": "nothing pins the sketch in place, and the script moved what was already drawn, all together, by that much (mm): fix a point (`fixed`, or add_relations fix) to keep it where it is, or undo",
                    });
                }
            }
            let mut image = None;
            if render && !check {
                let out = s.call("render", &json!({}));
                image = out.image;
            }
            ToolOutput {
                json: v,
                image,
                is_error: false,
            }
        }
        Err(e) => failed(e.json()),
    }
}

#[cfg(test)]
mod tests;
