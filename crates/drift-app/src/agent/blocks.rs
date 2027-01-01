//! Blocks: make one from curves, place copies of it, give copies of a parametric block
//! values of their own, explode copies, and turn a group into a block or a copy into a
//! group. Each calls what Drift's own commands call (Make block, the Block tool, the
//! Inspector's Values, Explode, Explode to group, Make block from group).

use std::collections::BTreeSet;

use drift_core::{EntityId, InstanceId};
use serde_json::{Value, json};

use super::args::{self, num, pt};
use super::{Res, Session};
use drift_edit::editor::Editor;

/// The undo step's name for a `blocks` call.
pub(super) fn label(a: &Value) -> &'static str {
    match a.get("op").and_then(Value::as_str) {
        Some("make") => "make block",
        Some("place") => "place block",
        Some("set_values") => "set block values",
        Some("reset_values") => "reset block values",
        Some("set_type") => "set block type",
        Some("save_type") => "save block type",
        Some("explode") => "explode block",
        Some("from_group") => "block from group",
        Some("save_file") => "save block to file",
        Some("insert_file") => "insert block from file",
        Some("fill") => "fill block",
        Some("update_link") => "update linked file",
        Some("unlink") => "unlink file",
        _ => "blocks",
    }
}

pub(super) fn blocks(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let op = args::str_(a, "op")?;
    // (A copy made while a block is edited in place becomes that block's curves, and a
    // block can't be made inside one.)
    if s.editor.block_edit.is_some() {
        return Err("a block is being edited in place in Drift: finish that first".into());
    }
    match op {
        "make" => make(s, a),
        "place" => place(s, a),
        "set_values" => set_values(s, a),
        "reset_values" => reset_values(s, a),
        "set_type" => set_type(s, a),
        "save_type" => save_type(s, a),
        "explode" => explode(s, a),
        "from_group" => from_group(s, a),
        "save_file" => super::files::save_block(s, a),
        "insert_file" => insert_file(s, a, image),
        "regions" => regions_of(s, a, image),
        "fill" => fill(s, a, image),
        "update_link" => update_link(s, a),
        "unlink" => unlink(s, a),
        other => Err(format!(
            "unknown op `{other}` (make, place, set_values, reset_values, set_type, save_type, explode, from_group, save_file, insert_file, regions, fill, update_link or unlink)"
        )),
    }
}

/// A block copy: its block, where it is and how it is placed.
pub(super) fn describe_copy(ed: &Editor, id: InstanceId) -> Value {
    let doc = &ed.doc;
    let Some(i) = doc.instance(id) else {
        return json!({ "id": id.to_string(), "missing": true });
    };
    let b = ed.instance_bounds(id);
    let bounds =
        (!b.is_empty()).then(|| json!([num(b.min.x), num(b.min.y), num(b.max.x), num(b.max.y)]));
    let mut copy = describe_placed(ed, id, i, bounds);
    // A parametric block's copy: what it is drawn with.
    if let Some(values) = copy_values(doc, i) {
        copy["values"] = values;
        let block = doc.block(i.block);
        if let Some(ty) = block.and_then(|b| Some(&b.sets.get(&b.type_of(i.set)?)?.name)) {
            copy["type"] = json!(ty);
        }
        if let Some(why) = block
            .and_then(|b| b.sets.get(&i.set))
            .and_then(|s| s.failed.as_ref())
        {
            copy["values_failed"] = json!(format!(
                "the block can't be drawn with these values since it or its type was last \
                 edited ({why}): the copy keeps the shape it had"
            ));
        }
    }
    copy
}

/// The variables of a parametric block as `copy` has them: each one's value as written, and
/// whether it is the copy's own (not its type's or, with no type, the block's). None for a
/// plain block.
fn copy_values(doc: &drift_core::Document, copy: &drift_core::Instance) -> Option<Value> {
    let block = doc.block(copy.block)?;
    let sketch = block.sketch.as_ref()?;
    let drawn_with = block.values_of(copy.set);
    let own = block.sets.get(&copy.set).filter(|s| !s.is_type());
    let values: serde_json::Map<String, Value> = sketch
        .variables()
        .map(|(id, v)| {
            let written = drawn_with.get(&id).unwrap_or(&v.expr);
            // (A plain yes/no value is true or false.)
            let value = match (v.kind, written.trim()) {
                (drift_core::Kind::YesNo, "1") => json!(true),
                (drift_core::Kind::YesNo, "0") => json!(false),
                _ => json!(written),
            };
            (
                v.name.clone(),
                json!({
                    "value": value,
                    "own": own.is_some_and(|s| s.values.contains_key(&id)),
                }),
            )
        })
        .collect();
    Some(Value::Object(values))
}

