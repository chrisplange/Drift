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
mod lex;
mod names;
mod parse;
mod run;

use serde_json::{Value, json};

use super::{Session, ToolOutput};

/// The tool's description: the language in brief.
pub const DESCRIPTION: &str = "\
Run a Drift script: geometry, relations and dimensions written by name, as one undo step (all or nothing). \
Prefer it to separate calls for building or changing a drawing. One statement per line; `#` comments; `\\` continues a line.
Values: 3.6 m, 360 cm, 3600 mm, 12'6\", 6 1/2\", 30°, or expressions of variables (W/2 + 100). A plain number is in the drawing's \
unit, as when typed into Drift: mm in a metric drawing, inches in a feet-and-inches one (see drawing_info), also when added to a length; \
write units when in doubt. Dimensions keep the text, so they follow variables. \
Positions are rough (`0,0` or `(W, 0)`) or a named point (`bed.ne`); the solver makes them exact.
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
  array cols of col 5 x 6 m [, 4 x 7.2 m] [up]   |   array a of x 4 by 1000,500   |   array ring of x 8 around 0,0 [angle 180]
  parallel a b | perpendicular a b | equal a b [c…] | collinear a b | tangent a b | concentric a b | coincident p q
  horizontal l (or p q) | vertical l | symmetric p q about axis | midpoint p of l | on p curve | fix p [at 0,0]
  dim bed.south = 3.6 m | dim a to b = 1200 [horizontal|vertical] | dim r c = 225 | dim d c = 450 | dim angle a b = 30° | dim x ref
  label bed \"Bedroom 1\" [height 250]   |   text \"N\" at 0,12 m [height 250] [align centre] [angle 90]
  hatch bed.walls ANSI31 [scale 2] [angle 45]   |   fill bed #f0f0f0 [opacity 0.5]    (`.walls`: what the walls are filled with; they come solid)
  trim slab inside bay   |   trim bay outside slab    (removes what lies inside/outside the closed shape, cut by it alone; union: trim A inside B, trim B inside A; notch A minus B: trim A inside B, trim B outside A; overlap: outside, outside)
  use e12 as north_wall    (existing geometry; raw ids like e12 also work wherever a name does)
  block chair of seat, back [base seat.start]    (Make block: the shapes become block `chair` and a copy, `chair.copy`, takes their place; the shapes' names are gone. Shapes with relations or dims among them make a parametric block: it keeps them and the variables their dims use, so `let W = 600 mm` then `dim top.south = W` before `block` makes W a value each copy can have its own of)
  place c1 chair at 2 m,0 [angle 90] [mirror] [scale 0.5] [type \"Queen\"] [with W = 900 mm, D = 450]    (a copy of a block made here or in the drawing, by name or id b1; copies take no relations or dimensions; `type` makes a parametric block's copy of one of its types, by name; `with` draws it with its own values)
  place queen \"Bed Queen\" against bed.north [centred | offset 600 from bed.nw]    (a name in quotes is a piece of the built-in library, drawn to real size: beds, sofas, tables, cabinets, \
appliances, toilets, tubs, lights …; the `library` tool lists them. `against` a room's side or a wall's face turns it to face the room, so never work out the angle yourself)
  place dw \"Dishwasher\" right of sink [gap 20 mm]   |   place t \"Dining table 6 seats\" in kitchen [angle 90]    (beside a piece, as seen facing the wall, backs in line; or in the middle of a room. A block of yours can go there too)
  type c1 \"King\"   |   type c1 none   |   type c1 save \"Wide\"    (a parametric block's copy becomes of another of its block's types, or of none; `save` makes its values a new type of the block, which it is then of)
  values c1 W = 900 mm, D = 450   |   values c1 reset    (change the values a parametric block's copy is drawn with, or go back to the block's; also chair.copy or an id like i5; a value the block can't be drawn with fails the script)
  insert chair from \"chair.drift\" [block \"Dining chair\"]    (a .drift, .dwg or .dxf file as a block to place: its only block, the whole drawing, or the block named; its parametric blocks keep their variables, types and limits)
  save chair to \"chair.drift\" [type \"Wide\"]    (a block, by name or id b1, to a file of its own: .drift keeps all of it, .dwg and .dxf its shape; written once every line has succeeded)
  explode c1 [to group]    (c1 becomes curves c1[1] … that later lines can use; also explode chair.copy or an id like i5)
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

fn failed(json: Value) -> ToolOutput {
    ToolOutput {
        json,
        image: None,
        is_error: true,
    }
}

/// `run_script`.
pub(super) fn call(s: &mut Session, a: &Value) -> ToolOutput {
    let Some(text) = a.get("script").and_then(Value::as_str) else {
        return failed(json!({ "error": "`script` (the script's text) is required" }));
    };
    let flag = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
    let (check, explain, render) = (flag("check"), flag("explain"), flag("render"));
    let statements = match parse::parse(text) {
        Ok(st) => st,
        Err(e) => return failed(e.json()),
    };
    if let Err(e) = names::check(&statements, &s.editor.doc) {
        return failed(e.json());
    }
    let before = s.editor.history.recorded();
    s.to_write = Some(Vec::new());
    let result = {
        let mut r = run::Runner::new(s);
        r.sources = statements
            .iter()
            .map(|st| (st.line, st.source.clone()))
            .collect();
        let mut outcome = Ok(());
        for st in &statements {
            if let Err(m) = r.statement(st) {
                outcome = Err(r.error(st, m));
                break;
            }
            r.did
                .push(json!({ "line": st.line, "did": run::meant(&st.stmt) }));
        }
        if outcome.is_ok() {
            r.check_layout();
        }
        outcome.map(|()| {
            let mut v = json!({
                "names": r.names(),
                "lines": r.did,
                "rooms": r.rooms(),
                "plain_numbers_in": r.unit().symbol(),
            });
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
    let held = s.to_write.take();
    let result = result.and_then(|v| {
        if !check {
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
