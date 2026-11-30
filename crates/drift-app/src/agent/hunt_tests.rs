//! The AI link never panics or hangs, whatever an assistant sends (#441): every tool in
//! [`tools`] is called with bad parameters (wrong types, missing and extra fields, huge, tiny
//! and non-finite numbers, ids of nothing or of the wrong kind, deep nesting, hostile scripts),
//! each call on a fresh small drawing, on its own thread, against a deadline. A panic hook
//! counts panics on those threads even where [`drift_platform::crash::catch`] contains them,
//! so a bug the session hides from the assistant still fails the hunt.
//!
//! The parameters come from each tool's own schema, so a new tool or field is hunted without
//! touching this file. They are made deterministically (no flakes); `DRIFT_HUNT_CAP` raises
//! the number of calls per tool for a longer run.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{Session, tools};

/// How long one call (with the drawing's set-up) may take; debug builds are slow.
const DEADLINE: Duration = Duration::from_secs(30);
/// The stack the app's main thread has on Windows (1 MB); debug builds get more.
const STACK: usize = if cfg!(debug_assertions) {
    16 << 20
} else {
    1 << 20
};
/// Calls per tool by default (spread evenly over all the parameters made for it).
const CAP: usize = 40;

thread_local! {
    /// On a hunting thread: where its panics are written.
    static PANICS: RefCell<Option<Arc<Mutex<Vec<String>>>>> = const { RefCell::new(None) };
}

/// Count the panics of hunting threads, then do what the hook before did.
fn install_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let counted = PANICS
                .try_with(|p| {
                    p.borrow().as_ref().map(|log| {
                        if let Ok(mut log) = log.lock() {
                            log.push(info.to_string());
                        }
                    })
                })
                .ok()
                .flatten()
                .is_some();
            if !counted {
                before(info);
            }
        }));
    });
}

/// A folder the file tools are kept inside.
fn root() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-hunt-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A small drawing with one of most things, for tools to act on: a fixed room sized by a variable
/// (points e…, lines, relations c…), a circle, an arc, text, a fill and a layer.
fn session() -> Session {
    let mut s = Session::new().with_root(root());
    let out = s.call(
        "run_script",
        &json!({ "script": "let W = 4 m\nlayer Walls color #333333\n\
            rect r W x 3000 at 0,0 fixed on Walls\n\
            circle c r 300 at 1000,1000\narc a centre 3000,1500 from 3500,1500 to 3000,2000\n\
            line l from 500,2500 to 2500,2500\ntext \"N\" at 0,4000 height 250\n\
            fill r #f0f0f0" }),
    );
    assert!(!out.is_error, "the hunt's drawing: {}", out.json);
    s
}