fn describe_placed(
    ed: &Editor,
    id: InstanceId,
    i: &drift_core::Instance,
    bounds: Option<Value>,
) -> Value {
    let doc = &ed.doc;
    json!({
        "id": id.to_string(),
        "block": i.block.to_string(),
        "name": doc.block(i.block).map(|b| b.name.clone()),
        "at": pt(i.at),
        "angle": num(i.angle),
        "scale": num(i.scale),
        "mirror": i.mirror,
        "layer": doc.layer(i.layer).map(|l| format!("{} ({})", i.layer, l.name)),
        "bounds": bounds,
    })
}

/// The block a new copy is of, and that copy.
fn made(ed: &mut Editor, copy: InstanceId) -> Res {
    let Some(i) = ed.doc.instance(copy).copied() else {
        return Err(ed
            .out
            .notice
            .take()
            .unwrap_or("the block could not be made".into()));
    };
    let block = ed.doc.block(i.block).ok_or("the block could not be made")?;
    let mut made = json!({
        "block": i.block.to_string(),
        "name": block.name,
        "curves": block.items.len(),
        "fills": block.fills.len(),
        "parametric": block.is_parametric(),
        "copy": describe_copy(ed, copy),
    });
    // What the block kept of how it was drawn: its copies can be given other values.
    if let Some(sketch) = &block.sketch {
        made["relations"] = json!(sketch.constraint_count());
        made["types"] = block_types(block);
        made["variables"] = Value::Object(
            sketch
                .variables()
                .map(|(_, v)| (v.name.clone(), json!(v.expr)))
                .collect(),
        );
    }
    Ok(made)
}

fn locked_layer(ed: &Editor, copy: InstanceId) -> bool {
    ed.doc
        .instance(copy)
        .and_then(|i| ed.doc.layer(i.layer))
        .is_some_and(|l| l.locked)
}

/// Make block: the curves `ids` become a block, and a copy of it takes their place.
fn make(s: &mut Session, a: &Value) -> Res {
    let ids = args::entities_at(&s.editor.doc, a, "ids")?;
    if ids.is_empty() {
        return Err("`ids` is empty".into());
    }
    if let Some(id) = ids.iter().find(|id| s.editor.is_locked(**id)) {
        return Err(format!("{id} is on a locked layer"));
    }
    let name = args::opt_str(a, "name")?.unwrap_or_default();
    let base = args::opt_vec2(a, "base")?;
    let ed = &mut s.editor;
    // Drift makes a block of what is picked.
    let picked = std::mem::replace(&mut ed.selection, ids.into_iter().collect());
    match ed.make_block_at(name, base) {
        Ok(copy) => made(ed, copy),
        Err(e) => {
            ed.selection = picked;
            Err(if e.starts_with("Select the geometry") {
                "`ids` has no curves to make a block of".into()
            } else {
                e
            })
        }
    }
}

