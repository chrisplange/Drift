//! Files and text from outside Drift never panic, hang or blow the stack once they reach the
//! editor: a `.drift` file opened into an editor, clipboard text pasted, a font file added to a
//! drawing (and text set in it), a `.pat` file of hatch patterns (and fills hatched with them).
//! Each either comes in or fails with an error, quickly.
//!
//! In the style of drift-io's `import_robustness.rs`: a synthetic corpus (plus the format
//! fixtures and the built-in fonts and patterns), mutated by proptest. drift-io's
//! `open_robustness.rs` covers reading `.drift` files on their own.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use drift_core::{DVec2, Document, TextFont};
use drift_draft::font::Face;
use drift_draft::{Placement, hatch, parse_pat, to_pat};
use drift_edit::editor::Editor;
use drift_geom::regions::Region;
use proptest::prelude::*;
use serde_json::{Value, json};

/// How long one input may take (debug builds are slow).
const TIME_BOX: Duration = Duration::from_secs(20);
/// The stack the app's main thread has on Windows (1 MB); debug builds get more.
const STACK: usize = if cfg!(debug_assertions) {
    16 << 20
} else {
    1 << 20
};
/// At most this many hatch segments, as the app draws them.
const HATCH_LIMIT: usize = 20_000;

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
            panic!("{what}: panicked");
        }
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("{what}: took longer than {TIME_BOX:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Mutators (as import_robustness.rs has them)

fn mutate(mut bytes: Vec<u8>, edits: &[(usize, u8, u8)]) -> Vec<u8> {
    for &(at, kind, value) in edits {
        if bytes.is_empty() {
            bytes.push(value);
            continue;
        }
        let i = at % bytes.len();
        match kind % 6 {
            0 => bytes[i] = value,
            1 => bytes[i] ^= 1 << (value % 8),
            2 => {
                bytes.remove(i);
            }
            3 => bytes.insert(i, value),
            4 => bytes.truncate(i),
            _ => {
                let end = (i + usize::from(value) + 1).min(bytes.len());
                let stretch = bytes[i..end].to_vec();
                for _ in 0..(value % 4 + 1) {
                    bytes.splice(i..i, stretch.iter().copied());
                }
            }
        }
    }
    bytes
}

fn mutate_text(text: &str, tokens: &[&str], edits: &[(usize, u8, u8)]) -> String {
    let mut s = text.to_owned();
    for &(at, kind, value) in edits {
        let mut i = at % (s.len() + 1);
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        match kind % 3 {
            0 => s.insert_str(i, tokens[usize::from(value) % tokens.len()]),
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

// ---------------------------------------------------------------------------------------------
// .drift files opened into an editor, and clipboard text pasted

fn fixtures() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../drift-io/tests/fixtures");
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir)
        .expect("drift-io's fixtures exist")
        .filter_map(|e| {
            let path = e.ok()?.path();
            (path.extension()? == "drift").then(|| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read_to_string(&path).expect("fixture reads"))
            })
        })
        .collect();
    out.sort();
    out
}

/// A copied piece of a sketch as the clipboard holds it: a small rectangle with relations.
fn fragment() -> String {
    let mut doc = Document::new();
    doc.begin();
    let c = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)]
        .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
    for n in 0..4 {
        doc.add_line(c[n], c[(n + 1) % 4]).expect("a line");
    }
    doc.commit("Copy");
    drift_io::save(&doc, &drift_io::Metadata::default())
}

fn sketch_corpus() -> Vec<(String, String)> {
    let mut all = fixtures();
    all.push(("fragment".into(), fragment()));
    // A wall run through a point far out (#573).
    if let Some((_, text)) = all.iter().find(|(n, _)| n == "v44.2.drift") {
        let mut v: Value = serde_json::from_str(text).expect("the fixture is JSON");
        if let Some(x) = v.pointer_mut("/entities/38/at/0") {
            *x = json!(1e308);
            all.push(("v44.2 with a wall far out".into(), v.to_string()));
        }
    }
    all.push((
        "fragment with odd values".into(),
        format!(
            r#"{{"format": "drift","version":{},"meta":{{"units":"mm"}},"entities":[
                {{"type":"point","id":"e1","at":[1e308,1e308]}},
                {{"type":"point","id":"e2","at":[-1e308,5e-324]}},
                {{"type":"line","id":"e3","a":"e1","b":"e2"}},
                {{"type":"circle","id":"e4","center":"e2","radius":1e308}}],
              "constraints":[{{"type":"distance","id":"c1","a":"e1","b":"e2","value":1e-300}}]}}"#,
            drift_io::FORMAT_VERSION
        ),
    ));
    all
}

