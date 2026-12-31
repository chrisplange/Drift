//! Opening a `.drift` file never panics, hangs or blows the stack, whatever the file holds:
//! broken JSON, numbers that are huge, tiny or the wrong type, ids that point at nothing or at
//! the wrong kind of thing, duplicated and missing records, versions from the past and the
//! future. Each file either opens (and saves again) or fails with an error, quickly.
//!
//! In the style of `import_robustness.rs`: the corpus is the format fixtures plus a few
//! synthetic files; proptest mutates them, as text and as JSON (a value swapped for a hostile
//! one, a key dropped, a record repeated, one value put in another's place).

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use proptest::prelude::*;
use serde_json::{Value, json};

/// How long one file may take to open and save (debug builds are slow).
const TIME_BOX: Duration = Duration::from_secs(20);
/// The stack the app's main thread has on Windows (1 MB); debug builds get more.
const STACK: usize = if cfg!(debug_assertions) {
    16 << 20
} else {
    1 << 20
};

/// Run `f` on a thread with the app's stack, failing the test if it panics or overruns.
fn survives(what: &str, f: impl FnOnce() + Send + 'static) {
    if std::env::var_os("DRIFT_TRACE").is_some() {
        eprintln!("-- {what}");
    }
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            f();
            let _ = tx.send(());
        })
        .expect("thread starts");
    match rx.recv_timeout(TIME_BOX) {
        Ok(()) => {
            let _ = handle.join();
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = handle.join();
            panic!("{what}: opening panicked");
        }
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("{what}: took longer than {TIME_BOX:?}"),
    }
}

/// What the app does with a file it opens: read it, and (on save) write it and read it back.
fn open(text: &str) {
    if let Ok((doc, meta, _notes)) = drift_io::load_with_notes(text) {
        let saved = drift_io::save(&doc, &meta);
        let _ = drift_io::load(&saved);
    }
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Every format fixture (each version's migrations come along), oldest first.
fn fixtures() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(fixtures_dir())
        .expect("tests/fixtures exists")
        .filter_map(|e| {
            let path = e.ok()?.path();
            (path.extension()? == "drift").then(|| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read_to_string(&path).expect("fixture reads"))
            })
        })
        .collect();
    out.sort();
    assert!(out.len() > 5, "expected the format fixtures");
    out
}

/// A file at the current version holding `body` (its sections).
fn current(body: Value) -> String {
    let mut file = json!({
        "format": "drift",
        "version": drift_io::FORMAT_VERSION,
        "reader": drift_io::READER_VERSION,
        "meta": {"units": "mm"},
        "entities": [],
    });
    if let (Value::Object(file), Value::Object(body)) = (&mut file, body) {
        file.extend(body);
    }
    file.to_string()
}