/// Insert block from file…: a file's block put in the drawing, for `place` to place.
fn insert_file(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let raw = args::str_(a, "path")?;
    let linked = args::opt_bool(a, "link")?.unwrap_or(false);
    if linked && super::files::is_own_file(s, raw) {
        return Err("a drawing can't follow itself".into());
    }
    let simplify = args::opt_bool(a, "simplify")?.unwrap_or(false);
    if simplify && linked {
        return Err(
            "a block that follows a file is drawn as the file has it: `simplify` and `link` \
             don't go together"
                .into(),
        );
    }
    if !simplify && args::opt_bool(a, "flatten")?.unwrap_or(false) {
        return Err("`flatten` goes with `simplify`".into());
    }
    if !simplify && args::opt_bool(a, "outline")?.unwrap_or(false) {
        return Err("`outline` goes with `simplify`".into());
    }
    if !simplify && a.get("view").is_some_and(|v| !v.is_null()) {
        return Err("`view` goes with `simplify`".into());
    }
    if simplify && a.get("name").is_some_and(|n| !n.is_null()) {
        return Err("`simplify` mends the whole drawing as one block: leave out `name`".into());
    }
    let mut views = None;
    let (at, sum, file, mended, changed) =
        if simplify || a.get("unit").is_some_and(|u| !u.is_null()) {
            let m = super::files::read_blocks_mended(s, raw, a)?;
            views = m.views;
            (m.path, m.sum, m.file, m.report, m.changed)
        } else {
            let (at, sum, file) = super::files::read_blocks_at(s, raw)?;
            (at, sum, file, None, Vec::new())
        };
    let filling = [a.get("fill"), a.get("fills")]
        .into_iter()
        .flatten()
        .any(|v| !v.is_null());
    if filling && linked {
        return Err(
            "a block that follows a file is drawn as the file has it: it can't be filled here"
                .into(),
        );
    }
    // (Linked, a whole drawing is its plain shape.)
    let file = if linked { file.as_linked() } else { file };
    let path = super::files::shown(&at);
    let names: Vec<&str> = file.blocks.iter().map(|b| b.block.name.as_str()).collect();
    let block = match args::opt_str(a, "name")? {
        // (The whole drawing, named after its file, comes first: a block in it that has the
        // same name is the one asked for by name.)
        Some(name) => file
            .blocks
            .iter()
            .skip(usize::from(file.whole))
            .chain(&file.blocks)
            .find(|b| b.block.name == name)
            .ok_or_else(|| {
                format!(
                    "{path} has no block `{name}` (it has: {})",
                    names.join(", ")
                )
            })?,
        None => file.blocks.first().ok_or("the file has no blocks")?,
    };
    let whole = file.whole && std::ptr::eq(block, &file.blocks[0]);
    let which = file
        .blocks
        .iter()
        .position(|b| std::ptr::eq(b, block))
        .unwrap_or(0);
    let link = linked.then(|| super::files::link_to(s, &at, file.link_name(which), sum));
    let ed = &mut s.editor;
    let (id, set) = match link {
        Some(link) => ed.link_file_block(block, link)?,
        None => ed.insert_file_block(block)?,
    };
    let b = ed.doc.block(id).ok_or("the block could not be added")?;
    let mut v = json!({
        "block": id.to_string(),
        "name": b.name,
        "curves": b.items.len(),
        "fills": b.fills.len(),
        "parametric": b.is_parametric(),
        "from": path,
    });
    if let Some(sketch) = &b.sketch {
        v["types"] = block_types(b);
        v["variables"] = Value::Object(
            sketch
                .variables()
                .map(|(_, v)| (v.name.clone(), json!(v.expr)))
                .collect(),
        );
    }
    if let Some(t) = b.sets.get(&set).filter(|t| t.is_type()) {
        v["shown_type"] = json!(t.name);
    }
    if b.link.is_some() {
        v["follows"] = json!(path);
    }
    if !file.notes.is_empty() {
        v["notes"] = json!(file.notes);
    }
    if let Some(mended) = mended {
        v["simplified"] = mended;
    }
    if let Some(views) = views {
        v["views"] = views;
    }
    // Filled as asked, and its closed areas numbered, with a picture: of a block that was
    // mended or filled.
    if filling {
        fill_block(s, id, a)?;
    }
    if (simplify || filling) && plain(&s.editor, id).is_ok() {
        let show = args::opt_bool(a, "picture")?.unwrap_or(true);
        let (areas, fills) = describe_areas(s, id, changed, show.then_some(image));
        v["regions"] = areas;
        v["fills"] = json!(fills);
        if let Some(slivers) = sliver_note(s, id) {
            v["slivers"] = slivers;
        }
        if show {
            v["picture"] = json!(BLOCK_PICTURE);
        }
        if let Some(simplified) = v["simplified"].as_object_mut() {
            simplified.remove("picture");
        }
    }
    if whole {
        v["whole_drawing"] = json!(true);
        if !file.left_out.is_empty() {
            v["left_out"] = json!(file.left_out);
        }
        if names.len() > 1 {
            v["blocks_in_it"] = json!(names[1..]);
        }
    }
    Ok(v)
}

/// Update a block that follows a file from that file as it now is.
fn update_link(s: &mut Session, a: &Value) -> Res {
    let id = args::block(&s.editor.doc, a.get("block").ok_or("`block` is required")?)?;
    let b = s.editor.doc.block(id).ok_or("no such block")?;
    let old = b.link.clone().ok_or_else(|| {
        format!(
            "`{}` follows no file (insert_file with `link` makes one that does)",
            b.name
        )
    })?;
    let raw = super::files::linked_path(s, &old)?;
    let (at, sum, file) = super::files::read_blocks_at(s, &raw)?;
    let file = file.as_linked();
    let path = super::files::shown(&at);
    let link = super::files::link_to(s, &at, old.block.clone(), sum);
    let ed = &mut s.editor;
    let plan = ed
        .plan_link_update(id, &file, link)
        .map_err(|e| format!("{path}: {e}"))?;
    if !plan.redraws(&ed.doc) {
        return Ok(
            json!({ "block": id.to_string(), "updated": false, "from": path,
            "note": "the block is already as the file has it" }),
        );
    }
    if !plan.lost.is_empty() && !args::opt_bool(a, "force")?.unwrap_or(false) {
        return Err(format!(
            "updating from {path} loses: {}. Nothing was changed; pass `force`: true to \
             update all the same",
            plan.lost.join("; ")
        ));
    }
    let lost = plan.lost.clone();
    ed.update_linked_block(&plan)?;
    let mut v = json!({ "block": id.to_string(), "updated": true, "from": path,
        "copies": plan.copies });
    if !lost.is_empty() {
        v["lost"] = json!(lost);
    }
    Ok(v)
}

/// A block that follows a file follows none from now on.
fn unlink(s: &mut Session, a: &Value) -> Res {
    let id = args::block(&s.editor.doc, a.get("block").ok_or("`block` is required")?)?;
    let b = s.editor.doc.block(id).ok_or("no such block")?;
    let Some(link) = b.link.clone() else {
        return Err(format!("`{}` follows no file", b.name));
    };
    s.editor.set_block_link(id, None);
    Ok(json!({ "block": id.to_string(), "unlinked_from": link.path }))
}