/// Open a file as the app does: read it, make an editor of it (which brings its relations and
/// walls up to date), and save it again.
fn open_in_editor(text: &str) {
    if let Ok((doc, meta, _)) = drift_io::load_with_notes(text) {
        let editor = Editor::new(doc);
        let _ = drift_io::save(&editor.doc, &meta);
    }
}

/// Paste clipboard text into a drawing that already has something in it, at a point and where
/// it was copied from.
fn paste(text: &str) {
    let (doc, _) = drift_io::load(&fragment()).expect("the fragment reads");
    let mut editor = Editor::new(doc);
    let _ = editor.paste(text, Some(DVec2::new(5.0, 5.0)));
    let _ = editor.paste(text, None);
}

// The JSON mutator of drift-io's `open_robustness.rs`.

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

const JSON_TOKENS: &[&str] = &[
    "-", "e308", "0", "\"", "{", "}", "[", "]", ",", "e1", "null", "1e-320", "\"e2\"",
];

#[test]
fn odd_sketches_open_in_an_editor_and_paste_or_fail_cleanly() {
    for (name, text) in sketch_corpus() {
        let again = text.clone();
        survives(&format!("open {name}"), move || open_in_editor(&text));
        survives(&format!("paste {name}"), move || paste(&again));
    }
    for text in ["", "{", "null", "not a sketch", "{\"format\": \"drift\"}"] {
        survives(&format!("paste {text:?}"), move || paste(text));
    }
}

// ---------------------------------------------------------------------------------------------
// Fonts

/// Held while a font is registered by family name and text is set in it: the registry is
/// the process's, and the font tests here run in parallel, mostly with the built-in sans's
/// family name, so one would otherwise set text in another's font.
static FONT_REGISTRY: Mutex<()> = Mutex::new(());

/// A font file Drift is given: read it as a face, keep it in a drawing, and set text in it.
fn use_font(bytes: Vec<u8>) {
    let text = "Hello, wörld 0123 ÆŒ€ ﬁ\u{FFFD}";
    let face = Face::new(Arc::new(bytes.clone()), 0);
    if let Some(face) = &face {
        let _ = face.glyphs("Hello, wörld 0123 ÆŒ€ ﬁ");
        let _ = face.width("Hello", 3.5, 0.1);
        let _ = face.extent();
        // This face's own outlines, whatever is registered under its name.
        let _ = drift_draft::outline::contours_in(&face.data, 0, text, 3.5, DVec2::ZERO, 30.0, 0.1);
    }
    let _registry = FONT_REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let mut editor = Editor::default();
    if let Ok(family) = editor.add_font_file(bytes) {
        let font = TextFont::System(family);
        let _ = drift_draft::outline::text_contours(text, &font, 3.5, DVec2::ZERO, 30.0);
        let _ = drift_draft::outline::line_width(text, &font, 3.5);
        let _ = drift_draft::outline::paragraph_lines(text, &font, 3.5, Some(10.0));
        let _ = drift_io::save(&editor.doc, &drift_io::Metadata::default());
    }
}

fn font_corpus() -> Vec<(&'static str, Vec<u8>)> {
    let sans = drift_draft::outline::builtin_font(false).to_vec();
    let mono = drift_draft::outline::builtin_font(true).to_vec();
    // An sfnt header claiming many tables, and a collection claiming many faces.
    let mut many_tables = vec![0, 1, 0, 0, 0xff, 0xff, 0, 0, 0, 0, 0, 0];
    many_tables.extend(std::iter::repeat_n(0xffu8, 64));
    let mut collection = b"ttcf\0\x01\0\0\xff\xff\xff\xff".to_vec();
    collection.extend(std::iter::repeat_n(0u8, 64));
    vec![
        ("sans", sans.clone()),
        ("mono", mono),
        ("truncated", sans[..sans.len().min(2048)].to_vec()),
        ("empty", Vec::new()),
        ("OTTO only", b"OTTO".to_vec()),
        ("many tables", many_tables),
        ("collection", collection),
        ("text", b"not a font at all".to_vec()),
    ]
}

