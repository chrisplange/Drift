//! The tools' names, descriptions and JSON schemas, and how to use them together.

use serde_json::{Value, json};

/// A tool as an assistant sees it.
#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON schema of the arguments (an object).
    pub schema: Value,
    /// Looks without changing the drawing or any file.
    pub read_only: bool,
}

/// How to work with the tools, for the assistant's instructions.
pub const INSTRUCTIONS: &str = "\
Drift is a tool for precision drawing in any discipline. It incorporates geometric relations and \
driving dimensions. These tools create and edit one Drift drawing at a time.

Working live in Drift, an answer may carry `ai_assist`: the user pressed AI Assist there after a clean-up (Simplify, Reduce to outline) whose result they don't want. It says what was run, with what settings, what it did, and which curves it was of (`ids`, or their number and `bounds`). Act on it before anything else: `render` that area, tell the user what you see, and improve it with these tools (`simplify` with other settings, or editing curves directly), asking what they want different if they haven't said.

Working live in Drift, call user_context to see what the user has picked, what is on their \
screen and what they changed: first thing when they say \"this\", \"these\" or \"here\" (what you \
draw next takes the place of their selection), and when an answer carries `user_edits`, which means \
they, or another assistant, made or undid something since you last looked.

To show the user a change before it is made, use propose.

Coordinates and lengths are millimetres with y up; angles are degrees counter-clockwise from +x. \
Ids: entities e12 (points and curves), constraints c3, layers l1, fills f2, texts t4, \
blocks b1, block copies i5, groups g2.

Text (signs, lettering, labels): add_text and edit_text set its words, font, bold, italic, height \
and layer; list_texts says where each is and the box its letters take up; transform moves, turns, \
scales and mirrors it by its id, with or without geometry.

Sheets (the pages that print): views makes a named view of a region of the model at a scale and \
says what it shows; sheets places views on a sheet, moves them and lines them up; \
sheet_dimensions adds and moves a sheet's own dimensions; notes adds notes with leaders, in the \
model or on a sheet; annotations adds centre marks, callouts, ordinates, section and elevation \
marks, grid lines and level, coordinate and slope markers; render with `sheet` returns a picture of the sheet as it prints.