/// The Block tool: a copy of `block` at `at`, turned, mirrored and scaled.
fn place(s: &mut Session, a: &Value) -> Res {
    let doc = &s.editor.doc;
    // A block of the drawing, or a piece of the built-in library.
    let entry = match args::opt_str(a, "library")? {
        Some(_) if a.get("block").is_some() => {
            return Err("give `block` or `library`, not both".into());
        }
        Some(name) => {
            let e = super::library::find(name, doc.units().length.is_metric())?;
            super::library::is_the_librarys(doc, e)?;
            Some(e)
        }
        None => None,
    };
    let block = match &entry {
        Some(_) => None,
        None => Some(args::block(
            doc,
            a.get("block").ok_or("`block` or `library` is required")?,
        )?),
    };
    let at = args::vec2_at(a, "at")?;
    let angle = args::opt_f64(a, "angle")?.unwrap_or(0.0);
    let mirror = args::opt_bool(a, "mirror")?.unwrap_or(false);
    let scale = args::opt_f64(a, "scale")?.unwrap_or(1.0);
    if scale <= 0.0 {
        return Err("`scale` must be positive".into());
    }
    let layer = args::opt_layer(doc, a, "layer")?;
    let before: BTreeSet<InstanceId> = doc.instances().map(|(id, _)| id).collect();
    let ed = &mut s.editor;
    match (block, entry) {
        (Some(block), _) => ed.place_instance(block, at, angle, mirror),
        (None, Some(entry)) => {
            ed.place_library(entry, at, angle, mirror);
        }
        (None, None) => {}
    }
    let Some(copy) = ed
        .doc
        .instances()
        .map(|(id, _)| id)
        .find(|id| !before.contains(id))
    else {
        return Err(ed
            .out
            .notice
            .take()
            .unwrap_or("the copy could not be placed".into()));
    };
    // Its size and layer, as the copy's Placement panel sets them.
    let mut placed = ed.doc.instance(copy).copied().ok_or("the copy is gone")?;
    placed.scale = scale;
    if let Some(l) = layer {
        placed.layer = l;
    }
    if ed.doc.instance(copy) != Some(&placed) {
        ed.doc.begin();
        ed.doc
            .set_instance(copy, placed)
            .map_err(|e| e.to_string())?;
        ed.commit("Edit block copy");
    }
    if a.get("type").is_some() {
        give_type(ed, [copy].into(), a)?;
    }
    if a.get("values").is_some() {
        give_values(ed, [copy].into(), a)?;
    }
    let mut v = json!({ "copy": describe_copy(ed, copy) });
    if let Some(e) = entry {
        v["library"] = json!(e.name);
    }
    let clashes: Vec<Value> = super::layout::clashes(ed, &[copy])
        .into_iter()
        .map(|(id, with)| {
            let text = with.text(|i| i.to_string(), |o| o.to_string());
            json!(format!("{id} {text}"))
        })
        .collect();
    if !clashes.is_empty() {
        v["warnings"] = json!(clashes);
    }
    Ok(v)
}

/// The copies `a.copies` names (of one block, none on a locked layer).
fn copies_at(s: &Session, a: &Value) -> Result<BTreeSet<InstanceId>, String> {
    let doc = &s.editor.doc;
    let copies: BTreeSet<InstanceId> = args::array(a, "copies")?
        .iter()
        .map(|v| args::instance(doc, v).map_err(|e| format!("`copies`: {e}")))
        .collect::<Result<_, _>>()?;
    if copies.is_empty() {
        return Err("`copies` is empty".into());
    }
    if let Some(id) = copies.iter().find(|id| locked_layer(&s.editor, **id)) {
        return Err(format!("{id} is on a locked layer"));
    }
    Ok(copies)
}