#[test]
fn odd_fonts_come_in_or_fail_cleanly() {
    for (name, bytes) in font_corpus() {
        survives(name, move || use_font(bytes));
    }
}

/// The built-in sans with six byte edits (found by `mutated_font_never_panics`): it loads,
/// but outlining one of its glyphs panicked inside read-fonts.
#[test]
fn a_damaged_glyph_does_not_panic_text_outlining() {
    let edits = [
        (1823046490283421517, 99, 0),
        (143604049210230448, 225, 0),
        (3079173110175982546, 255, 0),
        (10546608045420592336, 14, 0),
        (4630267321163896457, 10, 0),
        (15123628567582883, 140, 0),
    ];
    let bytes = mutate(drift_draft::outline::builtin_font(false).to_vec(), &edits);
    survives("damaged sans", move || use_font(bytes));
}

// ---------------------------------------------------------------------------------------------
// Hatch patterns (.pat)

/// A `.pat` file Drift is given: read it, write it back as the drawing keeps it and read that,
/// and hatch an area (with a hole) with each pattern, as drawn and at an odd scale and angle.
fn use_patterns(text: &str) {
    let Ok(patterns) = parse_pat(text) else {
        return;
    };
    let kept = to_pat(&patterns);
    let _ = parse_pat(&kept);
    let square = Region::rectangle(DVec2::ZERO, DVec2::new(1000.0, 600.0));
    let regions = drift_geom::regions::regions(&[
        drift_core::Shape::Circle {
            center: DVec2::new(500.0, 300.0),
            radius: 250.0,
        },
        drift_core::Shape::Circle {
            center: DVec2::new(500.0, 300.0),
            radius: 100.0,
        },
    ]);
    let placements = [
        Placement::default(),
        Placement {
            scale: 20.0,
            angle: 33.0,
            origin: DVec2::new(7.0, -3.0),
        },
    ];
    for pattern in &patterns {
        let _ = pattern.min_spacing();
        for placement in &placements {
            for region in std::iter::once(&square).chain(&regions) {
                let _ = hatch(region, pattern, placement, None, HATCH_LIMIT);
            }
        }
    }
}

fn pat_corpus() -> Vec<(String, String)> {
    let builtin = drift_draft::pattern::builtin();
    let mut all: Vec<(String, String)> = builtin
        .iter()
        .map(|p| (p.name.clone(), to_pat(std::slice::from_ref(p))))
        .collect();
    let synthetic = [
        ("empty", ""),
        ("header only", "*EMPTY, nothing\n"),
        ("no header", "0, 0,0, 0,1\n"),
        ("zero spacing", "*ZERO\n0, 0,0, 0,0\n45, 0,0, 0,0, 1,-1\n"),
        ("tiny spacing", "*TINY\n0, 0,0, 0,1e-300\n"),
        ("tiny dashes", "*DASH\n0, 0,0, 0,1, 1e-300,-1e-300\n"),
        ("zero dashes", "*DOTS\n0, 0,0, 0,1, 0,0,0,0\n"),
        (
            "huge",
            "*HUGE\n1e308, 1e308,-1e308, 1e308,1e308, 1e308,-1e308\n",
        ),
        ("nan", "*NAN\nnan, inf,-inf, NaN,inf, nan\n"),
        ("inch", ";%UNITS=INCH\n*IN\n0, 0,0, 0,0.0000001\n"),
        (
            "bad tile",
            "*T\n;%TYPE=MODEL\n;%TILE=0,0, 0,0\n;%CIRCLE=0,0, 1e308\n;%ARC=0,0, -1, 0,1e308\n",
        ),
        (
            "tiny tile",
            "*T\n;%TILE=1e-300,0, 0,1e-300\n;%LINE=0,0, 1,1\n",
        ),
        ("parallel tile", "*T\n;%TILE=1,0, 2,0\n;%CIRCLE=0,0, 0.4\n"),
        (
            "odd lines",
            "*ODD\n,,,,\n0\n0,0\n;%TILE=\n;%CIRCLE=\n;%ARC=1\n*\n*,\n",
        ),
    ];
    all.extend(synthetic.map(|(n, t)| (n.to_owned(), t.to_owned())));
    all
}