fn synthetic() -> Vec<(&'static str, String)> {
    let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    let square = json!([
        {"type":"point","id":"e1","at":[0.0,0.0]},
        {"type":"point","id":"e2","at":[10.0,0.0]},
        {"type":"point","id":"e3","at":[10.0,10.0]},
        {"type":"line","id":"e4","a":"e1","b":"e2"},
        {"type":"line","id":"e5","a":"e2","b":"e3"},
        {"type":"line","id":"e6","a":"e3","b":"e1"},
    ]);
    vec![
        ("empty", String::new()),
        ("whitespace", " \n\t ".into()),
        ("null", "null".into()),
        ("array", "[]".into()),
        ("empty object", "{}".into()),
        ("not drift", r#"{"format":"dxf","version":1}"#.into()),
        (
            "deep nesting",
            format!(
                r#"{{"format":"drift","version":47,"entities":{}}}"#,
                deep(100_000)
            ),
        ),
        (
            "deep inside",
            format!(r#"{{"format":"drift","version":47,"meta":{}}}"#, deep(200)),
        ),
        (
            "version 0",
            r#"{"format":"drift","version":0,"entities":[]}"#.into(),
        ),
        (
            "version negative",
            r#"{"format":"drift","version":-1,"entities":[]}"#.into(),
        ),
        (
            "version float",
            r#"{"format":"drift","version":46.5,"entities":[]}"#.into(),
        ),
        (
            "version huge",
            r#"{"format":"drift","version":18446744073709551615,"entities":[]}"#.into(),
        ),
        (
            "from the future",
            r#"{"format":"drift","version":9999,"reader":9999,"entities":[]}"#.into(),
        ),
        (
            "future reader",
            r#"{"format":"drift","version":9999,"reader":1,"entities":[],"what":{"is":[1,2]}}"#
                .into(),
        ),
        (
            "sweeps of what isn't there",
            current(json!({"entities": square.clone(), "sweeps": [
                {"id":"S1","source":["e4","e5"],"side":"left","profile":"b9","set":3},
                {"id":"S2","source":["e1"],"side":"right","profile":"b9"},
                {"id":"S3","source":[],"side":"left","profile":"b9"},
                {"id":"S4","source":["e4"],"side":"left","profile":"b9",
                 "curves":{"0:e4.0":"e4"},"points":{"start:0:e4.0":"e1"}},
            ]})),
        ),
        (
            "a sweep along itself",
            current(json!({"entities": square.clone(),
            "blocks": [{"id":"b1","name":"P","items":[
                {"type":"line","a":[0.0,0.0],"b":[5.0,0.0]}]}],
            "sweeps": [
                {"id":"S1","source":["e4"],"side":"left","profile":"b1",
                 "curves":{"0:e4.0":"e4"}},
                {"id":"S2","source":["e5","e5","e4"],"side":"left","profile":"b1",
                 "lines":{"0":1e300,"65535":-1e300},"reveal":1e300},
            ]})),
        ),
        (
            "a sweep with bad names",
            current(json!({"entities": square.clone(), "sweeps": [
                {"id":"S1","source":["e4"],"side":"left","profile":"b1",
                 "curves":{"99999:e4.0":"e5"}}]})),
        ),
        ("header only", current(json!({}))),
        (
            "dangling and self refs",
            current(json!({"entities": [
                {"type":"point","id":"e1","at":[0.0,0.0]},
                {"type":"line","id":"e2","a":"e1","b":"e1"},
                {"type":"line","id":"e3","a":"e2","b":"e9"},
                {"type":"circle","id":"e4","center":"e4","radius":1.0},
                {"type":"arc","id":"e5","center":"e1","start":"e1","end":"e1"},
                {"type":"bezier","id":"e6","a":"e1","c1":"e1","c2":"e1","b":"e1"},
                {"type":"ellipse","id":"e7","center":"e1","major":"e1","minor":"e1"},
            ]})),
        ),
        (
            "duplicate ids",
            current(json!({"entities": [
                {"type":"point","id":"e1","at":[0.0,0.0]},
                {"type":"point","id":"e1","at":[1.0,0.0]},
                {"type":"line","id":"e1","a":"e1","b":"e1"},
            ]})),
        ),
        (
            "extreme numbers",
            current(json!({"entities": [
                {"type":"point","id":"e1","at":[1e308,-1e308]},
                {"type":"point","id":"e2","at":[5e-324,0.0]},
                {"type":"line","id":"e3","a":"e1","b":"e2"},
                {"type":"circle","id":"e4","center":"e2","radius":-1e308},
                {"type":"circle","id":"e5","center":"e2","radius":0.0},
            ]})),
        ),
        (
            "odd ids",
            current(json!({"entities": [
                {"type":"point","id":"e18446744073709551616","at":[0.0,0.0]},
                {"type":"point","id":"e-1","at":[0.0,0.0]},
                {"type":"point","id":"e","at":[0.0,0.0]},
                {"type":"point","id":"x7","at":[0.0,0.0]},
                {"type":"point","id":"e4294967295","at":[0.0,0.0]},
            ]})),
        ),
        (
            "bad constraints",
            current(json!({"entities": square, "constraints": [
                {"type":"distance","id":"c1","a":"e1","b":"e1","value":-5.0},
                {"type":"distance","id":"c2","a":"e1","b":"e2","value":1e308},
                {"type":"radius","id":"c3","curve":"e4","value":0.0},
                {"type":"horizontal","id":"c4","line":"e1"},
                {"type":"angle","id":"c5","a":"e4","b":"e4","value":1e308},
                {"type":"distance","id":"c6","a":"e1","b":"e2","value":1.0,"expr":"c6 * 2"},
                {"type":"fix","id":"c7","point":"e99","at":[0.0,0.0]},
            ]})),
        ),
        (
            "variables that loop",
            current(json!({
                "variables": [
                    {"id":"v1","name":"a","expr":"b + 1","kind":"length"},
                    {"id":"v2","name":"b","expr":"a * 2","kind":"length"},
                    {"id":"v3","name":"c","expr":"1e308 * 1e308","kind":"length"},
                    {"id":"v4","name":"d","expr":"((((((((((((((((((((1))))))))))))))))))))","kind":"length"},
                ],
                "entities": square,
                "constraints": [{"type":"distance","id":"c1","a":"e1","b":"e2","value":1.0,"expr":"a"}],
            })),
        ),
        (
            "bad fills",
            current(json!({"entities": square, "fills": [
                {"id":"f1","type":"hatch","boundary":["e4","e5","e6"],"seed":[5.0,2.0],"pattern":"ANSI31","scale":1e-300},
                {"id":"f2","type":"hatch","boundary":["e1"],"seed":[0.0,0.0],"pattern":"NO SUCH","scale":-1.0},
                {"id":"f3","type":"solid","boundary":[],"seed":[1e308,1e308]},
                {"id":"f4","type":"solid","boundary":["e4","e4","e4"],"path":"p9"},
            ]})),
        ),
        (
            "bad blocks",
            current(json!({
                "blocks": [
                    {"id":"b1","name":"B","items":[{"type":"arc","center":[0,0],"radius":-1,"start":1e308,"sweep":1e308}]},
                    {"id":"b1","name":"B","items":[]},
                ],
                "instances": [
                    {"id":"i1","block":"b9","at":[0,0]},
                    {"id":"i2","block":"b1","at":[1e308,0],"scale":0.0,"angle":1e308},
                    {"id":"i3","block":"i3","at":[0,0],"scale":-1e308},
                ],
            })),
        ),
        (
            "bad paths and groups",
            current(json!({
                "entities": square,
                "paths": [
                    {"id":"p1","curves":["e4","e4","e4"],"closed":true},
                    {"id":"p2","curves":["p2"]},
                    {"id":"p3","curves":[],"closed":true},
                ],
                "groups": [
                    {"id":"g1","name":"G","members":["e4","g1","e99"]},
                    {"id":"g2","name":"","members":[]},
                ],
            })),
        ),
        (
            "bad texts and fonts",
            current(json!({
                "texts": [
                    {"id":"t1","text":"A".repeat(100_000),"at":[0,0],"height":0.0},
                    {"id":"t2","text":"\u{0}\u{FFFF}\u{10FFFF}","at":[0,0],"height":1e308,"font":"nope"},
                    {"id":"t3","text":"x","at":[0,0],"height":-1,"wrap":0.0,"spacing":-1e308},
                ],
                "fonts": {"drawing":"Missing","embedded":[
                    {"family":"Bad","regular":{"data":"!!!!"}},
                    {"family":"Short","regular":{"data":"AAEAAAAKAIAAAwAgT1MvMg"}},
                ]},
            })),
        ),
        (
            "bad views and sheets",
            current(json!({
                "views": [{"id":"w1","name":"V","scale":0.0,"center":[0,0],"size":[-1,1e308]}],
                "sheets": [{"id":"s1","name":"S","paper":"Z9","viewports":[
                    {"view":"w9","at":[0,0],"id":"r1"},
                    {"view":"w1","at":[1e308,1e308],"id":"r1"},
                ]}],
            })),
        ),
    ]
}

#[test]
fn odd_or_broken_drift_files_open_or_fail_cleanly() {
    for (name, text) in fixtures() {
        survives(&name, move || open(&text));
    }
    for (name, text) in synthetic() {
        survives(name, move || open(&text));
    }
}

// ---------------------------------------------------------------------------------------------
// Mutations

/// Values swapped in for what a file holds.
fn hostile(n: u8) -> Value {
    match n % 22 {
        0 => json!(0),
        1 => json!(-1),
        2 => json!(1e308),
        3 => json!(-1e308),
        4 => json!(5e-324),
        5 => json!(4294967295u64),
        6 => json!(u64::MAX),
        7 => json!(i64::MIN),
        8 => json!(0.5),
        9 => json!(""),
        10 => json!("e1"),
        11 => json!("e99999999"),
        12 => json!("l0"),
        13 => json!("p1"),
        14 => Value::Null,
        15 => json!(true),
        16 => json!([]),
        17 => json!({}),
        18 => json!([1e308, -1e308]),
        19 => json!([0.0, 0.0]),
        20 => json!("w1.0"),
        _ => json!("\u{0}"),
    }
}

/// Every place in a JSON value, as pointers (`/entities/3/at`).
fn pointers(v: &Value, here: &str, out: &mut Vec<String>) {
    out.push(here.to_owned());
    match v {
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                pointers(item, &format!("{here}/{i}"), out);
            }
        }
        Value::Object(map) => {
            for (k, item) in map {
                let k = k.replace('~', "~0").replace('/', "~1");
                pointers(item, &format!("{here}/{k}"), out);
            }
        }
        _ => {}
    }
}