/// `a.values` ({variable name: value}) as `copies`' own values, as typing them into the
/// Inspector's Values sets them. A number is in millimetres for a length (times
/// `plain_lengths_mm`, which Drift script passes: its plain numbers are in the drawing's
/// unit), degrees for an angle; text is a Drift expression with units.
fn give_values(ed: &mut Editor, copies: BTreeSet<InstanceId>, a: &Value) -> Result<(), String> {
    const SHAPE: &str = "`values` is an object of the block's variables and their values, like \
                         {\"Width\": \"900 mm\"}";
    let values = a.get("values").and_then(Value::as_object).ok_or(SHAPE)?;
    if values.is_empty() {
        return Err(SHAPE.into());
    }
    let unit = args::opt_f64(a, "plain_lengths_mm")?.unwrap_or(1.0);
    // Drift sets the values of the copies that are picked.
    ed.selection.clear();
    ed.selected_instances = copies;
    if ed.picked_parametric_block().is_none() {
        return Err(
            "values need copies of one parametric block: a block made of curves with relations \
             or dimensions among them (`make` says whether a block is `parametric`)"
                .into(),
        );
    }
    for (name, value) in values {
        let known = ed.copy_values();
        let Some(var) = known.iter().find(|v| v.name == *name) else {
            let names: Vec<&str> = known.iter().map(|v| v.name.as_str()).collect();
            if names.is_empty() {
                return Err(
                    "the block has no variables: it keeps its relations, but none of its \
                     dimensions follows a variable (give one a variable, then make the block)"
                        .into(),
                );
            }
            return Err(format!(
                "the block has no variable `{name}` (it has: {})",
                names.join(", ")
            ));
        };
        let text = match value {
            Value::Number(n) => {
                let x = n.as_f64().filter(|x| x.is_finite()).ok_or(SHAPE)?;
                let x = if var.kind == drift_core::Kind::Length {
                    x * unit
                } else {
                    x
                };
                ed.doc.units().literal(var.kind, x)
            }
            Value::String(t) => t.clone(),
            // (A yes/no value: what the block shows or hides in the copy.)
            Value::Bool(yes) if var.kind == drift_core::Kind::YesNo => {
                if *yes { "yes" } else { "no" }.to_owned()
            }
            Value::Bool(_) => {
                return Err(format!(
                    "`{name}` is not a yes/no value: give a number or text, like \"900 mm\""
                ));
            }
            _ => return Err(format!("`{name}` is a number or text, like \"900 mm\"")),
        };
        let variable = var.variable;
        ed.set_copy_value(variable, &text)
            .map_err(|e| format!("{name} = {text}: {e}"))?;
    }
    Ok(())
}

/// `a.type` (a type's name, or null for none) as the type `copies` are of.
fn give_type(ed: &mut Editor, copies: BTreeSet<InstanceId>, a: &Value) -> Result<(), String> {
    ed.selection.clear();
    ed.selected_instances = copies;
    let block = ed
        .picked_parametric_block()
        .and_then(|b| ed.doc.block(b))
        .ok_or("a type is of a parametric block: these aren't copies of one")?;
    let ty = match a.get("type") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(block.type_named(name).ok_or_else(|| {
            let names: Vec<&str> = block.types().iter().map(|(_, t)| t.name.as_str()).collect();
            if names.is_empty() {
                format!("{} has no types (save_type makes one)", block.name)
            } else {
                format!(
                    "{} has no type `{name}` (it has: {})",
                    block.name,
                    names.join(", ")
                )
            }
        })?),
        Some(_) => return Err("`type` is a type's name, or null for none".into()),
    };
    ed.set_copy_type(ty).map_err(|e| e.to_string())
}

/// The copies become of a type of their block (without values of their own), or of none.
fn set_type(s: &mut Session, a: &Value) -> Res {
    let copies = copies_at(s, a)?;
    if a.get("type").is_none() {
        return Err("`type` is required: a type's name, or null for none".into());
    }
    let ed = &mut s.editor;
    give_type(ed, copies.clone(), a)?;
    let copies: Vec<Value> = copies.iter().map(|c| describe_copy(ed, *c)).collect();
    Ok(json!({ "copies": copies }))
}

/// The first copy's values become a type called `name`, which the copies are then of.
fn save_type(s: &mut Session, a: &Value) -> Res {
    let copies = copies_at(s, a)?;
    let name = args::str_(a, "name")?;
    let ed = &mut s.editor;
    ed.selection.clear();
    ed.selected_instances = copies.clone();
    ed.save_copy_as_type(name).map_err(|e| e.to_string())?;
    let types = ed
        .picked_parametric_block()
        .and_then(|b| ed.doc.block(b))
        .map(block_types);
    let copies: Vec<Value> = copies.iter().map(|c| describe_copy(ed, *c)).collect();
    Ok(json!({ "copies": copies, "types": types }))
}

/// A block's types, in order: each one's name and what it says each variable is.
fn block_types(block: &drift_core::Block) -> Value {
    let name_of = |v: &drift_core::VariableId| {
        block
            .sketch
            .as_ref()
            .and_then(|s| s.variable(*v))
            .map(|x| x.name.clone())
    };
    json!(
        block
            .types()
            .iter()
            .map(|(_, t)| {
                let values: serde_json::Map<String, Value> = t
                    .values
                    .iter()
                    .filter_map(|(v, e)| Some((name_of(v)?, json!(e))))
                    .collect();
                json!({ "name": t.name, "values": values })
            })
            .collect::<Vec<_>>()
    )
}

/// The Inspector's Values: copies of a parametric block drawn with values of their own.
fn set_values(s: &mut Session, a: &Value) -> Res {
    let copies = copies_at(s, a)?;
    if a.get("values").is_none() {
        return Err("`values` is required".into());
    }
    let ed = &mut s.editor;
    give_values(ed, copies.clone(), a)?;
    let copies: Vec<Value> = copies.iter().map(|c| describe_copy(ed, *c)).collect();
    Ok(json!({ "copies": copies }))
}