Work the way Drift is meant to be used, not by computing exact coordinates:
1. To build or change geometry, write a Drift script and call run_script: rooms, walls, openings, \
grids, arrays, relations and dimensions by name, in one call that is one undo step (its description \
has the language). Use the single tools for looking, and for small fixes to existing ids: sketch \
approximate geometry with add_geometry (rough coordinates are fine; shapes that share a coordinate \
or a point id are joined).
2. State intent with relations and dimensions, in the script or with add_relations (horizontal, perpendicular, parallel, equal, coincident, \
symmetric, ...) and add_dimensions (lengths, distances, radii, angles; values may be numbers in \
mm or text with units and variables such as \"3.6 m\", \"W/2\", \"12'6\\\"\"). The solver moves the \
geometry to satisfy them.
3. Check: call analyze (degrees of freedom, conflicts, open ends, closed areas) and render (a \
PNG with ids, relation tags and colours: blue can still move, black is fully defined, red \
conflicts). Fix what's wrong and repeat. A drawing is done when analyze says it is fully defined \
(fix one point, e.g. a corner at the origin, to pin the whole sketch in place).

For a part that repeats (a fixture, a door leaf, a profile), draw it once, make it a block with \
blocks, and place copies of the block instead of drawing it again. Copies are not solved: each \
sits where it is placed, at its angle and scale.

A drawing or block from another program (a manufacturer's DWG, an exported PDF) usually comes \
with faults: curves chopped into short segments, lines drawn twice or over each other, ends that \
miss by a hair, stray points. blocks insert_file with `simplify`: true turns such a file into \
one clean block in a single call (then blocks place puts copies of it); import_file with \
`simplify`: true brings it in mended as plain curves, and simplify mends what is already drawn. \
Each says what it did and what is still open, numbers the closed areas (`regions`) and returns a \
picture with those numbers in it. To fill a block's parts, look at that picture to tell which \
number is which part, then blocks fill with `fills` by number (`fill`: \"silhouette\" makes the \
block hide what it is placed over). Check the size it reports: a file that says no unit may \
need `unit`.

Every change is one undo step and all or nothing: a failed call changes nothing. Use undo to \
step back, and batch to make several calls one step. Save with save_drawing.";

fn coord() -> Value {
    json!({ "description": "[x, y] in mm", "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 })
}

fn point_ref() -> Value {
    json!({ "description": "[x, y] in mm, or the id of an existing point (\"e5\")", "anyOf": [
        { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
        { "type": "string" }
    ]})
}

fn id(what: &str) -> Value {
    json!({ "type": "string", "description": what })
}

fn ids(what: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": what })
}

fn value() -> Value {
    json!({ "description": "A number (mm, or degrees for angles) or text as typed in Drift: units, variables, expressions (\"3600\", \"3.6 m\", \"W/2 + 100\", \"12'6\\\"\"). A bare number in text is in the drawing's display unit, also when added to or taken from a length: \"W/2 + 100\" adds 100 mm in a millimetre drawing and 100 inches in an inch drawing",
            "anyOf": [{ "type": "number" }, { "type": "string" }] })
}

/// The rows of a grid.
fn array_rows(what: &str) -> Value {
    json!({ "description": format!("{what}: two of count (rows, the first too), spacing and length; angle from the first direction (default 90)"),
            "type": "object", "properties": {
                "count": { "anyOf": [{ "type": "number" }, { "type": "string" }] },
                "spacing": value(), "length": value(), "angle": value(), "clear": { "type": "boolean" }
            } })
}

/// A place of an array.
fn place() -> Value {
    json!({ "anyOf": [{ "type": "integer" }, { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2 }] })
}

/// A view on a sheet that another is placed beside.
fn beside() -> Value {
    json!({ "description": "place: a view on the sheet to put it beside: its id or name, or its index there", "anyOf": [{ "type": "string" }, { "type": "integer" }] })
}

fn object(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

/// Every tool. Every object that lists its properties takes no others
/// (`additionalProperties: false`), and [`check`] holds calls to that (#602).
pub fn tools() -> Vec<ToolSpec> {
    let mut tools = unsealed();
    for t in &mut tools {
        seal(&mut t.schema);
    }
    tools
}

/// Mark every object schema in `schema` that lists properties, and says nothing about
/// others, as taking no others.
fn seal(schema: &mut Value) {
    let Some(o) = schema.as_object_mut() else {
        return;
    };
    if let Some(Value::Object(props)) = o.get_mut("properties") {
        for p in props.values_mut() {
            seal(p);
        }
        o.entry("additionalProperties").or_insert(json!(false));
    }
    if let Some(items) = o.get_mut("items") {
        seal(items);
    }
    if let Some(extra @ Value::Object(_)) = o.get_mut("additionalProperties") {
        seal(extra);
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(Value::Array(branches)) = o.get_mut(key) {
            branches.iter_mut().for_each(seal);
        }
    }
}

/// Refuse an argument `tool`'s schema doesn't name, at any depth, with where it is and the
/// name likely meant (#602). Other checks are left to the tools.
pub fn check(tool: &str, args: &Value) -> Result<(), String> {
    static SCHEMAS: std::sync::OnceLock<std::collections::HashMap<&'static str, Value>> =
        std::sync::OnceLock::new();
    let schemas = SCHEMAS.get_or_init(|| tools().into_iter().map(|t| (t.name, t.schema)).collect());
    match schemas.get(tool) {
        Some(schema) => check_value(schema, args, ""),
        None => Ok(()),
    }
}

fn check_value(schema: &Value, v: &Value, path: &str) -> Result<(), String> {
    if let Some(Value::Array(branches)) = schema.get("anyOf") {
        // One branch that takes it is enough; else the first branch's complaint.
        let tried: Vec<_> = branches.iter().map(|b| check_value(b, v, path)).collect();
        if tried.iter().any(Result::is_ok) || tried.is_empty() {
            return Ok(());
        }
        return tried.into_iter().find(Result::is_err).unwrap_or(Ok(()));
    }
    match v {
        Value::Object(o) => {
            let props = schema.get("properties").and_then(Value::as_object);
            let closed = schema.get("additionalProperties") == Some(&json!(false));
            for (k, x) in o {
                let at = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                match props.and_then(|p| p.get(k)) {
                    Some(s) => check_value(s, x, &at)?,
                    None if closed => {
                        let names: Vec<&str> =
                            props.map_or(vec![], |p| p.keys().map(String::as_str).collect());
                        return Err(unknown(&at, k, &names));
                    }
                    None => {
                        if let Some(extra @ Value::Object(_)) = schema.get("additionalProperties") {
                            check_value(extra, x, &at)?;
                        }
                    }
                }
            }
            Ok(())
        }
        Value::Array(items) => match schema.get("items") {
            Some(s) => items
                .iter()
                .enumerate()
                .try_for_each(|(i, x)| check_value(s, x, &format!("{path}[{i}]"))),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// The refusal for an unknown argument `name` at `at`, with the nearest of `names`.
fn unknown(at: &str, name: &str, names: &[&str]) -> String {
    let near = names
        .iter()
        .map(|n| (distance(&name.to_ascii_lowercase(), n), *n))
        .min()
        .filter(|(d, n)| *d <= (n.len() / 3).max(2));
    match near {
        Some((_, n)) => format!("unknown argument `{at}` (did you mean `{n}`?)"),
        None if names.is_empty() => format!("unknown argument `{at}`: this takes none here"),
        None => format!(
            "unknown argument `{at}` (it takes {})",
            names
                .iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Edit distance between two names (insertions, deletions, substitutions and swaps of
/// neighbours each count one).
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

fn unsealed() -> Vec<ToolSpec> {
    let layer = json!({ "type": "string", "description": "Layer id (\"l2\") or name" });
    let layer_props = json!({
        "name": { "type": "string" }, "color": { "type": "string", "description": "#rrggbb" },
        "weight_mm": { "type": "number" }, "line_type": { "type": "string", "enum": ["continuous", "dashed", "hidden", "center", "phantom"] },
        "visible": { "type": "boolean" }, "locked": { "type": "boolean" }
    });
    let mut layer_update = layer_props.clone();
    layer_update["layer"] = layer.clone();
    let region = json!({ "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4,
        "description": "[min_x, min_y, max_x, max_y] in mm" });
    vec![
        ToolSpec {
            name: "new_drawing",
            description: "Start a new, empty drawing. In Drift (over its AI link) it opens in a tab of its own and the user's drawing stays as it is; otherwise the current drawing is discarded unless saved.",
            schema: object(
                json!({
                    "units": { "type": "string", "enum": ["mm", "cm", "m", "in", "ft", "ft-in", "in-frac"], "description": "Display units (coordinates stay mm)" },
                    "scale": { "type": "number", "description": "Drawing scale n of 1:n, for printed text and dimension sizes (e.g. 50)" }
                }),
                &[],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "set_scale",
            description: "Set the drawing's scale, which dimension text, arrows and new text are sized for (a new drawing is at 1:1, where a house plan's are too small to read: 1:50 or 1/4\" = 1'-0\" suits one). The geometry stays full size, and so does text already there. One undo step. In a script, write `scale 1:50` first.",
            schema: object(
                json!({ "scale": { "anyOf": [{ "type": "number" }, { "type": "string" }], "description": "\"1:50\", \"1/4\\\" = 1'-0\\\"\", or the n of 1:n" },
                    "style": { "type": "string", "enum": ["iso", "asme", "architectural"], "description": "What dimensions and notes are drawn by (default: as it is): `architectural` is ticks, smaller text and no brackets on reference dimensions, for floor plans" } }),
                &["scale"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "open_drawing",
            description: "Open a .drift file. Returns the same summary as drawing_info. In Drift (over its AI link) it opens in a tab of its own and the user's drawing stays as it is; a file that is open already comes to the front, with any unsaved changes, instead of being read again.",
            schema: object(json!({ "path": { "type": "string" } }), &["path"]),
            read_only: false,
        },
        ToolSpec {
            name: "save_drawing",
            description: "Save the drawing as a .drift file (to `path`, or where it was opened or last saved). If the drawing came from a newer Drift and saving would lose some of what that build wrote (things this version doesn't know, on something since deleted), nothing is saved and the error says so: tell the user, and save with `anyway` only if they agree. The same if something else has changed the file since it was opened or last saved here.",
            schema: object(
                json!({
                    "path": { "type": "string" },
                    "anyway": { "type": "boolean", "description": "Save even though things from a newer Drift, or what something else has written to the file since, will be lost." }
                }),
                &[],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "drawing_info",
            description: "Summary of the drawing: units, scale, bounds, counts, layers, variables, how many notes there are in the model and on each sheet (people add them by hand too: notes list says what they are), sheets and views (their ids and names: the sheets and views tools list them in full), blocks (id, name, how many curves, fills and copies), groups, walls and openings (their ids, sizes and centrelines), degrees of freedom.",
            schema: object(json!({}), &[]),
            read_only: true,
        },
        ToolSpec {
            name: "user_context",
            description: "What the user is doing in the open Drift window. `selection`: what they have picked, by kind and id (curves, points, walls, openings, fills, texts, block copies, annotations, dimensions and relations, an area by a point in it, a room, an underlay), with up to 30 curves and points described and the bounds. `view`: the region of the model on their screen (pass it to render as `region` to see that part), or the sheet shown. `tool`: the tool in hand. `editing`: a block or group open for editing. `changes`: what was done since your last user_context, apart from your own calls: the steps, what they added, changed and deleted by id, and what was undone (`by` \"you\" are your own, undone by the user: don't simply make those again). Call it first when the user says \"this\", \"these\", \"here\" or \"what I just did\", or when a reply carries `user_edits`. It changes nothing. Only for a drawing open in Drift.",
            schema: object(json!({}), &[]),
            read_only: true,
        },
        ToolSpec {
            name: "undo",
            description: "Undo the last change(s). Each tool call that changed the drawing is one step.",
            schema: object(json!({ "steps": { "type": "integer", "minimum": 1 } }), &[]),
            read_only: false,
        },
        ToolSpec {
            name: "redo",
            description: "Redo undone change(s).",
            schema: object(json!({ "steps": { "type": "integer", "minimum": 1 } }), &[]),
            read_only: false,
        },
        ToolSpec {
            name: "library",
            description: "What the built-in block library has to furnish a plan with: kitchen, bath, furniture, lighting, laundry and utility pieces, drawn to real sizes. Lists each family with its sizes (the drawing's, metric or US), and whether it stands against a wall or free. Place one with the script's `place queen \"Bed Queen\" against bed.north`, which turns it to face the room. Doors and windows aren't here: they are openings in walls.",
            schema: object(
                json!({ "search": { "type": "string", "description": "Words of a name or category, such as \"bath\" or \"sink base\" (default: everything)" } }),
                &[],
            ),
            read_only: true,
        },
        ToolSpec {
            name: "list_entities",
            description: "List curves (and optionally points) with their ids, defining point ids, coordinates, lengths, radii, layers and the group they are in. When the drawing has block copies they are listed too, as `block_copies` (id, block, name, at, angle, scale, mirror, layer, bounds): they are not entities, so they follow `layer` and `within` but are left out when `ids` or a curve `kind` is given (`kind: block_copy` lists only them).",
            schema: object(
                json!({
                    "kind": { "type": "string", "enum": ["point", "line", "circle", "arc", "ellipse", "ellipse_arc", "bezier", "block_copy"] },
                    "layer": layer,
                    "within": region,
                    "ids": ids("Only these entities"),
                    "include_points": { "type": "boolean", "description": "Also list points (default false)" },
                    "limit": { "type": "integer", "description": "Most to return (default 200)" }
                }),
                &[],
            ),
            read_only: true,
        },
        ToolSpec {
            name: "list_constraints",
            description: "List relations and dimensions (type, entities by role, value, expression, driven; a dimension whose label has been placed also its `label_offset`, and `label_spot` where its number is off its line), all or those on given entities.",
            schema: object(
                json!({
                    "entities": ids("Only constraints on these entities"),
                    "type": { "type": "string", "description": "Only this type, as it is listed (parallel, radius, horizontal_distance, ...), or a group: distance (every straight size: distance, horizontal_distance, vertical_distance and point_line), dimension (every dimension) or relation (every relation). An unknown one is refused with the names there are" }
                }),
                &[],
            ),
            read_only: true,
        },
        ToolSpec {
            name: "measure",
            description: "Measure without adding a dimension: a curve's length/radius/angle; distance between points (ids or coordinates), from a point to a line or circle; angle (and gap, if parallel) between two lines; or the area of the closed region around `inside`.",
            schema: object(
                json!({
                    "a": point_ref(), "b": point_ref(),
                    "inside": coord()
                }),
                &[],
            ),
            read_only: true,
        },
        ToolSpec {
            name: "add_geometry",
            description: "Add geometry; one undo step. Item types and their fields: \
point {at}; line {from, to}; polyline {points, closed}; rectangle {corner, width, height} or {from, to}; \
polygon {center, radius, sides, rotation} (regular, on a construction circle); circle {center, radius}; \
arc {center, start, end} (counter-clockwise) or {start, through, end}; ellipse {center, major (end of the major semi-axis), minor_radius}; \
bezier {from, c1, c2, to}. Positions are [x, y] or existing point ids; equal coordinates share one point, so shapes join (but never with the points of walls, offsets, arrays or trim: geometry drawn from those gets its own there). \
Lines within 3 degrees of level or plumb get horizontal/vertical relations (auto_relations). Returns the new ids by role (a rectangle's sides bottom/right/top/left and corners).",
            schema: object(
                json!({
                    "items": { "type": "array", "items": { "type": "object", "properties": {
                        "type": { "type": "string", "enum": ["point", "line", "polyline", "rectangle", "polygon", "circle", "arc", "ellipse", "bezier"] },
                        "at": point_ref(), "from": point_ref(), "to": point_ref(),
                        "points": { "type": "array", "items": point_ref() }, "closed": { "type": "boolean" },
                        "corner": coord(), "width": { "type": "number" }, "height": { "type": "number" },
                        "center": point_ref(), "radius": { "type": "number" }, "sides": { "type": "integer" }, "rotation": { "type": "number" },
                        "start": point_ref(), "end": point_ref(), "through": coord(),
                        "major": coord(), "minor_radius": { "type": "number" },
                        "c1": coord(), "c2": coord()
                    }, "required": ["type"] } },
                    "layer": layer,
                    "construction": { "type": "boolean", "description": "Make the curves construction geometry (reference only; doesn't print)" },
                    "auto_relations": { "type": "boolean", "description": "Default true" },
                    "join": { "type": "boolean", "description": "Share points with existing points at the same coordinates (default true)" }
                }),
                &["items"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "add_walls",
            description: "Add walls, as Drift's Wall tool makes them: each runs along `points` and has faces, joins and a fill of its own; one undo step. Prefer the script's `room` and `wall`, which use this. `thickness` and `height` may use variables; a wall without a `height` is as high as the drawing's walls. `side`: which side of the line the wall lies on, going along it (default centre). `closed`: a ring, as round a room. An end on another wall's centreline joins it. Returns each wall's id (w..), its centreline curves and points: relate and dimension those, or the wall's faces, to other walls only.",
            schema: object(
                json!({
                    "walls": { "type": "array", "items": { "type": "object", "properties": {
                        "points": { "type": "array", "items": point_ref() }, "closed": { "type": "boolean" },
                        "thickness": value(), "height": value(), "side": { "type": "string", "enum": ["centre", "left", "right"] },
                        "layer": layer, "with_layer_of": { "type": "array", "items": { "type": "string" }, "description": "Walls (w..): if the new one joins one of these, it goes on that one's layer instead, unless that is locked, so that no line parts them (`on_layer_of` in the result says which; `parted_from` those it joins on other layers)" }, "auto_relations": { "type": "boolean", "description": "Level or plumb relations for lines within 3 degrees (default true)" }
                    }, "required": ["points", "thickness"] } }
                }),
                &["walls"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "set_walls",
            description: "Change walls' thickness, their height (null: as high as the drawing's walls), which side of their line they lie on, or their fill; one undo step.",
            schema: object(
                json!({
                    "ids": ids("Wall ids (w..)"), "thickness": value(),
                    "height": { "anyOf": [value(), { "type": "null" }] },
                    "side": { "type": "string", "enum": ["centre", "left", "right"] },
                    "fill": object(json!({
                        "kind": { "type": "string", "enum": ["solid", "paper", "hatch", "none"] },
                        "pattern": { "type": "string" }, "scale": { "type": "number" }, "angle": { "type": "number" },
                        "color": { "type": "string", "description": "#rrggbb" }, "opacity": { "type": "number" }
                    }), &[])
                }),
                &["ids"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "add_openings",
            description: "Add doors, windows and plain openings in walls, drawn with their symbols; one undo step. Prefer the script's `door`, `window` and `opening`, which use this. `width` is the door or window itself: the cut is wider by its frame. `at`: \"centred\" on the segment (the default), or {from: start|end of the segment, offset: to the nearer jamb}, or {from, between: [a, b]} to centre it between two distances from that end. `hinge`: the jamb a door turns on, nearer the segment's start or end; `swing`: the side of the wall a door opens to (a window's room side), going along the segment. `sill`: how far over the floor it starts (left out: a door stands on the floor, a window's isn't known). Lengths may use variables. Returns each opening's id (o..), cut and jambs.",
            schema: object(
                json!({
                    "openings": { "type": "array", "items": { "type": "object", "properties": {
                        "kind": { "type": "string", "enum": ["door", "window", "opening"] },
                        "wall": id("Wall id (w..)"), "segment": { "type": "integer", "description": "Which segment of the wall's centreline, from 0 (the default)" },
                        "width": value(), "sill": value(),
                        "at": { "anyOf": [{ "type": "string", "enum": ["centred"] }, object(json!({
                            "from": { "type": "string", "enum": ["start", "end"] }, "offset": value(),
                            "between": { "type": "array", "items": value() }
                        }), &[])] },
                        "hinge": { "type": "string", "enum": ["start", "end"] },
                        "swing": { "type": "string", "enum": ["left", "right"] },
                        "family": { "type": "string", "description": "A library family, such as door.pocket or window.fixed (default: a single door, or a double one when too wide for that; a window of the usual kind)" },
                        "layer": { "type": "string", "description": "Layer id (\"l2\") or name for its symbol (default: the wall's; the cut itself is the wall's)" }
                    }, "required": ["kind", "wall", "width"] } }
                }),
                &["openings"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "add_relations",
            description: "Add geometric relations; one undo step. Types and fields: coincident {a, b points}; horizontal / vertical {line} or {a, b points}; \
parallel, perpendicular, equal, collinear {a, b lines} (equal and concentric/coradial/tangent also take circles and arcs); tangent {a, b} (b may also be an elliptical arc or curve that a ends on: tangent at that end); \
concentric, coradial {a, b}; on_curve {point, curve}; symmetric {a, b points, axis line}; midpoint {point, line}; fix {point, at?} (pins it; defaults to where it is). \
Walls and openings relate only to other walls and openings, never to sketch geometry. Relations already implied are skipped; one that conflicts fails the call.",
            schema: object(
                json!({
                    "relations": { "type": "array", "items": { "type": "object", "properties": {
                        "type": { "type": "string", "enum": ["coincident", "horizontal", "vertical", "parallel", "perpendicular", "equal", "tangent", "concentric", "coradial", "collinear", "on_curve", "symmetric", "midpoint", "fix"] },
                        "a": { "type": "string" }, "b": { "type": "string" }, "line": { "type": "string" },
                        "point": { "type": "string" }, "curve": { "type": "string" }, "axis": { "type": "string" },
                        "at": coord()
                    }, "required": ["type"] } }
                }),
                &["relations"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "add_dimensions",
            description: "Add driving dimensions, which move the geometry to their values; one undo step. Types: length {line}; distance {a, b} (two points; a point and a line gives the perpendicular distance; two parallel lines the gap between them); \
horizontal / vertical {a, b} or {line}; point_line {point, line}; radius / diameter {curve}; radial_gap {a, b concentric circles/arcs} (the gap between them: the difference of their radii); angle {a, b lines} (counter-clockwise from a to b), or angle {at, a, b points}: about the corner `at`, counter-clockwise from the way to a to the way to b, 0 to 360 (swap a and b for the other side; not on points of walls, offsets, arrays or block copies). \
`value` links to variables when it uses them. A dimension that would over-define the sketch fails unless driven: true (a reference that only shows the measurement). Between a wall or opening and sketch geometry a dimension is always a reference: give no `value`. When every view that shows what a dimension measures cuts part of it off at its crop, `cut_off` says which views and the region each would need.",
            schema: object(
                json!({
                    "dimensions": { "type": "array", "items": { "type": "object", "properties": {
                        "type": { "type": "string", "enum": ["length", "distance", "horizontal", "vertical", "point_line", "radius", "diameter", "radial_gap", "angle"] },
                        "a": { "type": "string" }, "b": { "type": "string" }, "line": { "type": "string" },
                        "at": { "type": "string", "description": "Angle about a point: the corner's point id" },
                        "point": { "type": "string" }, "curve": { "type": "string" },
                        "value": value(),
                        "driven": { "type": "boolean" },
                        "hidden": { "type": "boolean", "description": "Not drawn, on the canvas or in print; it still drives (default false)" },
                        "if_free": { "type": "boolean", "description": "Leave it out, rather than fail, where the sketch already holds that size (`already_held` says which)" },
                        "label_offset": { "description": "Where the label sits, as an offset in mm from the measured thing", "type": "array", "items": { "type": "number" } },
                        "arrows": { "type": "string", "enum": ["closed", "open", "tick", "dot", "heavy_tick", "open_dot", "box", "triangle", "loop", "none"], "description": "How its ends are drawn (default: the drawing's way)" },
                        "text_at": { "type": "string", "enum": ["above", "in_line", "below", "horizontal"], "description": "Where its number goes on its line (default: the drawing's way)" },
                        "extension_starts": { "type": "array", "items": { "type": ["number", "null"] }, "description": "How far from each measured point its extension line starts, in mm toward the dimension line (null: just off the point)" },
                        "label_spot": { "type": "array", "items": { "type": "number" }, "description": "Its number off its line: [along, across] from the line's middle, in mm on paper" }
                    }, "required": ["type"] } }
                }),
                &["dimensions"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "set_dimension",
            description: "Change a dimension's value (or expression), make it driven/driving, hide or show it (a hidden one still drives), move its label or change how it is drawn.",
            schema: object(
                json!({ "id": id("Dimension id, e.g. c7"), "value": value(), "driven": { "type": "boolean" }, "hidden": { "type": "boolean" },
                        "label_offset": { "description": "Where the label sits, as an offset in mm from the measured thing", "type": "array", "items": { "type": "number" } },
                        "arrows": { "type": "string", "enum": ["closed", "open", "tick", "dot", "heavy_tick", "open_dot", "box", "triangle", "loop", "none"], "description": "How its ends are drawn (default: the drawing's way)" },
                        "text_at": { "type": "string", "enum": ["above", "in_line", "below", "horizontal"], "description": "Where its number goes on its line (default: the drawing's way)" },
                        "extension_starts": { "type": "array", "items": { "type": ["number", "null"] }, "description": "How far from each measured point its extension line starts, in mm toward the dimension line (null: just off the point)" },
                        "label_spot": { "type": ["array", "null"], "items": { "type": "number" }, "description": "Its number off its line: [along, across] from the line's middle, in mm on paper; null puts it back on its line" } }),
                &["id"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "remove_constraints",
            description: "Remove relations or dimensions by id.",
            schema: object(json!({ "ids": ids("Constraint ids") }), &["ids"]),
            read_only: false,
        },
        ToolSpec {
            name: "set_variables",
            description: "Create or change variables (parameters) that dimensions can use, e.g. W = 3600, D = W * 0.75; or remove them. Dimensions linked to a variable follow it. Returns the variables set and those whose values followed (`unchanged`: how many others there are); `all`: true returns every one, as a call that changes nothing does.",
            schema: object(
                json!({
                    "set": { "type": "array", "items": { "type": "object", "properties": {
                        "name": { "type": "string" }, "value": value(),
                        "kind": { "type": "string", "enum": ["length", "angle", "number"] }
                    }, "required": ["name", "value"] } },
                    "remove": { "type": "array", "items": { "type": "string" } },
                    "all": { "type": "boolean", "description": "Return every variable, not only those that changed (default false)" }
                }),
                &[],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "move_point",
            description: "Drag a point to a location; its relations pull the rest along. Fails if dimensions hold it elsewhere.",
            schema: object(
                json!({ "point": id("Point id"), "to": coord() }),
                &["point", "to"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "transform",
            description: "Move, rotate, scale or mirror curves and texts (t.. ids, alone or with curves), or array curves. A text moves by its anchor, turns with its angle, scales with its height (by one factor) and is mirrored by its middle, still reading forwards (`created_texts`). ops: move {by}; rotate {angle, about?}; scale {factor (or [fx, fy]), about?} (about defaults to the centre); \
mirror {axis line, keep_original (default true)}; linear_array {count, by} or {two of count, spacing, length; direction?, clear?}, rows? for a grid; circular_array {about, count, angle (total, default 360)}; path_array {along (a curve; those joined to it end to end too), count and spacing (as many as fit), or count alone (evenly), or spacing alone (at most that, evenly); align (default true: turned with the path), reverse (the other way than it goes by itself: towards the longer part)}. What an op has no use for is refused. \
An array (`array`: its id) follows its original: change the original and every copy changes, and count, spacing, length and angles take variables. Its copies take no relations, dimensions or trims of their own; `plain: true` makes copies that do. Change it with edit_array. `copy` transforms a copy (move, rotate, scale).",
            schema: object(
                json!({
                    "op": { "type": "string", "enum": ["move", "rotate", "scale", "mirror", "linear_array", "circular_array", "path_array"] },
                    "ids": ids("Curves (e..) and texts (t..) to transform"),
                    "by": coord(), "angle": value(), "about": coord(),
                    "factor": { "anyOf": [{ "type": "number" }, { "type": "array", "items": { "type": "number" } }] },
                    "axis": id("Mirror line"), "keep_original": { "type": "boolean" },
                    "count": { "description": "How many, the original too: a number, or text with variables", "anyOf": [{ "type": "number" }, { "type": "string" }] },
                    "spacing": value(), "length": value(), "direction": value(),
                    "clear": { "type": "boolean", "description": "The spacing is the gap left between copies, not center to center" },
                    "rows": array_rows("A grid's second direction"),
                    "along": id("A curve of the path"), "align": { "type": "boolean" }, "reverse": { "type": "boolean" },
                    "dimension": { "type": "boolean", "description": "Also show the spacing as a dimension" },
                    "plain": { "type": "boolean" }, "copy": { "type": "boolean" }
                }),
                &["op", "ids"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "edit_array",
            description: "Change an array (its id, \"A1\", from transform or drawing_info): only what is given changes. Linear: count, spacing, length (two of them size it), direction, clear, rows (false for none); circular: about, count, angle; path: count, spacing, along, align, reverse. \
leave_out / put_back: places counted from 1, the original's (in a grid [place, row]). reverse: true turns a path's array round, or with `along` sends it the other way than it would go. detach (by itself): its copies become plain geometry. A center or an end tied to a point is let go when it is set here.",
            schema: object(
                json!({
                    "id": id("Array id"),
                    "count": { "anyOf": [{ "type": "number" }, { "type": "string" }] },
                    "spacing": value(), "length": value(), "direction": value(), "clear": { "type": "boolean" },
                    "rows": { "anyOf": [array_rows("A grid's second direction"), { "type": "boolean" }] },
                    "about": coord(), "angle": value(),
                    "along": id("A curve of another path"), "align": { "type": "boolean" }, "reverse": { "type": "boolean" },
                    "leave_out": { "type": "array", "items": place() }, "put_back": { "type": "array", "items": place() },
                    "dimension": { "type": "boolean", "description": "Show the spacing (or a ring's angle) as a dimension, or hide it; not along a path" },
                    "detach": { "type": "boolean" }
                }),
                &["id"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "offset",
            description: "Offset a curve and the chain it joins (e.g. a wall outline) by a distance towards `side`. The result is one offset object (`offset`: its id) with one distance that follows its source; Detach it (in Drift) to edit its curves.",
            schema: object(
                json!({ "id": id("A curve of the chain"), "distance": { "type": "number" }, "side": coord() }),
                &["id", "distance", "side"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "trim_extend_split",
            description: "trim: remove the piece of a curve around `at` between its crossings with other curves; extend: lengthen the end nearest `at` to the next curve; split: cut it in two at `at`. \
`against` (curve ids): only those cut, or are reached by an extend (a curve of a shape stands for the whole shape). \
`remove: inside|outside` with `by` (curves of a closed shape) and no `at`: remove every piece of the shape of `id` (and `ids`) lying inside or outside that shape, as Trim would piece by piece. \
`and_remove` then does the same to the shape `by`, against the first shape as it was. Union: remove inside, and_remove inside. The first minus `by`: inside, outside. The overlap: outside, outside. \
Two filled shapes trimmed into one outline keep one fill, the top one's.",
            schema: object(
                json!({
                    "id": id("Curve"),
                    "at": coord(),
                    "mode": { "type": "string", "enum": ["trim", "extend", "split"] },
                    "against": { "type": "array", "items": { "type": "string" }, "description": "Curve ids: only these cut (trim) or are reached (extend)" },
                    "remove": { "type": "string", "enum": ["inside", "outside"], "description": "Trim the shape of `id` where it lies inside or outside `by` (no `at`)" },
                    "by": { "type": "array", "items": { "type": "string" }, "description": "Curve ids of the closed shape to trim by" },
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "More curves trimmed with `id`" },
                    "and_remove": { "type": "string", "enum": ["inside", "outside"], "description": "Then trim `by` where it lies inside or outside the first shape as it was" },
                    "inside_of": { "type": "array", "items": { "type": "array", "items": coord() }, "description": "The inside of `by` as closed polygons, when `by` is no longer closed (trimmed open by an earlier call)" }
                }),
                &["id"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "fillet_chamfer",
            description: "Round (radius) or cut (chamfer: a distance or [d1, d2]) the corner where two curves meet, or several corners in one step. Dimensions and relations on a corner stay: the corner is kept as a construction point held where the two curves cross (a `corner` relation), and a midpoint or equal length on a side keeps measuring it from corner to corner.",
            schema: object(
                json!({
                    "corner": { "description": "A corner ([x, y] in mm, or a point id), or a list of corners", "anyOf": [
                        point_ref(),
                        { "type": "array", "items": point_ref(), "minItems": 1 }
                    ]},
                    "radius": { "type": "number" },
                    "chamfer": { "anyOf": [{ "type": "number" }, { "type": "array", "items": { "type": "number" } }] }
                }),
                &["corner"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "delete",
            description: "Delete entities (with their relations), constraints, fills, texts, block copies, walls or openings by id.",
            schema: object(
                json!({ "ids": ids("Ids: e.., c.., f.., t.., i.., w.., o..") }),
                &["ids"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "set_construction",
            description: "Make curves construction geometry (reference lines that don't print or bound areas), or normal again. `style` centre_line gives dash-dot lines that print but don't bound areas (grids, axes).",
            schema: object(
                json!({ "ids": ids("Curves"), "construction": { "type": "boolean" },
                        "style": { "type": "string", "enum": ["solid", "construction", "centre_line"], "description": "Instead of `construction`" } }),
                &["ids"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "layers",
            description: "Create, change or delete layers, move things onto one (`assign`: curves e.., texts t.., fills f.., block copies i.. and walls w..), change the order they are drawn in (`reorder`), or choose the current layer (where new geometry goes). `layers` in the result is the layers the call changed or named (`unchanged`: how many others there are), or every layer after `reorder`, with `all`: true, or when nothing is changed. They are in draw order, bottom to top: a layer's fills and text cover what is on the layers before it.",
            schema: object(
                json!({
                    "create": { "type": "array", "items": { "type": "object", "properties": layer_props.clone(), "required": ["name"] } },
                    "update": { "type": "array", "items": { "type": "object", "description": "{layer, ...properties as in create}", "properties": layer_update } },
                    "delete": { "type": "array", "items": { "type": "string" } },
                    "assign": { "type": "object", "properties": { "layer": { "type": "string" }, "ids": { "type": "array", "items": { "type": "string" } } } },
                    "reorder": { "type": "array", "description": "Each moves one layer in the draw order: just `above` or just `below` another layer, or `to` the top or the bottom", "items": { "type": "object", "properties": {
                        "layer": layer.clone(), "above": layer.clone(), "below": layer.clone(),
                        "to": { "type": "string", "enum": ["top", "bottom"] }
                    }, "required": ["layer"] } },
                    "current": layer,
                    "all": { "type": "boolean", "description": "Return every layer, not only those that changed (default false)" }
                }),
                &[],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "add_fill",
            description: "Fill or hatch the closed area around a point. Built-in hatch patterns: ANSI31 (diagonal, the default) to ANSI38; ISO02W100 to ISO15W100; materials (CONCRETE, EARTH, SAND, GRAVEL, STONE, INSULATION, WOOD, PLYWOOD, STEEL, GLASS); finishes at real size (SUBWAY-3X6, TILE-12X24, PENNY, HEX-2, FISHSCALE, PLANK-5, HERRINGBONE-3X18, BRICK-RUNNING, CMU-RUNNING, ASHLAR-RANDOM, CEILING-2X2, SIDING-LAP-6, SHINGLE and more); site (GRASS, WATER, MULCH, PEBBLES); decorative (LINES, GRID, DOTS, HONEYCOMB, CIRCLES); a finish made to size, by a name of its sizes in millimetres: TILE:WxH:offset:joint, BRICK:WxH:offset:joint or PLANK:LxW:0:joint (W along the course, H the course, joints included; offset 0 stacked, 2 half, 3 third, 4 quarter; joint 0 for single-line joints), e.g. TILE:609.6x304.8:3:3.175; the drawing may have imported more. Hatch `scale` multiplies the pattern's spacing. An area that is already filled gets no second fill: its fill takes the new style, and the result says `restyled`. Curves on a hidden layer bound areas like any others: when some are among the edges of the area filled, the result says so (`bounded_by_hidden`) and how to have each layer's areas found on their own (set_rules).",
            schema: object(
                json!({
                    "at": coord(), "kind": { "type": "string", "enum": ["solid", "paper", "hatch"], "description": "paper: opaque in the paper's colour, hiding what is beneath it" },
                    "pattern": { "type": "string" }, "scale": { "type": "number" }, "angle": { "type": "number" },
                    "color": { "type": "string", "description": "#rrggbb" }, "opacity": { "type": "number", "description": "0 to 1 (default 1: opaque, covering what is on the layers beneath it)" },
                    "layer": layer
                }),
                &["at"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "set_rules",
            description: "Change the drawing's rules for closed areas and fills (Drawing settings in Drift; drawing_info gives them as `rules`); one undo step, and the fills there follow. `areas_by_layer`: closed areas are found among each layer's curves on their own, so lines on other layers (a hidden shelf behind a door, furniture, notes) neither cut an area up nor close it; an outline must then be all on one layer. Off (the default), every layer's curves bound areas together, a hidden layer's too. `fills_cover`: each fill is drawn over what is on the layers beneath it, its outline on top (the default); off, every fill is under every curve. `follow_divided_fills`: a fill whose area an edit divides moves to the part round its seed; off (the default) it is kept whole and flagged.",
            schema: object(
                json!({
                    "areas_by_layer": { "type": "boolean" },
                    "fills_cover": { "type": "boolean" },
                    "follow_divided_fills": { "type": "boolean" }
                }),
                &[],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "add_text",
            description: "Add a line (or lines) of text. Height is the capital height in mm (default: readable when printed at the drawing scale). `font`: `sans` (the default) or `mono`, which are built in, or the family name of a font in the drawing or installed on this computer (\"Gotham\", \"Arial\"); one that is neither is refused, with the names near it, rather than shown in another font. A font is kept in the drawing where its licence allows, so the file reads the same elsewhere. Returns the text as list_texts does, with the `bounds` its letters take up: check those against the space it should fit.",
            schema: object(
                json!({
                    "text": { "type": "string" }, "at": coord(), "height": { "type": "number" },
                    "angle": { "type": "number" }, "align": { "type": "string", "enum": ["left", "center", "right"] },
                    "font": { "type": "string", "description": "sans, mono, or a font family's name" },
                    "bold": { "type": "boolean" }, "italic": { "type": "boolean" },
                    "line_spacing": { "type": "number", "description": "From one baseline to the next, in capital heights (default 1.6)" },
                    "wrap": { "type": ["number", "null"], "description": "Lines longer than this (mm) are broken at spaces (default: only where the text has a line break)" },
                    "layer": layer
                }),
                &["text", "at"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "edit_text",
            description: "Change texts (t..) that are there: only what is given changes, on every text in `ids`, and the rest of each stays as it is (a new height keeps the font). One undo step. `at` places one text; to move several, or to move, turn, scale or mirror text with geometry, use transform, which takes text ids too. `wrap`: null takes the wrapping off. Returns the texts as list_texts does.",
            schema: object(
                json!({
                    "ids": ids("Text ids (t..)"),
                    "text": { "type": "string" }, "at": coord(), "height": { "type": "number" },
                    "angle": { "type": "number" }, "align": { "type": "string", "enum": ["left", "center", "right"] },
                    "font": { "type": "string", "description": "sans, mono, or a font family's name" },
                    "bold": { "type": "boolean" }, "italic": { "type": "boolean" },
                    "line_spacing": { "type": "number", "description": "From one baseline to the next, in capital heights" },
                    "wrap": { "type": ["number", "null"], "description": "Lines longer than this (mm) are broken at spaces; null: only where the text has a line break" },
                    "layer": layer
                }),
                &["ids"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "list_texts",
            description: "List the drawing's texts: id, text, at (the anchor: on the first line's baseline, at its start, middle or end as `align` says), height (capital height, mm), angle, align, font, bold, italic, line_spacing, layer, and the `bounds` [min_x, min_y, max_x, max_y] and `size` its letters take up as drawn. `font_missing` marks a text whose font is neither in the drawing nor on this computer (`shown_in` says what it is drawn in).",
            schema: object(
                json!({
                    "layer": layer,
                    "within": region,
                    "ids": ids("Only these texts")
                }),
                &[],
            ),
            read_only: true,
        },
        ToolSpec {
            name: "blocks",
            description: "Blocks: a part drawn once and placed many times. ops: \
make {ids, name?, base?}: the curves `ids` (with the fills they enclose) become a block, and one copy of it takes their place; `base` is the block's base point ([x, y], default the middle of the curves), the point a copy is placed by. Curves with relations or dimensions among them make a parametric block (`parametric`: true): it keeps them, with the variables their formulas use (`variables`), and those leave the drawing; its copies can then be drawn with other values. To make a size a value copies can change, give its dimension a variable first (set_variables, then add_dimensions with the variable's name as the value). Curves with nothing relating them make a plain block. Either way a copy is rigid on the drawing. Returns the block (b..) and its copy (i..). \
place {block or library, at, angle?, mirror?, scale?, layer?}: put a copy of `block` (id or name), or of a piece of the built-in library (`library`: its name, see the `library` tool), with its base point at `at`, turned `angle` degrees counter-clockwise, mirrored left to right (before turning), `scale` times its size (default 1); it goes on the current layer unless `layer` is given. `values` draws a parametric block's copy with values of its own, as set_values does. \
set_values {copies, values}: draw copies (i..) of one parametric block with their own values for its variables: `values` is {name: value}, a value a number (mm, or degrees for an angle) or text with units (\"900 mm\", \"3'6\\\"\"); a yes/no value (it shows or hides part of the block in the copy: a copy lists it as true or false) is true or false; variables left out keep what the copy has. Only those copies change; the block and its other copies don't. A value the block can't be drawn with (its relations can't hold, a curve collapses or the shape flips) is refused and nothing changes. \
reset_values {copies}: the copies lose their own values and show their type (or, with none, the block as drawn) again. \
A parametric block can have types: named sets of values (a bed's Twin, Queen, King). A copy is of a type, or of none (the block as drawn), and its own values are changes on top of that. save_type {copies, name}: the first copy's values become a new type of its block, which the copies are then of. set_type {copies, type}: the copies become of that type (its name; null for none), without values of their own. place takes `type` too. Changing the block as drawn doesn't change its types. \
explode {copies, to_group?}: turn copies (i..) back into ordinary curves, which are returned as `created`; with `to_group`, each copy becomes a group named after its block (`groups`). The block stays, for other copies. \
from_group {group}: turn a group (id or name) into a block named after it, with one copy in its place. \
save_file {block, path, type?}: save a block to a file of its own, to use in other drawings: a .drift drawing keeps all it has (fills, relations, dimensions, variables, types, limits); .dwg and .dxf keep only its shape. The copy in the file shows `type`, or the block as drawn. An existing file is kept as .bak. \
insert_file {path, name?}: put a block from a .drift, .dwg or .dxf file in this drawing, to `place`: the file's only block, or the whole drawing as one block (`whole_drawing`; the blocks it holds are listed in `blocks_in_it`), or the block called `name`. A block the drawing already has is used as it is; a different one of the same name leaves the new one `Name (2)`. With `simplify`: true (.dwg and .dxf) the whole drawing is mended first, as the simplify tool does it, and becomes one clean block named after the file: one call from a faulty CAD block to a block to place. Where the thing is drawn in more detail than a block at scale wants (hundreds of closed areas: every rib of a shade, a mesh, knurling), add `outline`: true to keep only its silhouette and the lines between its large parts; look at the picture, and raise `detail` for fewer lines or lower it for more. A file that holds several views apart from each other (a manufacturer's sheet with a front, a side, a plan and a picture of the thing) lists them as `views`, in reading order with each one's size: call again with `view`: n to make a block of that one alone, named `File (view n)`, its middle at the base point; a block for a plan wants the plan, one for an elevation the front or the side. Strips far thinner than they are long, closed between two edges drawn nearly along each other, are not numbered or filled: `slivers` says how many there are. A drawing that is nearly the same on both sides of a level or upright line (nine in ten of its curves' ends have a twin within a fiftieth of its size of where they are seen in the line), as a manufacturer's block that was meant to be symmetric and was drawn a little differently on each side, is then made exactly so: one half is kept (`keep`, or the half that leaves more closed areas, then fewer open ends, then fewer curves; the top or the right where they are alike), what is on the other side goes, what crosses the line is cut on it, and the kept half is drawn again on the other side. `made_symmetric` says about which line, which half was kept and how far (`differed`) what went was from it; `symmetric`: false leaves the drawing as drawn. With `flatten`: true too, everything is first put on one layer with one look and the file's text (labels such as a part's name) is removed: `flattened` says how many layers, own looks and texts there were. `simplified` says what was done, with the drawing `before` and `after` (curves, closed `regions`, `open_ends`), and a picture comes back with the result in black and what changed, as it was, dashed in amber. `notes` says the size it came in at and the unit it was read in: a file that says no unit is read in `unit` (mm, cm, m, in or ft) if given, in inches if the file is set up for imperial drawing, else in the drawing's unit. With `link`: true the block follows the file (a linked file, as an XREF is: `follows`): Drift draws it again, every copy in place, when the file is saved again while the drawing is open there, and such a block is changed in its file, not here. \
regions {block}: the closed areas of a plain block's curves, numbered from the largest (the same numbers every time for the same curves): each with its `area`, a point `at` inside it, how many other areas it is `inside`, the `fill` it has, and its `twin` where the block is the same on both sides of a line (the number of the area it mirrors, or \"itself\" where it lies across that line). A picture comes back with each number written in its area: look at it to tell which area is which part. \
fill {block, fill?, fills?, twins?}: fill a plain block's closed areas, as one undo step; every copy follows. `fill`: \"silhouette\" fills every area with paper (opaque in the paper's colour), so that the block hides what it is placed over; \"none\" takes every fill away. `fills`: {area number: fill}, on top of that, a fill being \"paper\", \"none\" or an object as add_fill takes ({\"kind\": \"hatch\", \"pattern\": \"ANSI31\"}, {\"kind\": \"solid\", \"color\": \"#c8c8c8\", \"opacity\": 1}), with `opaque`: true to put paper under a hatch or a see-through colour so that it hides what the block is placed over too. Fill the solid parts of the thing (a chair's seat, back and arm pads) and leave the gaps between them (\"none\"): look at the picture to tell them apart. An area's twin gets the same fill unless it is given its own or `twins` is false. An area that had a fill loses it for the new one. Returns the areas as `regions` does, and the picture. insert_file takes `fill` and `fills` too, and with `simplify` or either of them returns `regions` and the numbered picture: one call from a faulty file to a clean, filled block. Not for a parametric block or one that follows a file. \
update_link {block, force?}: draw a block that follows a file again from the file as it is now, every copy where it is. When that would lose something of the drawing's (a type copies are of, a dimension on a curve that is gone) it is refused and says what, unless `force` is true. \
unlink {block}: the block follows no file from now on and keeps what it has, a block like any other. \
drawing_info lists the blocks (with the file each `follows`) and groups, list_entities the copies (a parametric block's with their `values`: each variable's value and whether it is the copy's `own`). Copies are not solved and take no relations or dimensions; delete removes one by its id. A block's own curves, relations and values are edited in Drift (Edit block), not here.",
            schema: object(
                json!({
                    "op": { "type": "string", "enum": ["make", "place", "set_values", "reset_values", "set_type", "save_type", "explode", "from_group", "save_file", "insert_file", "regions", "fill", "update_link", "unlink"] },
                    "ids": ids("make: the curves to make a block of"),
                    "name": { "type": "string", "description": "make: the block's name (default Block 1, Block 2, ...); it must not be taken. save_type: the new type's name. insert_file: the block to take from the file" },
                    "base": coord(),
                    "block": id("place, save_file, regions, fill, update_link, unlink: block id (\"b1\") or name"),
                    "fill": { "type": "string", "enum": ["silhouette", "none"], "description": "fill, insert_file: every closed area of the block filled with paper (silhouette), or every fill taken away (none)" },
                    "fills": { "type": "object", "description": "fill, insert_file: the block's closed areas by number and what each is filled with, like {\"1\": \"paper\", \"3\": {\"kind\": \"hatch\", \"pattern\": \"ANSI31\"}, \"5\": \"none\"}", "additionalProperties": { "anyOf": [{ "type": "string" }, { "type": "object", "additionalProperties": true }] } },
                    "twins": { "type": "boolean", "description": "fill, insert_file: an area's twin across the block's mirror line gets the same fill (default true)" },
                    "link": { "type": "boolean", "description": "insert_file: the block follows the file (default false: it is a copy of the file's)" },
                    "simplify": { "type": "boolean", "description": "insert_file: mend the file's drawing first and make it one block (default false)" },
                    "view": { "type": "integer", "description": "insert_file with `simplify`: which view of a file that holds several (a sheet with a front, a side and a plan), numbered from 1 as `views` lists them; the block is that view alone, its middle at the block's base point" },
                    "outline": { "type": "boolean", "description": "insert_file with `simplify`: reduce the drawing to its outline, for a thing drawn in more detail than a block at scale wants (a light fitting with every rib of its shade): closed areas smaller than `detail` of the whole are made one with their neighbours, and only the silhouette and the lines between the areas left stay; gaps in what is left are then closed (an end that meets nothing is joined to the nearest curve within a twentieth of the size), so that it can be filled. It throws drawn detail away, so ask for it only when the detail isn't wanted; `outlined` says what went" },
                    "detail": { "type": "number", "description": "insert_file with `outline`: the part of the whole area below which a closed area is small (default 0.02; 0.5 at most). Larger leaves fewer lines" },
                    "symmetric": { "type": "boolean", "description": "insert_file with `simplify`: a drawing that is nearly the same on both sides of a level or upright line is made exactly so (default true; false leaves it as drawn)" },
                    "keep": { "type": "string", "enum": ["top", "bottom", "left", "right"], "description": "insert_file with `simplify`: which half of a nearly symmetric drawing is kept and mirrored (default: the half that leaves more closed areas, then fewer open ends, then fewer curves; the top or the right where they are alike)" },
                    "flatten": { "type": "boolean", "description": "insert_file with `simplify`: first put everything on one layer with that layer's look and remove the file's text, so that curves drawn twice on different layers become one and the block is its outlines alone (default false)" },
                    "tolerance": { "type": "number", "description": "insert_file with `simplify`: how far apart is the same place, in mm (default: a thousandth of the drawing's size, at most 1)" },
                    "unit": { "type": "string", "enum": ["mm", "cm", "m", "in", "ft"], "description": "insert_file: what one unit of a .dwg or .dxf file that says no unit is" },
                    "picture": { "type": "boolean", "description": "insert_file with `simplify` or a fill, regions, fill: return the picture (default true)" },
                    "force": { "type": "boolean", "description": "update_link: update even when something of the drawing's is lost by it (default false)" },
                    "library": { "type": "string", "description": "place: a piece of the built-in library by name, in place of `block` (\"Bed Queen\", \"Sink Base Double Door\")" },
                    "at": coord(),
                    "angle": { "type": "number", "description": "place: degrees counter-clockwise (default 0)" },
                    "mirror": { "type": "boolean", "description": "place: mirrored left to right, before turning (default false)" },
                    "scale": { "type": "number", "description": "place: times the block's size (default 1)" },
                    "layer": layer,
                    "values": { "type": "object", "description": "place, set_values: a parametric block's variables and the values this copy is drawn with, like {\"Width\": \"900 mm\", \"Depth\": 450, \"Knob\": false}", "additionalProperties": { "anyOf": [{ "type": "number" }, { "type": "string" }, { "type": "boolean" }] } },
                    "plain_lengths_mm": { "type": "number", "description": "place, set_values: what a plain number for a length in `values` is in millimetres (default 1; a script's calls give the drawing's unit)" },
                    "type": { "type": ["string", "null"], "description": "place, set_type, save_file: the name of a type of the block (null: none, the block as drawn)" },
                    "path": { "type": "string", "description": "save_file, insert_file: the file (.drift, .dwg or .dxf)" },
                    "overwrite": { "type": "boolean", "description": "save_file: replace a .dwg or .dxf file that is there without keeping it as .bak" },
                    "copies": ids("set_values, reset_values, set_type, save_type, explode: block copy ids (\"i5\")"),
                    "to_group": { "type": "boolean", "description": "explode: make each copy a group named after its block (default false)" },
                    "group": id("from_group: group id (\"g2\") or name")
                }),
                &["op"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "notes",
            description: "Notes: drafting text sized on paper (it prints the same height at any scale), with leaders to what it is about. Not add_text, which is lettering at a real size in the model. Without `sheet` a note is in the model and shows in every view that shows notes; with `sheet` it is on that sheet alone, placed in paper mm from the sheet's bottom left corner. ops: \
list {sheet?, view?}: each note's id (n.. in the model, a.. on a sheet), text, `at` (the middle of its text), `bounds` (the box its text takes up) and leaders, each with what it points `to` and where its `tip` is. Notes people added by hand are listed like any other. Without `sheet` it is the model's notes, or those `view` shows, and `on_sheets` says which sheets have notes of their own; with `sheet`, that sheet's, or those that point through `view`. \
add {text, at, edge?, leaders?, sheet?, view?}: `at` is where the middle of the text goes, or the middle of its left or right `edge`. `leaders`: each is [x, y], or the id of a point or a curve (the tip then follows that geometry; on a curve it is the spot nearest the text), or {to, end} with `end` one of arrow (default), open_arrow, dot, open_dot, tick, heavy_tick, box, triangle, loop, none. On a sheet, `view` (or `index`) says which view the leaders are seen through: they then point at the model there, by id or by model [x, y]; without it they point at paper [x, y]. \
update {id, sheet?, text?, at?, edge?, leaders? (model notes)} and the look. When the text or its look changes and no `at` is given, one edge of the text stays where it was: the side its lines are aligned by (`align`, left unless it was set) or `edge`, at the height its leader lands at. So a shortened note in a left-aligned column stays in it. \
align {ids, sheet?, edge?, x?, spacing?}: put notes in one column, in one undo step: their left (default), center or right `edge` in line with the first one's in `ids`, or at `x`. With `spacing` they also go one under the other in the order they are in, from the topmost down, so far apart (paper mm between their texts), or \"even\": equally between the topmost and the lowest. Leaders keep pointing where they did. \
delete {ids, sheet?}. \
A model note that every view showing what it points at cuts off at its crop comes back with `cut_off`: which views, and the region each would need. \
The look, for add and update: `frame` (none, box, rounded, circle, hexagon, slot, triangle), `height` (text height in paper mm; default the drawing's), `align`, `wrap` (paper mm; null: none), `bold`, `italic`, `underline`, `mask` (paper behind the text, so it reads over hatches), `angle`.",
            schema: object(
                json!({
                    "op": { "type": "string", "enum": ["list", "add", "update", "align", "delete"] },
                    "sheet": id("A sheet (id \"s2\" or name): the note is on it, not in the model"),
                    "view": id("add, on a sheet: the view its leaders are seen through, by id or name. list: only the notes it shows, or that point through it"),
                    "index": { "type": "integer", "description": "add and list, on a sheet: which view on the sheet, from 0, in place of `view`" },
                    "edge": { "type": "string", "enum": ["left", "center", "right"], "description": "add, update: what of the text `at` places (default its middle); update without `at`: what stays where it is. align: what is lined up (default left)" },
                    "x": { "type": "number", "description": "align: where the edges go (default: where the first note's is)" },
                    "spacing": { "anyOf": [{ "type": "number" }, { "type": "string", "enum": ["even"] }], "description": "align: paper mm between one text and the next, or \"even\"" },
                    "id": id("update: n.. (model) or a.. (sheet)"),
                    "ids": ids("delete, align: note ids"),
                    "text": { "type": "string" },
                    "at": coord(),
                    "leaders": { "type": "array", "items": { "anyOf": [
                        { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                        { "type": "string" },
                        { "type": "object", "properties": {
                            "to": point_ref(),
                            "end": { "type": "string", "enum": ["arrow", "open_arrow", "dot", "open_dot", "tick", "heavy_tick", "box", "triangle", "loop", "none"] }
                        }, "required": ["to"] }
                    ] } },
                    "frame": { "type": "string", "enum": ["none", "box", "rounded", "circle", "hexagon", "slot", "triangle"] },
                    "height": { "type": "number", "description": "Text height in paper mm" },
                    "align": { "type": "string", "enum": ["left", "center", "right"] },
                    "wrap": { "type": ["number", "null"] },
                    "bold": { "type": "boolean" }, "italic": { "type": "boolean" },
                    "underline": { "type": "boolean" }, "mask": { "type": "boolean" },
                    "angle": { "type": "number" }
                }),
                &["op"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "annotations",
            description: "Drafting annotations other than notes (the notes tool) and dimensions (add_dimensions): each is what Drift's own tool for it makes, sized on paper, and follows the geometry it is on. ops: \
list: each with its id (n..), type and what it is on. \
add {items}: one undo step; each item has a `type`: \
centre_mark {curve}: on a circle or arc. \
centreline {a, b}: midway between two lines, or through the centres of two circles, arcs or points. \
hole_callout {curve, suffix?, label_at?}: `4× Ø6 THRU`, counting the holes of that size; `suffix` defaults to THRU (\"\" for none). \
chamfer_callout {line, label_at?}: `2 × 45°` on a chamfer's line. \
ordinate {origin, point, axis: x|y, label_at?}: the X or Y distance of a point from an origin point; those from one origin line up. \
section {from, to, via?, label?, sheet?, flip?, view?}: a section mark, its cutting line from `from` to `to` (jogged through `via`), looking to the left of that way, or the right with `flip`; `label` defaults to the next letter. Linked to a `view`, its flags read that view's number and sheet, and `reads` in the result is what they say (\"2 / A-103\"). \
elevation {at, angle, label?, sheet?, view?}: an elevation mark looking along `angle` (degrees counter-clockwise from +x); `label` defaults to the next number. \
grid {line, name?, bubbles?}: make a line a grid line, named after the last one that runs its way (A, B, ... across 1, 2, ...); `bubbles`: both, start, end or none. \
level {at, datum?}: the height of a point above the datum point (default the origin). coordinates {at, base?}: a point's X and Y from the base point. slope {line, near?, show?}: how steep a line is, as ratio, percent or degrees. For these three `at` is [x, y], a point id, or a curve id (the spot nearest `near`); `label_offset` is where the text stands from there in paper mm, and `prefix`, `suffix` and `text` (in place of the value) go round it. \
`label_at` is where a callout's or an ordinate's text goes, in the model. \
update {id, ...}: only what is given, of what that kind has. delete {ids}.",
            schema: object(
                json!({
                    "op": { "type": "string", "enum": ["list", "add", "update", "delete"] },
                    "items": { "type": "array", "items": { "type": "object", "additionalProperties": true, "properties": {
                        "type": { "type": "string", "enum": ["centre_mark", "centreline", "hole_callout", "chamfer_callout", "ordinate", "section", "elevation", "grid", "level", "coordinates", "slope"] }
                    }, "required": ["type"] } },
                    "id": id("update: annotation id (\"n12\")"),
                    "ids": ids("delete: annotation ids"),
                    "label_at": coord(), "label_offset": coord(),
                    "suffix": { "type": "string" }, "prefix": { "type": "string" }, "text": { "type": "string" },
                    "label": { "type": "string" }, "sheet": { "type": "string" }, "flip": { "type": "boolean" },
                    "view": { "type": ["string", "null"], "description": "update, a section or elevation mark: the view it reads (null: none)" },
                    "from": coord(), "to": coord(), "at": coord(), "angle": { "type": "number" },
                    "name": { "type": "string" },
                    "bubbles": { "type": "string", "enum": ["both", "start", "end", "none"] },
                    "show": { "type": "string", "enum": ["ratio", "percent", "degrees"] }
                }),
                &["op"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "views",
            description: "Views of the model: a named crop of it at a scale, which sheets show (sheets place puts one on a sheet). ops: \
list: every view with its id (v..), name, scale, `region` (its crop in the model), what it shows and leaves out, and the sheets it is on. \
create {region, name?, scale?, shows?, place?}: a view of `region`; `scale` like \"1:12\" or \"1\\\" = 1'-0\\\"\" (default: the last view's, or the drawing's). A view at the drawing's scale shows the model's dimensions and notes; one at another scale starts with them off, since they are laid out for the drawing's scale (`shows` turns them on). `place` puts it on a sheet in the same undo step, as sheets place does: {sheet, at | right_of | left_of | above | below, line_up?, ...}. \
update {view, name?, region?, scale?, shows?, hidden_layers?}: only what is given changes, on every sheet the view is on. `shows`: {dimensions, notes, construction, fills, text, opening_marks}, each true or false. `hidden_layers`: the layers this view leaves out (all of them, in place of those it left out before). \
hide / show {view, ids}: leave single things out of this view alone, or show them again: curves (e..), texts (t..), fills (f..), block copies (i..), walls (w..), openings (o..) and dimensions (c..). The model and other views keep them (set_dimension `hidden` hides a dimension everywhere). \
delete {view}: the view goes, off every sheet it is on. \
A view is named by its id or by its name where only one has that name.",
            schema: object(
                json!({
                    "op": { "type": "string", "enum": ["list", "create", "update", "hide", "show", "delete"] },
                    "view": id("update, hide, show, delete: view id (\"v3\") or name"),
                    "name": { "type": "string" },
                    "region": region,
                    "scale": { "anyOf": [{ "type": "number" }, { "type": "string" }], "description": "\"1:12\", \"1/4\\\" = 1'-0\\\"\", or the n of 1:n" },
                    "shows": object(json!({
                        "dimensions": { "type": "boolean" }, "notes": { "type": "boolean" },
                        "construction": { "type": "boolean" }, "fills": { "type": "boolean" },
                        "text": { "type": "boolean" }, "opening_marks": { "type": "boolean" }
                    }), &[]),
                    "place": object(json!({
                        "sheet": id("The sheet (id \"s2\" or name)"),
                        "at": { "description": "The middle of its frame, [x, y] in paper mm (default: a free spot)", "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                        "right_of": beside(), "left_of": beside(), "above": beside(), "below": beside(),
                        "gap": { "type": "number" }, "line_up": { "type": "boolean" },
                        "model_point": coord(), "to_model_point": coord(),
                        "title": { "type": "boolean" }, "border": { "type": "boolean" }
                    }), &["sheet"]),
                    "hidden_layers": { "type": "array", "items": { "type": "string" }, "description": "update: layer ids or names" },
                    "ids": ids("hide, show: e.., t.., f.., i.., w.., o.., c..")
                }),
                &["op"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "sheets",
            description: "Sheets (the pages that print) and the views placed on them. Paper coordinates are millimetres from the sheet's bottom left corner, y up; a placed view's `at` is the middle of its frame, and its frame is its view's region at its scale. ops: \
list: every sheet with its id (s..), name, paper, `size`, `view_area` (the part clear of the border and title block), title block fields, and its views in order: `index` (from 0), view, `at`, `size`, `frame` [min_x, min_y, max_x, max_y], scale, region, title, border; and how many `notes` of its own it has. \
create {name?, paper?, portrait?, fields?}: a new sheet, numbered after the last and like it in paper and title block. `paper`: A4 to A0, ANSI-A to ANSI-E, or [width, height] in mm. \
update {sheet, name?, paper?, portrait?, fields?}: `fields` are the title block's {title, number, author, checked, date, company, material, status}. \
place {sheet, view, at? | right_of? | left_of? | above? | below?, gap?, line_up?, title?, border?}: put a view on the sheet with its middle at `at` (default: a free spot), or beside a view that is there, `gap` paper mm from it (default 20) with their bottom edges and titles (beside) or left edges (above, below) in line. `line_up`: true also brings the two drawings level (beside; the titles stay in line, as align's `titles` has it) or plumb (above, below), by the same point of the model or by `model_point` and `to_model_point` as align takes them. `title` writes its name and scale under it (default true). A frame that doesn't fit the drawing area is placed and said so. \
move {sheet, view or index, at | by, title?, border?}: move a placed view to `at` or by `by`; its own sheet notes go with it, and the dimensions through it follow. \
align {sheet, view or index, to_view or to_index, how, titles?}: move the first to line up with the second, which stays. `how`: left, center, right, top, middle, bottom line up the frames; level and plumb line up the drawings, so that the same point of the model is at one height (level: side by side, as an elevation beside its section with their floor lines in line) or one x (plumb: one above the other). For views at different scales, or of different parts of the model, give `model_point` (a point of the model in the first view) and `to_model_point` (the point it should be level or plumb with in the second). `titles`: true with level puts the two views' titles at one height too: neither drawing moves for it, but the crop of the one whose title is higher is made longer at the bottom (`longer` says which and its new region; never the other's shorter, which could cut its drawing). \
remove {sheet, view or index}: take a view off the sheet (the view itself stays). \
delete {sheet}. \
A sheet is named by its id or its name; a view on it by the view's id or name, or by `index` when the same view is on the sheet twice. Look at the result with render and `sheet`.",
            schema: object(
                json!({
                    "op": { "type": "string", "enum": ["list", "create", "update", "delete", "place", "move", "align", "remove"] },
                    "sheet": id("Sheet id (\"s2\") or name"),
                    "name": { "type": "string" },
                    "paper": { "anyOf": [{ "type": "string" }, { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }], "description": "A4, A3, A2, A1, A0, ANSI-A to ANSI-E, or [width, height] in mm" },
                    "portrait": { "type": "boolean" },
                    "fields": object(json!({
                        "title": { "type": "string" }, "number": { "type": "string" }, "author": { "type": "string" },
                        "checked": { "type": "string" }, "date": { "type": "string" }, "company": { "type": "string" },
                        "material": { "type": "string" }, "status": { "type": "string" }
                    }), &[]),
                    "view": id("place, move, align, remove: view id (\"v3\") or name"),
                    "index": { "type": "integer", "description": "move, align, remove: which view on the sheet, from 0, in place of `view`" },
                    "at": { "description": "place, move: the middle of the view's frame, [x, y] in paper mm", "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "by": { "description": "move: [dx, dy] in paper mm", "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "title": { "type": "boolean" }, "border": { "type": "boolean" },
                    "to_view": id("align: the view to line up with"),
                    "to_index": { "type": "integer", "description": "align: in place of `to_view`" },
                    "how": { "type": "string", "enum": ["left", "center", "right", "top", "middle", "bottom", "level", "plumb"] },
                    "titles": { "type": "boolean", "description": "align, level: the views' titles at one height too (default false)" },
                    "right_of": beside(), "left_of": beside(), "above": beside(), "below": beside(),
                    "gap": { "type": "number", "description": "place, beside a view: paper mm between the frames (default 20)" },
                    "line_up": { "type": "boolean", "description": "place, beside a view: bring the drawings level or plumb too (default false, or true with `model_point`)" },
                    "model_point": coord(), "to_model_point": coord()
                }),
                &["op"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "sheet_dimensions",
            description: "Dimensions placed on a sheet: they measure the model through one of the sheet's views and show on that sheet alone (a reference: they never drive). ops: \
list {sheet}: each with its id (a..), what it measures (as list_constraints says it), the view it is through, its value, and where it is on the paper: `anchor` (the middle of what it measures), `label_offset` (from there to its dimension line, paper mm along the model's axes) and `label_at` (that place on the paper). One that has not been moved has no `label_offset`: it is where a new dimension goes. \
add {sheet, view or index, dimensions}: `dimensions` as add_dimensions takes them (type and what is measured; no value), each with an optional `label_offset` in paper mm. \
update {sheet, id, label_offset? | label_at?, label_spot?, prefix?, suffix?, text?, above?, below?}: `label_offset` or `label_at` moves the dimension line, its number staying on it; `label_spot` puts the number off its line ([along, across] from the line's middle, paper mm; null puts it back). `text` is shown in place of the value; `above` and `below` are lines of text over and under the dimension line. \
delete {sheet, ids}.",
            schema: object(
                json!({
                    "op": { "type": "string", "enum": ["list", "add", "update", "delete"] },
                    "sheet": id("Sheet id (\"s2\") or name"),
                    "view": id("add: the view it measures through, by id or name"),
                    "index": { "type": "integer", "description": "add: which view on the sheet, from 0, in place of `view`" },
                    "dimensions": { "type": "array", "items": { "type": "object", "properties": {
                        "type": { "type": "string", "enum": ["length", "distance", "horizontal", "vertical", "point_line", "radius", "diameter", "radial_gap", "angle"] },
                        "a": { "type": "string" }, "b": { "type": "string" }, "line": { "type": "string" },
                        "at": { "type": "string" }, "point": { "type": "string" }, "curve": { "type": "string" },
                        "label_offset": { "type": "array", "items": { "type": "number" } }
                    }, "required": ["type"] } },
                    "id": id("update: sheet dimension id (\"a12\")"),
                    "ids": ids("delete: sheet dimension ids"),
                    "label_offset": { "type": "array", "items": { "type": "number" }, "description": "update: from its anchor to its dimension line, paper mm" },
                    "label_at": { "type": "array", "items": { "type": "number" }, "description": "update: where its dimension line's label goes, a point on the paper" },
                    "label_spot": { "type": ["array", "null"], "items": { "type": "number" }, "description": "update: its number off its line, [along, across] in paper mm; null: back on the line" },
                    "prefix": { "type": "string" }, "suffix": { "type": "string" }, "text": { "type": "string" },
                    "above": { "type": "string" }, "below": { "type": "string" }
                }),
                &["op", "sheet"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "import_file",
            description: "Import an SVG, PDF, Illustrator (.ai), DXF or DWG file as editable geometry or as an underlay to trace over. `scale` is model mm per paper mm (50 or \"1:50\" for a plan drawn at 1:50); for DXF and DWG it multiplies the file's own units. A DXF or DWG that says no unit is read in `unit` (mm, cm, m, in or ft) if given, in inches if the file is set up for imperial drawing, else in the drawing's unit; `notes` says which, and `size` what it came to. As geometry it returns the `ids` of the curves that came in. With `simplify`: true what came in is mended as the simplify tool does it (segmented curves made arcs and smooth curves, duplicates and stray points removed, gaps closed), within `tolerance`; `simplified` says what was done, and a picture comes back with the result in black and what changed, as it was, dashed in amber.",
            schema: object(
                json!({
                    "path": { "type": "string" },
                    "scale": { "anyOf": [{ "type": "number" }, { "type": "string" }] },
                    "as": { "type": "string", "enum": ["geometry", "underlay"] },
                    "page": { "type": "integer", "description": "PDF/AI page (default 1)" },
                    "simplify": { "type": "boolean", "description": "Geometry only: mend what came in (default false)" },
                    "unit": { "type": "string", "enum": ["mm", "cm", "m", "in", "ft"], "description": "What one unit of a DXF or DWG that says no unit is" },
                    "picture": { "type": "boolean", "description": "With `simplify`: return the before-and-after picture (default true)" },
                    "tolerance": { "type": "number", "description": "With `simplify`: how far apart is the same place, in mm (default: a thousandth of the size of what came in, at most 1)" },
                    "offset": coord(), "layer": layer
                }),
                &["path"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "simplify",
            description: "Mend a drawing made in another program (Drift's Simplify), as one undo step: the curves `ids`, or the whole drawing. Curves with no length, curves drawn twice and points nothing uses go; lines along each other or end to end, and arcs of one circle, become one; runs of short segments become the arc they are on, or a few smooth Bézier curves through their corners; ends within the tolerance of each other meet, and an end that stops just short of a curve (or runs just past it) is put on it, so outlines close and can be filled. An end that still meets nothing after all that is looked round up to 3 tolerances for another such end or a curve (`ends_stretched` says how many). Where the drawing is the same on both sides of a horizontal or vertical line (`symmetric_about`), both halves come out the same and meet on that line. `tolerance` (mm) is how far apart is the same place: by default a thousandth of the size of what is simplified, at most 1 mm; a smaller one changes less. Only curves alike in layer, look and line kind merge, and anything a relation, dimension, note, wall or array depends on is left as it is. Returns what was done, the farthest anything moved (`moved`), how far the new curves stand off the segments they replace (`sag`), and the drawing `before` and `after`: its curves, closed areas (`regions`) and the ends that still meet nothing (`open_ends`, each with the `gap` to the nearest curve: close those by hand, or with a larger `tolerance`). `regions` lists the closed areas there are now, numbered from the largest, each with a point `at` inside it (add_fill there fills it) and its `twin` across a mirror line. A picture comes back with the result as drawn, each area's number in it, over an amber band where curves changed (`picture`: false leaves it out). To turn a faulty CAD block from a file into a clean block in one call, use blocks insert_file with `simplify`: true.",
            schema: object(
                json!({
                    "ids": ids("The curves to simplify (default: the whole drawing)"),
                    "tolerance": { "type": "number", "description": "How far apart is the same place, in mm (default: a thousandth of the size of what is simplified, at most 1)" },
                    "picture": { "type": "boolean", "description": "Return the before-and-after picture (default true)" }
                }),
                &[],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "render",
            description: "Look at the drawing: returns a PNG of the whole drawing or a region, with dimensions, relation tags, entity id labels and definition colours, plus the pixel scale to map pixels back to coordinates. Use it after changes to check the result. With `sheet` it is a picture of that sheet as it prints instead: its views in their frames, its own notes and dimensions, title block and border (only `width` applies).",
            schema: object(
                json!({
                    "region": region.clone(),
                    "sheet": id("A sheet (id \"s2\" or name) to picture as it prints, in place of the model"),
                    "width": { "type": "integer", "description": "Pixels along the longer side (default 1024; a sheet's 1600)" },
                    "dimensions": { "type": "boolean", "description": "Default true" },
                    "relations": { "type": "boolean", "description": "Relation tags (default true)" },
                    "labels": { "type": "string", "enum": ["none", "curves", "all"], "description": "Entity id labels: curves (default) or curves and points" },
                    "dof_colors": { "type": "boolean", "description": "Colour curves by definition (default true)" },
                    "points": { "type": "boolean", "description": "Dots at curve ends (default true)" }
                }),
                &[],
            ),
            read_only: true,
        },
        ToolSpec {
            name: "analyze",
            description: "Check the sketch: degrees of freedom and which entities can still move, conflicting and redundant constraints, collapsed or overlapping curves, open ends, and closed regions with areas (mm² and m²), perimeters, centroids and boundary curves.",
            schema: object(json!({}), &[]),
            read_only: true,
        },
        ToolSpec {
            name: "export",
            description: "Export to a file: pdf (every sheet; with no sheets, as `placement` says: one A3 sheet with the drawing fitted, or the drawing at true size 1:1 on a page of its own size plus a 5 mm margin), svg (one sheet, `sheet` number from 1), ai (one sheet as an Adobe Illustrator file with the drawing's layers as Illustrator layers, paths as paths and text as text; with no sheets, the drawing at true size 1:1), dwg or dxf (model space at full size, AutoCAD 2018: layers, blocks, fills and hatches; with `sheets`, the sheets too), dxf-r12 (the same as DXF R12: lines, circles, arcs and polylines, curves as fine polylines, fills as solid triangles, hatches as lines, and text; layers and blocks but no line weights; for laser cutters and old software) or png (as render).",
            schema: object(
                json!({
                    "path": { "type": "string" },
                    "format": { "type": "string", "enum": ["pdf", "svg", "ai", "dwg", "dxf", "dxf-r12", "png"], "description": "Default: from the file's extension. It must agree with the extension (dxf-r12 goes with .dxf); a name with no extension gets the format's. Never a .drift file" },
                    "sheet": { "type": "integer" },
                    "sheets": { "type": "boolean", "description": "dwg and dxf only: also write the sheets with In exports on, each as a layout whose views are viewports onto the model (default false)" },
                    "placement": { "type": "string", "enum": ["fit", "true-scale"], "description": "PDF only (refused for other formats), and only used when the drawing has no sheets: fit (default) puts the drawing on one A3 sheet at the scale that fits; true-scale prints it at 1:1 on a page sized to it plus a 5 mm margin, with dimensions and notes at paper size" },
                    "hatches": { "type": "string", "enum": ["patterns", "lines"], "description": "ai only (refused for other formats): patterns (default) makes each hatch one path filled with a pattern swatch named after its pattern, which comes back into Drift as that hatch; lines draws them as loose lines" },
                    "region": region, "width": { "type": "integer" },
                    "overwrite": { "type": "boolean", "description": "Replace an existing file this server didn't export without keeping its last version as <name>.bak (by default it is kept)" }
                }),
                &["path"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "run_script",
            description: super::script::DESCRIPTION,
            schema: super::script::schema(),
            read_only: false,
        },
        ToolSpec {
            name: "batch",
            description: "Run several tool calls in order as one undo step; if one fails, none of them apply. Each call is {tool, args}; run_script can be one of them. A batch can't save (save_drawing after it); an export in it is written when it runs and isn't undone if a later call fails.",
            schema: object(
                json!({
                    "calls": { "type": "array", "items": { "type": "object", "properties": {
                        "tool": { "type": "string" }, "args": { "type": "object" }
                    }, "required": ["tool"] } }
                }),
                &["calls"],
            ),
            read_only: false,
        },
        ToolSpec {
            name: "propose",
            description: "Offer the user a change instead of making it: Drift shows what the calls would do over the drawing in the open window (new and moved things in colour, what goes dashed in red) with Accept and Reject, and changes nothing until they accept. `calls` is what `batch` takes, `note` says what it is in a few words (the user reads it, and it names the undo step). Use it when the user asks to see something first, when a change is large or you aren't sure it is what they mean, and always when Drift refuses a direct change because the user wants proposals. The answer says what it would do; an error means nothing was shown. Then tell the user and end your turn: your first call after they answer carries `proposal_answer`, accepted (with the calls' results, whose ids are the ones to use) or rejected. A new proposal takes the place of yours that is waiting; an empty `calls` withdraws it. No exports in it.",
            schema: object(
                json!({
                    "calls": { "type": "array", "items": { "type": "object", "properties": {
                        "tool": { "type": "string" }, "args": { "type": "object" }
                    }, "required": ["tool"] } },
                    "note": { "type": "string", "description": "What the change is, such as \"Move the door to the middle of the wall\"" },
                    "render": { "type": "boolean", "description": "Attach a picture of the drawing as it would be (default false)" }
                }),
                &["calls"],
            ),
            read_only: false,
        },
    ]
}