fn parent_of(pointer: &str) -> Option<(&str, &str)> {
    pointer.rsplit_once('/')
}

/// Edit the JSON of a file: each edit picks a place and swaps in a hostile value, drops it,
/// repeats it, or puts another place's value there.
fn mutate_json(text: &str, edits: &[(usize, u8, u8)]) -> String {
    let Ok(mut v) = serde_json::from_str::<Value>(text) else {
        return text.to_owned();
    };
    for &(at, kind, value) in edits {
        let mut all = Vec::new();
        pointers(&v, "", &mut all);
        let p = all[at % all.len()].clone();
        match kind % 4 {
            0 => {
                if let Some(slot) = v.pointer_mut(&p) {
                    *slot = hostile(value);
                }
            }
            1 => {
                // Drop it (a key or an array item), or repeat it in its array.
                let Some((parent, last)) = parent_of(&p) else {
                    continue;
                };
                let repeat = value % 2 == 0;
                match v.pointer_mut(parent) {
                    Some(Value::Object(map)) => {
                        let key = last.replace("~1", "/").replace("~0", "~");
                        map.remove(&key);
                    }
                    Some(Value::Array(items)) => {
                        if let Ok(i) = last.parse::<usize>()
                            && i < items.len()
                        {
                            if repeat {
                                let item = items[i].clone();
                                items.insert(i, item);
                            } else {
                                items.remove(i);
                            }
                        }
                    }
                    _ => {}
                }
            }
            2 => {
                // Another place's value here: a line's end naming a line, a number a list…
                let from = all[(at / 7 + usize::from(value)) % all.len()].clone();
                if from.starts_with(&p) {
                    continue;
                }
                if let Some(other) = v.pointer(&from).cloned()
                    && let Some(slot) = v.pointer_mut(&p)
                {
                    *slot = other;
                }
            }
            _ => {
                // Multiply an array (many records, many points).
                if let Some(Value::Array(items)) = v.pointer_mut(&p) {
                    let copy = items.clone();
                    for _ in 0..(value % 8) {
                        items.extend(copy.iter().cloned());
                    }
                }
            }
        }
    }
    v.to_string()
}