/// Reset values: the copies show their block as it is drawn again.
fn reset_values(s: &mut Session, a: &Value) -> Res {
    let copies = copies_at(s, a)?;
    let ed = &mut s.editor;
    ed.selection.clear();
    ed.selected_instances = copies.clone();
    if ed.picked_parametric_block().is_none() {
        return Err("`copies` are not copies of one parametric block".into());
    }
    ed.reset_copy_values();
    let copies: Vec<Value> = copies.iter().map(|c| describe_copy(ed, *c)).collect();
    Ok(json!({ "copies": copies }))
}

/// Explode (or Explode to group): copies become ordinary curves again.
fn explode(s: &mut Session, a: &Value) -> Res {
    let doc = &s.editor.doc;
    let copies: BTreeSet<InstanceId> = args::array(a, "copies")?
        .iter()
        .map(|v| args::instance(doc, v).map_err(|e| format!("`copies`: {e}")))
        .collect::<Result<_, _>>()?;
    if copies.is_empty() {
        return Err("`copies` is empty".into());
    }
    if let Some(id) = copies.iter().find(|id| locked_layer(&s.editor, **id)) {
        return Err(format!("{id} is on a locked layer"));
    }
    let to_group = args::opt_bool(a, "to_group")?.unwrap_or(false);
    let ed = &mut s.editor;
    // Drift explodes the copies that are picked.
    ed.selection.clear();
    ed.selected_instances = copies.clone();
    let ids =
        |ids: &BTreeSet<EntityId>| json!(ids.iter().map(|e| args::id(*e)).collect::<Vec<_>>());
    let result = if to_group {
        let groups = ed.explode_to_groups();
        if groups.len() != copies.len() {
            return Err("a copy could not be made a group".into());
        }
        let groups: Vec<Value> = groups
            .iter()
            .filter_map(|g| {
                let group = ed.doc.group(*g)?;
                Some(json!({ "id": g.to_string(), "name": group.name, "members": ids(&group.members) }))
            })
            .collect();
        json!({ "groups": groups, "created": ids(&ed.selection) })
    } else {
        ed.explode_selected();
        json!({ "created": ids(&ed.selection) })
    };
    if let Some(left) = copies.iter().find(|id| ed.doc.instance(**id).is_some()) {
        return Err(ed
            .out
            .notice
            .take()
            .unwrap_or(format!("{left} could not be exploded")));
    }
    Ok(result)
}

/// Make block from group: the group's curves (and fills) become a block named after it.
fn from_group(s: &mut Session, a: &Value) -> Res {
    let doc = &s.editor.doc;
    let group = args::group(doc, a.get("group").ok_or("`group` is required")?)?;
    if let Some(id) = doc
        .group(group)
        .and_then(|g| g.members.iter().find(|id| s.editor.is_locked(**id)))
    {
        return Err(format!("{id} is on a locked layer"));
    }
    let ed = &mut s.editor;
    let copy = ed.block_from_group(group)?;
    made(ed, copy)
}

/// What the picture of a block's areas shows.
const BLOCK_PICTURE: &str = "the block as a copy of it is drawn, fills and all, each closed area \
     with its number (`regions`) in red; where the block has fills the paper is tinted grey, so \
     that an area filled with paper shows white and one with no fill shows grey; where it was just mended, over an amber band where \
     curves changed, with an amber dot at each end of every curve that was there";

/// The block `id`, if its areas can be filled here: a plain block of the drawing's own.
fn plain(ed: &Editor, id: drift_core::BlockId) -> Result<&drift_core::Block, String> {
    let b = ed.doc.block(id).ok_or("no such block")?;
    if b.is_parametric() {
        return Err(format!(
            "`{}` is a parametric block: its fills are part of how it is drawn, and are \
             changed in Drift (Edit block)",
            b.name
        ));
    }
    if b.link.is_some() {
        return Err(format!(
            "`{}` follows a file: it is changed in its file, not here",
            b.name
        ));
    }
    Ok(b)
}

/// What a tool says of the slivers a block's curves close, where they close any.
fn sliver_note(s: &Session, id: drift_core::BlockId) -> Option<Value> {
    let block = s.editor.doc.block(id)?;
    let n = super::regions::slivers(&drift_core::BlockItem::outlines(&block.items, false));
    (n > 0).then(|| {
        json!({
            "count": n,
            "note": "strips far thinner than they are long, closed between two edges drawn nearly along each other: not numbered, listed or filled",
        })
    })
}

/// The closed areas of a block's curves, numbered.
fn areas_of(block: &drift_core::Block) -> Vec<super::regions::Numbered> {
    super::regions::numbered(&drift_core::BlockItem::outlines(&block.items, false))
}