const PAT_TOKENS: &[&str] = &[
    "-",
    "e308",
    "e-300",
    "nan",
    "inf",
    "0",
    "\n",
    ",",
    "*",
    ";%TILE=",
    ";%CIRCLE=",
    ";%ARC=",
    ";%LINE=",
    ";%UNITS=INCH\n",
    ";%TYPE=MODEL\n",
    "0.0000001",
    "9999999",
];

#[test]
fn odd_pat_files_come_in_or_fail_cleanly() {
    for (name, text) in pat_corpus() {
        survives(&name, move || use_patterns(&text));
    }
}

proptest! {
    // 48 cases each by default; `PROPTEST_CASES=5000` for a longer run.
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(48),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn mutated_drift_file_opened_in_an_editor_never_panics(which in 0usize..64, json in any::<bool>(), edits in edits()) {
        let corpus = sketch_corpus();
        let (name, text) = &corpus[which % corpus.len()];
        let text = if json {
            mutate_json(text, &edits)
        } else {
            mutate_text(text, JSON_TOKENS, &edits)
        };
        survives(name, move || open_in_editor(&text));
    }

    #[test]
    fn mutated_clipboard_text_never_panics(which in 0usize..64, json in any::<bool>(), edits in edits()) {
        let corpus = sketch_corpus();
        let (name, text) = &corpus[which % corpus.len()];
        let text = if json {
            mutate_json(text, &edits)
        } else {
            mutate_text(text, JSON_TOKENS, &edits)
        };
        survives(name, move || paste(&text));
    }

    #[test]
    fn mutated_font_never_panics(which in 0usize..8, edits in edits()) {
        let corpus = font_corpus();
        let (name, bytes) = &corpus[which % corpus.len()];
        let bytes = mutate(bytes.clone(), &edits);
        survives(name, move || use_font(bytes));
    }

    #[test]
    fn mutated_pat_never_panics(which in 0usize..512, edits in edits()) {
        let corpus = pat_corpus();
        let (name, text) = &corpus[which % corpus.len()];
        let text = mutate_text(text, PAT_TOKENS, &edits);
        survives(name, move || use_patterns(&text));
    }
}

/// Curves reaching out to (or near) infinity: their closed areas are found and hatched (#576).
#[test]
fn far_out_curves_make_regions_and_hatch_or_fail_cleanly() {
    use drift_core::Shape;
    let d = DVec2::new;
    let line = |a, b| Shape::Line { a, b };
    let inf = d(f64::INFINITY, 0.0);
    let sets = vec![
        (
            "far triangle",
            vec![
                line(d(0.0, 0.0), d(1e308, 0.0)),
                line(d(1e308, 0.0), d(0.0, 1e308)),
                line(d(0.0, 1e308), d(0.0, 0.0)),
            ],
        ),
        (
            "far circle across a line",
            vec![
                Shape::Circle {
                    center: d(1e308, 0.0),
                    radius: 1e308,
                },
                line(d(-1e308, 0.0), d(1e308, 0.0)),
            ],
        ),
        (
            "to infinity",
            vec![
                line(d(0.0, 0.0), inf),
                line(d(0.0, 0.0), d(0.0, 1.0)),
                line(d(0.0, 1.0), inf),
            ],
        ),
    ];
    for (name, shapes) in sets {
        survives(name, move || {
            let patterns = drift_draft::pattern::builtin();
            for region in drift_geom::regions::regions(&shapes) {
                for pattern in patterns.iter().take(3) {
                    let _ = hatch(&region, pattern, &Placement::default(), None, HATCH_LIMIT);
                }
            }
        });
    }
}