/// Characters that mean something in a `.drift` file, mutated in.
const TOKENS: &[&str] = &[
    "-",
    "e308",
    "0",
    "\n",
    "\"",
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    "e1",
    "null",
    "1e-320",
    "99999999999999999999",
];

fn mutate_text(text: &str, edits: &[(usize, u8, u8)]) -> String {
    let mut s = text.to_owned();
    for &(at, kind, value) in edits {
        let mut i = at % (s.len() + 1);
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        match kind % 3 {
            0 => s.insert_str(i, TOKENS[usize::from(value) % TOKENS.len()]),
            1 => {
                let mut end = (i + usize::from(value % 8) + 1).min(s.len());
                while !s.is_char_boundary(end) {
                    end += 1;
                }
                s.replace_range(i..end, "");
            }
            _ => {
                let mut end = (i + usize::from(value) + 1).min(s.len());
                while !s.is_char_boundary(end) {
                    end += 1;
                }
                let stretch = s[i..end].to_owned();
                s.insert_str(i, &stretch.repeat(usize::from(value % 3) + 1));
            }
        }
    }
    s
}

fn edits() -> impl Strategy<Value = Vec<(usize, u8, u8)>> {
    prop::collection::vec((any::<usize>(), any::<u8>(), any::<u8>()), 1..8)
}