/// What a fill is, in a tool's words.
fn fill_words(f: &drift_core::Fill) -> Value {
    match &f.kind {
        drift_core::FillKind::Paper => json!({ "kind": "paper" }),
        drift_core::FillKind::Solid => json!({
            "kind": "solid",
            "color": f.color.map(drift_core::Rgb::hex),
            "opacity": num(f.opacity),
        }),
        drift_core::FillKind::Hatch(h) => json!({
            "kind": "hatch",
            "pattern": h.pattern,
            "color": f.color.map(drift_core::Rgb::hex),
        }),
    }
}

/// The block's areas as a tool lists them (each with the fill it has), how many fills the
/// block has, and with `image` a picture of the block with the areas' numbers, over
/// `changed` (the curves a Simplify changed, as they were).
fn describe_areas(
    s: &mut Session,
    id: drift_core::BlockId,
    changed: Vec<drift_core::Shape>,
    image: Option<&mut Option<Vec<u8>>>,
) -> (Value, usize) {
    let Some(block) = s.editor.doc.block(id).cloned() else {
        return (json!([]), 0);
    };
    let units = s.editor.doc.units();
    let areas = areas_of(&block);
    let most = &areas[..areas.len().min(super::simplify::MOST_AREAS)];
    let fill_in = |a: &super::regions::Numbered| {
        let fills = block.fills.iter().rev();
        fills
            .filter(|f| !f.under)
            .find(|f| a.region.contains(f.seed))
    };
    // (Paper under another fill: that fill is opaque.)
    let backed = |a: &super::regions::Numbered| {
        let mut here = block
            .fills
            .iter()
            .filter(|f| !f.under && a.region.contains(f.seed));
        let first = here.next();
        first.is_some_and(|f| f.kind == drift_core::FillKind::Paper) && here.next().is_some()
    };
    let list = super::regions::listing(most, units, |a| {
        fill_in(a).map(|f| {
            let mut words = fill_words(f);
            if backed(a) {
                words["opaque"] = json!(true);
            }
            words
        })
    });
    if let Some(image) = image {
        // A drawing of one copy of the block, with the drawing's units and patterns.
        let mut doc = drift_core::Document::new();
        doc.set_units(units);
        let patterns = s.editor.doc.custom_patterns();
        if !patterns.is_empty() {
            doc.set_custom_patterns(patterns.to_owned());
        }
        let copy = doc.add_block(block.clone());
        let _ = doc.add_instance(drift_core::Instance::new(copy, drift_core::DVec2::ZERO));
        let mut shown = Editor::new(doc);
        std::mem::swap(&mut s.editor, &mut shown);
        let marks = super::regions::marks(most);
        // (On tinted paper where it has fills: a paper fill then shows, white.)
        s.tinted = !block.fills.is_empty();
        super::simplify::picture_with(s, changed, marks, None, image);
        s.tinted = false;
        std::mem::swap(&mut s.editor, &mut shown);
    }
    (list, block.fills.len())
}

/// The closed areas of a block, numbered, and a picture of them.
fn regions_of(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let id = args::block(&s.editor.doc, a.get("block").ok_or("`block` is required")?)?;
    let name = plain(&s.editor, id)?.name.clone();
    let show = args::opt_bool(a, "picture")?.unwrap_or(true);
    let (areas, fills) = describe_areas(s, id, Vec::new(), show.then_some(image));
    let mut v = json!({ "block": id.to_string(), "name": name, "regions": areas, "fills": fills });
    if let Some(slivers) = sliver_note(s, id) {
        v["slivers"] = slivers;
    }
    if show {
        v["picture"] = json!(BLOCK_PICTURE);
    }
    Ok(v)
}

/// Fill a block's closed areas: all of them (`fill`), or by number (`fills`).
fn fill(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let id = args::block(&s.editor.doc, a.get("block").ok_or("`block` is required")?)?;
    let name = plain(&s.editor, id)?.name.clone();
    let changed = fill_block(s, id, a)?;
    let show = args::opt_bool(a, "picture")?.unwrap_or(true);
    let (areas, fills) = describe_areas(s, id, Vec::new(), show.then_some(image));
    let mut v = json!({
        "block": id.to_string(), "name": name, "areas_changed": changed,
        "regions": areas, "fills": fills,
    });
    if let Some(slivers) = sliver_note(s, id) {
        v["slivers"] = slivers;
    }
    if show {
        v["picture"] = json!(BLOCK_PICTURE);
    }
    Ok(v)
}

/// What an area is to be filled with: a style, and whether paper goes under it (a hatch
/// that hides what the block is placed over); or nothing (its fill goes).
type Wanted = Option<(drift_edit::fills::FillStyle, bool)>;