/// What went wrong with one call: its panics, or that it overran.
fn trouble(tool: &str, args: &Value) -> Option<String> {
    let (tool, args) = (tool.to_owned(), args.clone());
    let log = Arc::new(Mutex::new(Vec::new()));
    let thread_log = log.clone();
    let (tx, rx) = mpsc::channel();
    let shown = || {
        let mut text = args.to_string();
        if text.len() > 300 {
            let mut end = 300;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
            text.push('…');
        }
        format!("{tool} {text}")
    };
    let what = shown();
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let mut s = session();
            PANICS.with(|p| *p.borrow_mut() = Some(thread_log));
            let _ = s.call(&tool, &args);
            // What the call left must still be usable.
            let _ = s.call("analyze", &json!({}));
            let _ = s.call("undo", &json!({}));
            PANICS.with(|p| *p.borrow_mut() = None);
            let _ = tx.send(());
        })
        .expect("thread starts");
    let outcome = rx.recv_timeout(DEADLINE);
    let panics = log.lock().map(|l| l.clone()).unwrap_or_default();
    match outcome {
        Ok(()) if panics.is_empty() => None,
        Ok(()) => Some(format!("{what}: panicked: {}", panics.join(" | "))),
        Err(mpsc::RecvTimeoutError::Disconnected) => Some(format!(
            "{what}: panicked outside the session's guard: {}",
            panics.join(" | ")
        )),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            Some(format!("{what}: took longer than {DEADLINE:?}"))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Bad parameters, from the schemas

/// Values put where any field goes.
fn hostile() -> Vec<Value> {
    let mut deep = json!(1);
    for _ in 0..64 {
        deep = json!([deep]);
    }
    vec![
        Value::Null,
        json!(true),
        json!(-1),
        json!(0),
        json!(0.5),
        json!(1e308),
        json!(-1e308),
        json!(5e-324),
        json!(u64::MAX),
        json!(i64::MIN),
        json!(""),
        json!("e1"),
        json!("e5"),
        json!("c1"),
        json!("l1"),
        json!("t1"),
        json!("f1"),
        json!("e999999"),
        json!("nan"),
        json!("1/0"),
        json!("-1e999 m"),
        json!("x".repeat(5000)),
        json!([]),
        json!([null]),
        json!([1e308, -1e308, 1e308, -1e308]),
        json!(["e1", "e1"]),
        json!({}),
        json!({ "type": "nope" }),
        deep,
    ]
}

/// Scripts an assistant might send: some that work, some that ask for a lot, some broken.
fn scripts() -> Vec<Value> {
    let good = [
        "rect a about 100 x 50 at 0,0\nrect b about 100 x 50 at 100,0",
        "let W = 3.6 m\nroom bed W x 1.25*W at 0,0 walls 200 fixed\ndoor d1 900 in bed.south centred",
        "wall w from 100,0 to 1100,0 thick 200 centre",
        "grid cols A..E every 6 m length 30 m at 0,0",
        "circle c r 225 at 0,0\narray ring of c 8 around 0,0",
        "line a from 0,0 to 30,0\nline b from 0,10 to 30,10\nparallel a b\ndim a to b = 12",
        "rect r 100 x 50 at 0,0\nblock chair of r\nplace c1 chair at 2 m,0 angle 90 mirror scale 0.5\nexplode c1",
        "rect r 100 x 50 at 0,0\nhatch r ANSI31 scale 0.0000001\nfill r #f0f0f0 opacity 9",
    ];
    let bad = [
        "array a of e5 99999999 by 1,1",
        "array ring of e5 99999999 around 0,0",
        "grid cols A..ZZZZZZ every 1 mm length 1e300 m",
        "grid rows 1..99999999 every 1 mm length 1 m",
        "let W = W + 1\nrect r W x W at 0,0",
        "let A = 1e308 m\nlet B = A * A\nrect r B x B at 0,0",
        "rect r 0 x 0 at 0,0\ndim r.south = -5",
        "room bed 1e308 x 1e308 at 0,0 walls 1e308",
        "wall w from 0,0 to 0,0 thick 0",
        "door d1 99999 in e5 offset -1e308 from e1",
        "text \"\" at 0,0 height 0 angle 1e308",
        "polyline p (0,0) (0,0) (0,0) closed",
        "explode e999\nuse e999 as x\nblock b of x",
        "trim e5 inside e5",
        "((((((((((((((((((((((((((((((((((((((((",
        "let \\\n\\\n\\",
        "\u{0}\u{FFFF}",
    ];
    let mut all: Vec<Value> = good.iter().chain(&bad).map(|s| json!(s)).collect();
    // Each good script cut short and with a line repeated.
    for s in good {
        let mut end = s.len() / 2;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        all.push(json!(&s[..end]));
        all.push(json!(format!("{s}\n{s}")));
    }
    all
}

fn types(schema: &Value) -> Vec<&str> {
    match schema.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// A plausible value for `schema`: its first choice, required fields only.
fn sample(schema: &Value) -> Value {
    if let Some(Value::Array(choices)) = schema.get("enum") {
        return choices.first().cloned().unwrap_or(Value::Null);
    }
    if let Some(Value::Array(any)) = schema.get("anyOf").or_else(|| schema.get("oneOf")) {
        return any.first().map(sample).unwrap_or(Value::Null);
    }
    match types(schema).first().copied() {
        Some("object") => {
            let mut map = Map::new();
            let props = schema.get("properties").and_then(Value::as_object);
            for name in required(schema) {
                let field = props.and_then(|p| p.get(name)).unwrap_or(&Value::Null);
                map.insert(name.to_owned(), sample(field));
            }
            Value::Object(map)
        }
        Some("array") => {
            let item = schema.get("items").map(sample).unwrap_or(json!(1));
            let n = schema
                .get("minItems")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1);
            Value::Array(vec![item; n as usize])
        }
        Some("string") => json!("e1"),
        Some("integer") => json!(3),
        Some("boolean") => json!(true),
        _ => json!(10),
    }
}

fn required(schema: &Value) -> Vec<&str> {
    schema
        .get("required")
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Other values for a field named `name` with `schema`, around a good one (`base`).
fn variants(name: &str, schema: &Value, base: &Value, depth: usize) -> Vec<Value> {
    let mut out = if name == "script" {
        scripts()
    } else {
        hostile()
    };
    if name == "tool" {
        out.extend(tools().iter().map(|t| json!(t.name)));
    }
    if let Some(Value::Array(choices)) = schema.get("enum") {
        out.extend(choices.iter().cloned());
    }
    if depth > 3 {
        return out;
    }
    if let Some(Value::Array(any)) = schema.get("anyOf").or_else(|| schema.get("oneOf")) {
        out.extend(any.iter().map(sample));
    }
    match types(schema).first().copied() {
        Some("object") => out.extend(object_variants(schema, base, depth + 1)),
        Some("array") => {
            let items = schema.get("items").cloned().unwrap_or(Value::Null);
            let item = base
                .as_array()
                .and_then(|a| a.first().cloned())
                .unwrap_or_else(|| sample(&items));
            // Many of a good item, and one bad item among good ones.
            out.push(Value::Array(vec![item.clone(); 200]));
            for v in variants("", &items, &item, depth + 1) {
                out.push(json!([item.clone(), v]));
            }
        }
        _ => {}
    }
    out
}

/// An object with one field changed, dropped or added at a time. A field whose values pick a
/// kind (an item's `type`) is tried with each kind, with every field present.
fn object_variants(schema: &Value, base: &Value, depth: usize) -> Vec<Value> {
    let Some(props) = schema.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };
    let base = base.as_object().cloned().unwrap_or_default();
    let mut bases = vec![base.clone()];
    for (name, field) in props {
        if let Some(Value::Array(kinds)) = field.get("enum") {
            if name == "type" || name == "kind" || name == "action" {
                for kind in kinds {
                    let mut full = base.clone();
                    for (other, f) in props {
                        full.entry(other.clone()).or_insert_with(|| sample(f));
                    }
                    full.insert(name.clone(), kind.clone());
                    bases.push(full);
                }
            }
        }
    }
    let mut out = Vec::new();
    for base in &bases {
        out.push(Value::Object(base.clone()));
        for (name, field) in props {
            let good = base.get(name).cloned().unwrap_or_else(|| sample(field));
            for v in variants(name, field, &good, depth) {
                let mut changed = base.clone();
                changed.insert(name.clone(), v);
                out.push(Value::Object(changed));
            }
            let mut dropped = base.clone();
            if dropped.remove(name).is_some() {
                out.push(Value::Object(dropped));
            }
        }
        let mut extra = base.clone();
        extra.insert("unknown_field".into(), json!(1e308));
        out.push(Value::Object(extra));
    }
    out
}

/// The calls made on `tool`: arguments that aren't objects, an empty object, and its schema's
/// variants, spread evenly down to `cap` calls.
fn calls(schema: &Value, cap: usize) -> Vec<Value> {
    let mut all = vec![Value::Null, json!([1]), json!("x"), json!(5), json!({})];
    let base = sample(schema);
    let mut made = object_variants(schema, &base, 0);
    made.insert(0, base);
    let cap = cap.saturating_sub(all.len()).max(1);
    if made.len() > cap {
        let step = made.len() as f64 / cap as f64;
        made = (0..cap)
            .map(|i| made[(i as f64 * step) as usize].clone())
            .collect();
    }
    all.extend(made);
    all
}

fn cap() -> usize {
    std::env::var("DRIFT_HUNT_CAP")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(CAP)
}

#[test]
fn an_injected_panic_is_counted() {
    install_hook();
    let found = trouble("__panic", &json!({}));
    let found = found.expect("the injected panic is counted");
    assert!(found.contains("a tool's bug (injected)"), "{found}");
    // And a call that only fails is not.
    assert_eq!(trouble("no_such_tool", &json!({})), None);
}

#[test]
fn every_tool_survives_bad_parameters() {
    install_hook();
    let cap = cap();
    let mut found = Vec::new();
    let mut made = 0;
    for tool in tools() {
        for args in calls(&tool.schema, cap) {
            made += 1;
            if let Some(t) = trouble(tool.name, &args) {
                found.push(t);
            }
        }
    }
    let _ = std::fs::remove_dir_all(root());
    assert!(made >= tools().len() * 5, "only {made} calls were made");
    assert!(
        found.is_empty(),
        "{} of {made} calls panicked or hung:\n{}",
        found.len(),
        found.join("\n")
    );
}