fn corpus() -> Vec<(String, String)> {
    let mut all = fixtures();
    all.extend(synthetic().into_iter().map(|(n, t)| (n.to_owned(), t)));
    all
}

proptest! {
    // 48 cases each by default; `PROPTEST_CASES=5000` for a longer run.
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(48),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn mutated_drift_json_never_panics(which in 0usize..64, newest in any::<bool>(), edits in edits()) {
        let corpus = corpus();
        // Half the time the newest fixture: it holds the most kinds of record.
        let (name, text) = if newest {
            fixtures().pop().expect("a fixture")
        } else {
            corpus[which % corpus.len()].clone()
        };
        let text = mutate_json(&text, &edits);
        survives(&name, move || open(&text));
    }

    #[test]
    fn mutated_drift_text_never_panics(which in 0usize..64, edits in edits()) {
        let corpus = corpus();
        let (name, text) = &corpus[which % corpus.len()];
        let text = mutate_text(text, &edits);
        survives(name, move || open(&text));
    }
}

/// A wall's corner named with a character of more than one byte is refused, not a crash.
#[test]
fn a_wall_corner_with_a_stray_character_is_refused() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/v53.drift");
    let file = std::fs::read_to_string(path).unwrap();
    for bad in [
        "node:w3.0@é",
        "own:w3.0@é+",
        "pair:w3.0@é|w3.0@end<",
        "node:w3.0@",
    ] {
        let odd = file.replacen("own:w3.0@end<+", bad, 1);
        assert_ne!(odd, file);
        assert!(drift_io::load(&odd).is_err(), "{bad}");
    }
}

/// Heights and sills no wall or opening can have are refused, as a thickness is.
#[test]
fn heights_that_cannot_be_are_refused() {
    let text = include_str!("fixtures/v54.24.drift");
    assert!(drift_io::load(text).is_ok());
    let own = "\"height\":1100.0";
    let all = "\"wall_height\": {\"value\":2700.0";
    let sill = "\"sill\":{\"value\":37.5";
    for (was, now) in [
        (own, "\"height\":0.0"),
        (own, "\"height\":-1.0"),
        (own, "\"height\":\"high\""),
        (own, "\"height\":{\"value\":-5.0,\"expr\":\"W\"}"),
        (all, "\"wall_height\": {\"value\":0.0"),
        (all, "\"wall_height\": {\"value\":1e999"),
        (sill, "\"sill\":{\"value\":-0.5"),
        (sill, "\"sill\":{\"value\":1e999"),
    ] {
        assert_eq!(text.matches(was).count(), 1, "{was}");
        assert!(drift_io::load(&text.replace(was, now)).is_err(), "{now}");
    }
    // On the floor is a sill; an expression nothing can be made of is kept, as a thickness's.
    for (was, now) in [
        (sill, "\"sill\":{\"value\":0.0"),
        ("\"2400 + 300\"", "\"gone + 1\""),
    ] {
        assert!(drift_io::load(&text.replace(was, now)).is_ok(), "{now}");
    }
}