/// One area's fill as `fills` gives it: "paper", "none", or what add_fill takes.
fn wanted(s: &mut Session, v: &Value) -> Result<Wanted, String> {
    const SHAPE: &str = "a fill is \"paper\", \"none\", or an object as add_fill takes \
                         ({\"kind\": \"hatch\", \"pattern\": \"ANSI31\"})";
    match v {
        Value::String(t) if t == "none" => Ok(None),
        Value::String(t) if t == "paper" => {
            let paper = super::edit::fill_style(s, &json!({ "kind": "paper" }))?;
            Ok(Some((paper, false)))
        }
        Value::Object(_) => {
            if let Some(extra) = v.as_object().and_then(|o| {
                let known = [
                    "kind", "pattern", "scale", "angle", "color", "opacity", "opaque",
                ];
                o.keys().find(|k| !known.contains(&k.as_str()))
            }) {
                return Err(format!("unknown fill setting `{extra}`: {SHAPE}"));
            }
            let style = super::edit::fill_style(s, v)?;
            // (Paper is opaque itself, and so is a solid fill at full opacity.)
            let opaque = args::opt_bool(v, "opaque")?.unwrap_or(false)
                && !matches!(style.kind, drift_core::FillKind::Paper);
            Ok(Some((style, opaque)))
        }
        _ => Err(SHAPE.into()),
    }
}

/// Fill the closed areas of block `id` as `a` says, as one undo step, and say how many
/// areas' fills changed.
///
/// `a.fill`: "silhouette" fills every area with paper, so that the block hides what it is
/// placed over; "none" takes every fill away. `a.fills`: {number: fill}, on top of that.
/// An area's twin across the block's mirror line gets the same, unless it is given its own
/// (or `a.twins` is false). An area that had a fill loses it for the new one.
fn fill_block(s: &mut Session, id: drift_core::BlockId, a: &Value) -> Result<usize, String> {
    let mut block = plain(&s.editor, id)?.clone();
    let areas = areas_of(&block);
    if areas.is_empty() {
        return Err(format!(
            "`{}` has no closed areas to fill (blocks insert_file with `simplify` closes a \
             faulty file's outlines)",
            block.name
        ));
    }
    let mut want: Vec<Option<Wanted>> = vec![None; areas.len()];
    match args::opt_str(a, "fill")? {
        None => {}
        Some("silhouette") => {
            let paper = wanted(s, &json!("paper"))?;
            want.iter_mut().for_each(|w| *w = Some(paper.clone()));
        }
        Some("none") => want.iter_mut().for_each(|w| *w = Some(None)),
        Some(other) => {
            return Err(format!(
                "`fill` is silhouette or none, not \"{other}\" (`fills` fills areas by number)"
            ));
        }
    }
    let twins = args::opt_bool(a, "twins")?.unwrap_or(true);
    let mut own: Vec<usize> = Vec::new();
    match a.get("fills") {
        None | Some(Value::Null) => {}
        Some(Value::Object(by_number)) => {
            for (n, v) in by_number {
                let k = n
                    .parse::<usize>()
                    .ok()
                    .filter(|k| (1..=areas.len()).contains(k))
                    .ok_or_else(|| {
                        format!(
                            "`fills`: the block has areas 1 to {}, not `{n}`",
                            areas.len()
                        )
                    })?;
                want[k - 1] = Some(wanted(s, v).map_err(|e| format!("`fills` {n}: {e}"))?);
                own.push(k);
            }
            if twins {
                for &k in &own {
                    if let Some(t) = areas[k - 1].twin.filter(|t| !own.contains(t)) {
                        want[t - 1] = want[k - 1].clone();
                    }
                }
            }
        }
        Some(_) => {
            return Err("`fills` is an object of area numbers and fills, like \
                        {\"1\": \"paper\", \"3\": {\"kind\": \"hatch\"}}"
                .into());
        }
    }
    if want.iter().all(Option::is_none) {
        return Err("give `fill` (silhouette or none) or `fills` (by area number)".into());
    }
    let layered = block.fill_layers.len() == block.fills.len();
    let mut changed = 0;
    for (area, want) in areas.iter().zip(want) {
        let Some(want) = want else { continue };
        // (The fill it had goes: an area has one.)
        let had: Vec<usize> = (0..block.fills.len())
            .filter(|i| !block.fills[*i].under && area.region.contains(block.fills[*i].seed))
            .collect();
        for i in had.iter().rev() {
            block.fills.remove(*i);
            if layered {
                block.fill_layers.remove(*i);
            }
        }
        if let Some((style, opaque)) = &want {
            // (Fills draw bottom first: the paper under a hatch goes in before it.)
            let new = |kind| drift_core::Fill::new(Vec::new(), area.at, kind);
            let paper = opaque.then(|| new(drift_core::FillKind::Paper));
            let mut fill = new(drift_core::FillKind::Solid);
            style.apply(&mut fill);
            for fill in paper.into_iter().chain([fill]) {
                block.fills.push(fill);
                if layered {
                    block.fill_layers.push(0);
                }
            }
        }
        changed += usize::from(want.is_some() || !had.is_empty());
    }
    let ed = &mut s.editor;
    ed.doc.begin();
    ed.doc.set_block(id, block);
    if !ed.commit("Fill block") {
        return Err(ed
            .out
            .notice
            .take()
            .unwrap_or("the block could not be filled".into()));
    }
    Ok(changed)
}
