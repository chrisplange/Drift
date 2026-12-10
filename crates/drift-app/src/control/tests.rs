//! The control channel driving the real app headlessly: a script on another thread sends
//! each command over TCP while the harness runs frames.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use drift_core::EntityKind;
use drift_edit::tools::ToolKind;
use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};

use crate::DriftApp;

/// The app at 1280 × 800 with the channel on (port picked by the system), and the token
/// file; `None` (the test skips) without a graphics adapter.
fn harness(name: &str) -> Option<(Harness<'static, DriftApp>, super::Started)> {
    if !crate::test_gpu::available() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("drift-control-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let started: Arc<Mutex<Option<super::Started>>> = Arc::default();
    let s = started.clone();
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(move |cc| {
            *s.lock().unwrap() = Some(super::start(&cc.egui_ctx, 0, &dir).expect("start"));
            DriftApp::new(cc)
        });
    h.run();
    let started = started.lock().unwrap().clone().expect("started");
    Some((h, started))
}

/// A script's connection.
struct Script {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    token: String,
    next: u64,
}

impl Script {
    fn connect(s: &super::Started) -> Self {
        let token = std::fs::read_to_string(&s.token_file).expect("token file");
        let writer = TcpStream::connect(("127.0.0.1", s.port)).expect("connect");
        Self {
            reader: BufReader::new(writer.try_clone().unwrap()),
            writer,
            token,
            next: 0,
        }
    }

    fn send_raw(&mut self, msg: &Value) -> Value {
        writeln!(self.writer, "{msg}").unwrap();
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// The answer's result, failing the test on an error.
    fn call(&mut self, method: &str, params: Value) -> Value {
        let answer = self.ask(method, params);
        assert_eq!(answer["ok"], true, "{method}: {answer}");
        answer["result"].clone()
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let msg =
            json!({ "id": self.next, "token": self.token, "method": method, "params": params });
        let answer = self.send_raw(&msg);
        assert_eq!(answer["id"], self.next);
        answer
    }

    /// The centre of the widget named `name`.
    fn centre_of(&mut self, name: &str) -> (f64, f64) {
        let found = self.call("ui.inspect", json!({ "name": name }));
        let r = &found["widgets"][0]["rect"];
        assert!(r.is_array(), "{name} not found: {found}");
        let f = |i: usize| r[i].as_f64().unwrap();
        (f(0) + f(2) / 2.0, f(1) + f(3) / 2.0)
    }
}

/// Run frames while `script` runs on another thread, and give back what it returned.
fn drive<T: Send + 'static>(
    h: &mut Harness<'static, DriftApp>,
    started: &super::Started,
    script: impl FnOnce(&mut Script) -> T + Send + 'static,
) -> T {
    let s = started.clone();
    let thread = std::thread::spawn(move || script(&mut Script::connect(&s)));
    for _ in 0..5000 {
        if thread.is_finished() {
            break;
        }
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let out = thread.join().expect("the script");
    h.run();
    out
}

fn lines(h: &Harness<'_, DriftApp>) -> usize {
    h.state()
        .drawing
        .editor
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .count()
}

#[test]
fn the_channel_listens_on_localhost_and_wants_the_token() {
    let Some((mut h, started)) = harness("token") else {
        return;
    };
    let token_file: PathBuf = started.token_file.clone();
    assert!(token_file.is_file(), "the token file is written");
    let (refused, wrong, unknown) = drive(&mut h, &started, |s| {
        let refused = s.send_raw(&json!({ "id": 7, "method": "ui.inspect" }));
        let wrong = s.send_raw(&json!({ "id": 8, "token": "nope", "method": "ui.inspect" }));
        let unknown = s.ask("ui.fly", json!({}));
        (refused, wrong, unknown)
    });
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["id"], 7);
    assert_eq!(wrong["ok"], false, "{wrong}");
    assert_eq!(unknown["ok"], false);
    assert!(
        unknown["error"]
            .as_str()
            .unwrap()
            .contains("unknown method")
    );
    // Only on the loopback interface.
    assert!(
        std::net::TcpStream::connect(("127.0.0.1", started.port)).is_ok(),
        "loopback answers"
    );
    // The token file goes once the window has closed.
    drop(h);
    super::stop(&started);
    assert!(!token_file.exists(), "the token file is removed on close");
}

#[test]
fn inspect_names_widgets_and_places_drawing_points() {
    let Some((mut h, started)) = harness("inspect") else {
        return;
    };
    let found = drive(&mut h, &started, |s| {
        s.call(
            "ui.inspect",
            json!({ "name": "Rectangle", "world": [[0.0, 0.0], [10.0, 5.0]] }),
        )
    });
    assert_eq!(found["pixels_per_point"], 1.0);
    assert_eq!(found["window"]["size"], json!([1280.0, 800.0]));
    let widgets = found["widgets"].as_array().unwrap();
    assert_eq!(widgets.len(), 1, "{found}");
    assert_eq!(widgets[0]["name"], "Rectangle");
    // Where the harness's own accessibility tree says it is.
    let rect = {
        use egui_kittest::kittest::Queryable as _;
        h.get_by_label("Rectangle").rect()
    };
    let r = &widgets[0]["rect"];
    assert!((r[0].as_f64().unwrap() - f64::from(rect.min.x)).abs() < 0.5);
    assert!((r[1].as_f64().unwrap() - f64::from(rect.min.y)).abs() < 0.5);
    // Drawing points: where the canvas puts them.
    let map = crate::overlay::ScreenMap {
        rect: h.state().drawing.view.canvas_rect,
        camera: h.state().drawing.view.camera,
    };
    let want = map.to_screen(drift_core::DVec2::new(10.0, 5.0));
    let got = &found["screen"][1];
    assert!((got[0].as_f64().unwrap() - f64::from(want.x)).abs() < 0.5);
    assert!((got[1].as_f64().unwrap() - f64::from(want.y)).abs() < 0.5);
    assert!(found["canvas"].is_array());
}

#[test]
fn pointer_clicks_a_tool_and_draws_on_the_canvas() {
    let Some((mut h, started)) = harness("pointer") else {
        return;
    };
    let before = lines(&h);
    drive(&mut h, &started, |s| {
        let (x, y) = s.centre_of("Rectangle");
        s.call("ui.pointer", json!({ "action": "click", "x": x, "y": y }));
        s.call(
            "ui.pointer",
            json!({ "action": "move", "world": [0.0, 0.0] }),
        );
        s.call(
            "ui.pointer",
            json!({ "action": "click", "world": [0.0, 0.0] }),
        );
        s.call(
            "ui.pointer",
            json!({ "action": "move", "world": [40.0, 25.0] }),
        );
        s.call(
            "ui.pointer",
            json!({ "action": "click", "world": [40.0, 25.0] }),
        );
    });
    assert_eq!(h.state().tool.kind(), ToolKind::Rectangle);
    assert_eq!(lines(&h), before + 4, "a rectangle was drawn");
}

#[test]
fn the_real_pointer_is_ignored_while_a_script_drives() {
    let Some((mut h, started)) = harness("driven") else {
        return;
    };
    drive(&mut h, &started, |s| {
        s.call(
            "ui.pointer",
            json!({ "action": "move", "x": 600.0, "y": 400.0 }),
        );
    });
    // A move from the window (the person's own mouse) changes nothing.
    h.event(egui::Event::PointerMoved(egui::pos2(100.0, 100.0)));
    h.run();
    let pointer = h.ctx.input(|i| i.pointer.latest_pos());
    assert_eq!(pointer, Some(egui::pos2(600.0, 400.0)));
    // Handed back, it counts again.
    drive(&mut h, &started, |s| {
        s.call("ui.pointer", json!({ "action": "release" }));
    });
    h.event(egui::Event::PointerMoved(egui::pos2(100.0, 100.0)));
    h.run();
    let pointer = h.ctx.input(|i| i.pointer.latest_pos());
    assert_eq!(pointer, Some(egui::pos2(100.0, 100.0)));
}

#[test]
fn keys_pick_tools_and_open_the_palette() {
    let Some((mut h, started)) = harness("keys") else {
        return;
    };
    let bad = drive(&mut h, &started, |s| {
        s.call("ui.key", json!({ "key": "R" }));
        s.ask("ui.key", json!({ "key": "NoSuchKey" }))
    });
    assert_eq!(h.state().tool.kind(), ToolKind::Rectangle);
    assert_eq!(bad["ok"], false);
    drive(&mut h, &started, |s| {
        s.call("ui.key", json!({ "key": "Escape" }));
        s.call("ui.key", json!({ "key": "K", "modifiers": ["ctrl"] }));
    });
    assert!(h.state().palette.is_some(), "Ctrl+K opens the palette");
}

#[test]
fn typed_text_goes_into_the_focused_field() {
    let Some((mut h, started)) = harness("type") else {
        return;
    };
    let field = drive(&mut h, &started, |s| {
        s.call("ui.key", json!({ "key": "K", "modifiers": ["ctrl"] }));
        // The field takes the focus on the palette's first frame.
        s.call("ui.inspect", json!({}));
        s.call("ui.type", json!({ "text": "REC" }));
        s.call("ui.inspect", json!({}))
    });
    assert_eq!(field["text_focused"], true);
    let typed = field["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w["value"] == "REC");
    let all: Vec<_> = field["widgets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["role"] == "TextInput")
        .collect();
    assert!(typed, "the palette's field holds the typed text: {all:?}");
}

#[test]
fn resize_sets_the_window_size_in_pixels() {
    let Some((mut h, started)) = harness("resize") else {
        return;
    };
    let bad = drive(&mut h, &started, |s| {
        s.call("ui.resize", json!({ "width": 1024, "height": 640 }));
        s.ask("ui.resize", json!({ "width": 0, "height": 640 }))
    });
    assert_eq!(bad["ok"], false);
    h.run();
    let size = drive(&mut h, &started, |s| s.call("ui.inspect", json!({})));
    assert_eq!(size["window"]["pixels"], json!([1024.0, 640.0]), "{size}");
}

#[test]
fn render_gives_a_png_of_the_window() {
    let Some((mut h, started)) = harness("render") else {
        return;
    };
    let still = drive(&mut h, &started, |s| s.call("ui.render", json!({})));
    assert_eq!(still["width"], 1280);
    assert_eq!(still["height"], 800);
    let png = crate::agent::link::base64_decode(still["png"].as_str().unwrap()).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    // The PNG's own header: width and height, big-endian, after the IHDR tag.
    let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let hgt = u32::from_be_bytes(png[20..24].try_into().unwrap());
    assert_eq!((w, hgt), (1280, 800));
}
