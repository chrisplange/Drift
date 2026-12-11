//! The UI control channel: a script works Drift's interface the way a person would, for demo
//! recordings and screenshots made again with one command.
//!
//! It is off unless Drift starts with `--control PORT`. Drift then listens on
//! `127.0.0.1:PORT` (never another interface) and writes a random token to
//! `<data folder>/control/<PORT>.token`, readable only by the user (`DRIFT_CONTROL_DIR`
//! moves the folder). Every request carries the token, so only programs that can read the
//! user's files can drive the window.
//!
//! This is not the AI link ([`crate::agent::link`]): that edits drawings, this drives the
//! interface. Pointer, keys and text go into egui's own input for the next frames, as if they
//! came from the window, never through the operating system: the real pointer never moves
//! and nothing can land in another program. Once a script has moved the pointer, the real
//! pointer's own moves over the window are ignored (so a hand on the mouse can't spoil a
//! take) until `ui.pointer` `release`.
//!
//! One JSON object per line each way (a connection may send many):
//!
//! `{"id": 1, "token": "...", "method": "ui.pointer", "params": {"action": "click", "x": 40, "y": 300}}`
//! → `{"id": 1, "ok": true, "result": {...}}` or `{"id": 1, "ok": false, "error": "..."}`.
//!
//! Positions and sizes are in egui points (window pixels divided by `pixels_per_point`,
//! which `ui.inspect` gives), from the window's top-left, unless a command says pixels.
//!
//! - `ui.resize` `{width, height, x?, y?, on_top?}`: the window's inner size in pixels (and
//!   its outer position on screen in pixels), brought to the front; `on_top` keeps it above
//!   other windows (false lets go), so a screen recording sees it uncovered. Answers at once;
//!   `ui.inspect` shows when it has applied.
//! - `ui.inspect` `{name?, contains?, value?, world?}`: the window (size, and its place on
//!   screen in points of `native_pixels_per_point`), `pixels_per_point`, the canvas's
//!   rectangle, the pointer, and the widgets in the accessibility tree: those named `name`
//!   exactly, else those whose names contain `contains`, else all of them (fields too, which
//!   may have no name), each `{name, role, value, rect: [x, y, w, h]}`; `value` keeps only
//!   those whose value (a field's text) is exactly that. `world` (a list of `[x, y]` drawing
//!   points in mm) adds where each is on screen.
//! - `ui.pointer` `{action, x, y | world, button?, dx?, dy?}`: `move`, `down`, `up`, `click`
//!   (move, press, release, one frame each), `double` (two clicks), `scroll` (by `dx`, `dy`
//!   points), or `release` (hand the window back to the real pointer). `button` is
//!   `primary` (default), `secondary` or `middle`; `world` is a drawing point in mm.
//! - `ui.key` `{key, modifiers?, action?}`: a key by egui's name (`Enter`, `Escape`, `A`,
//!   `F2`, ...), pressed and released (`press`, the default), or held `down` and let `up`.
//!   `modifiers` is a list of `ctrl`, `shift`, `alt`, `command` (the shortcut key: Cmd on
//!   the Mac, Ctrl elsewhere); an empty `key` with `action` `down`/`up` holds or lets go
//!   of just the modifiers.
//! - `ui.type` `{text}`: text typed, as one text event.
//! - `ui.render` `{}`: a still of the window as `{png: <base64>, width, height}` (pixels).
//!
//! A command that sends input answers once the frame that took its last event has run.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use eframe::egui::{
    self, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, pos2, vec2,
};
use serde_json::{Value, json};

use crate::overlay::ScreenMap;

/// How long a connection waits for Drift to answer a request.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

/// Where the token file goes: `DRIFT_CONTROL_DIR` if set, else `control` in Drift's data
/// folder.
pub fn control_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DRIFT_CONTROL_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(drift_platform::crash::data_dir()?.join("control"))
}

/// What [`start`] opened.
#[derive(Clone, Debug)]
pub struct Started {
    /// The port it listens on (the one asked for, or the system's pick for 0).
    pub port: u16,
    /// The token file.
    pub token_file: PathBuf,
}

/// Turn the control channel on for this window: listen on `127.0.0.1:port` (0 lets the
/// system pick) and write the token file in `dir`. It stays on until the program ends, which
/// removes the token file with [`stop`].
pub fn start(ctx: &egui::Context, port: u16, dir: &Path) -> std::io::Result<Started> {
    std::fs::create_dir_all(dir)?;
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let port = listener.local_addr()?.port();
    let token = crate::agent::link::random_token();
    let token_file = dir.join(format!("{port}.token"));
    crate::agent::link::write_private(&token_file, &token)?;
    let (send, requests) = mpsc::channel::<Request>();
    listener.set_nonblocking(true)?;
    {
        let (ctx, token) = (ctx.clone(), token.clone());
        std::thread::Builder::new()
            .name("drift-control".into())
            .spawn(move || {
                // Until the program ends (the threads keep the window's context).
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let (send, ctx, token) = (send.clone(), ctx.clone(), token.clone());
                            let _ = std::thread::Builder::new()
                                .name("drift-control-client".into())
                                .spawn(move || serve(stream, &token, &send, &ctx));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })?;
    }
    ctx.add_plugin(ControlPlugin {
        requests: Mutex::new(requests),
        ..ControlPlugin::idle()
    });
    log::info!("UI control channel on 127.0.0.1:{port}");
    Ok(Started { port, token_file })
}

/// After the window has closed: remove the token file (nothing listens on its port now).
pub fn stop(started: &Started) {
    let _ = std::fs::remove_file(&started.token_file);
}

/// Tell the control channel where the canvas is and how it maps the drawing, for `world`
/// positions. Called once a frame; does nothing unless the channel is on.
pub(crate) fn publish_canvas(ctx: &egui::Context, map: ScreenMap) {
    if is_on(ctx) {
        ctx.data_mut(|d| d.insert_temp(canvas_id(), map));
    }
}

/// The control channel is on in this window (it doesn't check for updates: a notice would
/// spoil a take).
pub(crate) fn is_on(ctx: &egui::Context) -> bool {
    ctx.plugin_opt::<ControlPlugin>().is_some()
}

fn canvas_id() -> egui::Id {
    egui::Id::new("drift-control-canvas")
}

/// One request from a script, waiting for the window.
struct Request {
    method: String,
    params: Value,
    reply: mpsc::Sender<Result<Value, String>>,
}

type Reply = mpsc::Sender<Result<Value, String>>;

/// One script connection: requests until it goes.
fn serve(stream: TcpStream, token: &str, requests: &mpsc::Sender<Request>, ctx: &egui::Context) {
    let _ = stream.set_nonblocking(false);
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let answer =
                    json!({ "id": null, "ok": false, "error": format!("bad request: {e}") });
                if writeln!(writer, "{answer}").is_err() {
                    break;
                }
                continue;
            }
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let given = req["token"].as_str().unwrap_or_default();
        let answer = if !same_token(given, token) {
            Err("refused: wrong or missing token".to_owned())
        } else {
            let (reply, answer) = mpsc::channel();
            let request = Request {
                method: req["method"].as_str().unwrap_or_default().to_owned(),
                params: req.get("params").cloned().unwrap_or(json!({})),
                reply,
            };
            if requests.send(request).is_err() {
                break;
            }
            ctx.request_repaint();
            answer
                .recv_timeout(ANSWER_TIMEOUT)
                .unwrap_or_else(|_| Err("Drift didn't answer in time".to_owned()))
        };
        let out = match answer {
            Ok(result) => json!({ "id": id, "ok": true, "result": result }),
            Err(error) => json!({ "id": id, "ok": false, "error": error }),
        };
        if writeln!(writer, "{out}").is_err() {
            break;
        }
    }
}

/// Compared in full whatever the first difference, so timing doesn't tell.
fn same_token(given: &str, token: &str) -> bool {
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |d, (a, b)| d | (a ^ b))
            == 0
}

/// Input for one frame, and who to answer once that frame has run.
#[derive(Default)]
struct Step {
    events: Vec<Event>,
    /// Modifiers held from this frame on.
    modifiers: Option<Modifiers>,
    reply: Option<(Reply, Value)>,
}

/// Marks this channel's screenshot requests.
struct Shot(u64);

/// The window's side: an egui plugin, so it sees every frame's input before the app does
/// and the accessibility tree after it.
pub(crate) struct ControlPlugin {
    requests: Mutex<mpsc::Receiver<Request>>,
    /// Input queued for the coming frames, one step a frame.
    steps: VecDeque<Step>,
    /// Answered once this frame has run.
    after_frame: Vec<(Reply, Value)>,
    /// `ui.inspect` requests, answered from this frame's accessibility tree.
    inspect: Vec<(Reply, Value)>,
    /// Viewport commands to send this frame (resizes, screenshots).
    commands: Vec<egui::ViewportCommand>,
    /// Screenshots asked for and not back yet.
    shots: Vec<(u64, Reply)>,
    next_shot: u64,
    /// Modifiers the script holds down.
    modifiers: Modifiers,
    /// Where the script's pointer is.
    pointer: Option<Pos2>,
    /// The script has the pointer: the real one's moves over the window are ignored.
    driven: bool,
}

impl ControlPlugin {
    fn idle() -> Self {
        Self {
            requests: Mutex::new(mpsc::channel().1),
            steps: VecDeque::new(),
            after_frame: Vec::new(),
            inspect: Vec::new(),
            commands: Vec::new(),
            shots: Vec::new(),
            next_shot: 0,
            modifiers: Modifiers::NONE,
            pointer: None,
            driven: false,
        }
    }

    /// Turn one request into steps, commands or a waiting answer.
    fn take(&mut self, ctx: &egui::Context, req: Request) {
        let p = &req.params;
        let result = match req.method.as_str() {
            "ui.resize" => self.resize(ctx, p),
            "ui.inspect" => {
                self.inspect.push((req.reply, req.params));
                return;
            }
            "ui.pointer" => self.pointer(ctx, p),
            "ui.key" => self.key(p),
            "ui.type" => match p["text"].as_str() {
                Some(text) => Ok(vec![Step {
                    events: vec![Event::Text(text.to_owned())],
                    ..Step::default()
                }]),
                None => Err("ui.type needs text".to_owned()),
            },
            "ui.render" => {
                self.next_shot += 1;
                let tag = self.next_shot;
                self.shots.push((tag, req.reply));
                self.commands
                    .push(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        Shot(tag),
                    )));
                return;
            }
            other => Err(format!(
                "unknown method {other:?} (ui.resize, ui.inspect, ui.pointer, ui.key, ui.type, \
                 ui.render)"
            )),
        };
        match result {
            Ok(mut steps) => {
                let answer = json!({ "frames": steps.len() });
                match steps.last_mut() {
                    Some(last) => last.reply = Some((req.reply, answer)),
                    None => self.after_frame.push((req.reply, answer)),
                }
                self.steps.extend(steps);
            }
            Err(e) => {
                let _ = req.reply.send(Err(e));
            }
        }
    }

    fn resize(&mut self, ctx: &egui::Context, p: &Value) -> Result<Vec<Step>, String> {
        let ppp = ctx.pixels_per_point();
        let (Some(w), Some(h)) = (p["width"].as_f64(), p["height"].as_f64()) else {
            return Err("ui.resize needs width and height (pixels)".to_owned());
        };
        if !(1.0..=16384.0).contains(&w) || !(1.0..=16384.0).contains(&h) {
            return Err("ui.resize: width and height must be 1 to 16384 pixels".to_owned());
        }
        // A window left maximised ignores a new size.
        self.commands.push(egui::ViewportCommand::Maximized(false));
        self.commands.push(egui::ViewportCommand::InnerSize(vec2(
            w as f32 / ppp,
            h as f32 / ppp,
        )));
        if let (Some(x), Some(y)) = (p["x"].as_f64(), p["y"].as_f64()) {
            self.commands
                .push(egui::ViewportCommand::OuterPosition(pos2(
                    x as f32 / ppp,
                    y as f32 / ppp,
                )));
        }
        if let Some(on_top) = p["on_top"].as_bool() {
            self.commands
                .push(egui::ViewportCommand::WindowLevel(if on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                }));
        }
        self.commands.push(egui::ViewportCommand::Focus);
        Ok(Vec::new())
    }

    fn pointer(&mut self, ctx: &egui::Context, p: &Value) -> Result<Vec<Step>, String> {
        let action = p["action"].as_str().unwrap_or("move");
        if action == "release" {
            self.driven = false;
            return Ok(Vec::new());
        }
        let button = match p["button"].as_str().unwrap_or("primary") {
            "primary" | "left" => PointerButton::Primary,
            "secondary" | "right" => PointerButton::Secondary,
            "middle" => PointerButton::Middle,
            other => return Err(format!("unknown button {other:?}")),
        };
        let at = match (p["x"].as_f64(), p["y"].as_f64(), p.get("world")) {
            (Some(x), Some(y), _) => Some(pos2(x as f32, y as f32)),
            (_, _, Some(w)) => Some(world_to_screen(ctx, w)?),
            _ => self.pointer,
        };
        let Some(at) = at else {
            return Err(format!(
                "ui.pointer {action} needs x and y (or world) the first time"
            ));
        };
        if !at.x.is_finite() || !at.y.is_finite() {
            return Err("ui.pointer: the position isn't a number".to_owned());
        }
        self.driven = true;
        self.pointer = Some(at);
        let modifiers = self.modifiers;
        let moved = || Step {
            events: vec![Event::PointerMoved(at)],
            ..Step::default()
        };
        let press = |pressed| Step {
            events: vec![Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers,
            }],
            ..Step::default()
        };
        Ok(match action {
            "move" => vec![moved()],
            "down" => vec![moved(), press(true)],
            "up" => vec![moved(), press(false)],
            "click" => vec![moved(), press(true), press(false)],
            "double" => vec![
                moved(),
                press(true),
                press(false),
                press(true),
                press(false),
            ],
            "scroll" => {
                let delta = vec2(
                    p["dx"].as_f64().unwrap_or(0.0) as f32,
                    p["dy"].as_f64().unwrap_or(0.0) as f32,
                );
                vec![
                    moved(),
                    Step {
                        events: vec![Event::MouseWheel {
                            unit: MouseWheelUnit::Point,
                            delta,
                            phase: TouchPhase::Move,
                            modifiers,
                        }],
                        ..Step::default()
                    },
                ]
            }
            other => {
                return Err(format!(
                    "unknown pointer action {other:?} (move, down, up, click, double, scroll, \
                     release)"
                ));
            }
        })
    }

    fn key(&mut self, p: &Value) -> Result<Vec<Step>, String> {
        let mut held = Modifiers::NONE;
        if let Some(list) = p["modifiers"].as_array() {
            for m in list {
                match m.as_str().unwrap_or_default().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => held.ctrl = true,
                    "shift" => held.shift = true,
                    "alt" => held.alt = true,
                    "command" | "cmd" => held.command = true,
                    other => return Err(format!("unknown modifier {other:?}")),
                }
            }
        }
        // `command` is egui's shortcut key (shortcuts look at it): Cmd on the Mac, Ctrl
        // elsewhere, where `ctrl` and `command` are the same key.
        if cfg!(target_os = "macos") {
            held.mac_cmd |= held.command;
        } else {
            held.command |= held.ctrl;
            held.ctrl |= held.command;
        }
        let action = p["action"].as_str().unwrap_or("press");
        let name = p["key"].as_str().unwrap_or_default();
        let key = if name.is_empty() {
            None
        } else {
            Some(Key::from_name(name).ok_or_else(|| format!("unknown key {name:?}"))?)
        };
        let all = self.modifiers.plus(held);
        let event = |key, pressed, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let changed = |m: Modifiers| Step {
            events: vec![Event::ModifiersChanged(m)],
            modifiers: Some(m),
            reply: None,
        };
        let steps = match (action, key) {
            ("press", Some(key)) => {
                let mut steps = Vec::new();
                if held != Modifiers::NONE {
                    steps.push(changed(all));
                }
                steps.push(Step {
                    events: vec![event(key, true, all)],
                    ..Step::default()
                });
                steps.push(Step {
                    events: vec![event(key, false, all)],
                    ..Step::default()
                });
                if held != Modifiers::NONE {
                    steps.push(changed(self.modifiers));
                }
                steps
            }
            ("press", None) => return Err("ui.key press needs a key".to_owned()),
            ("down", key) => {
                self.modifiers = all;
                let mut step = changed(all);
                step.events.extend(key.map(|k| event(k, true, all)));
                vec![step]
            }
            ("up", key) => {
                let left = Modifiers {
                    alt: self.modifiers.alt && !held.alt,
                    ctrl: self.modifiers.ctrl && !held.ctrl,
                    shift: self.modifiers.shift && !held.shift,
                    mac_cmd: self.modifiers.mac_cmd && !held.mac_cmd,
                    command: self.modifiers.command && !held.command,
                };
                let mut step = Step {
                    events: key.map(|k| event(k, false, all)).into_iter().collect(),
                    ..Step::default()
                };
                step.events.push(Event::ModifiersChanged(left));
                step.modifiers = Some(left);
                self.modifiers = left;
                vec![step]
            }
            (other, _) => return Err(format!("unknown key action {other:?} (press, down, up)")),
        };
        Ok(steps)
    }

    /// The `ui.inspect` answer, from this frame's output.
    fn inspection(ctx: &egui::Context, output: &egui::FullOutput, p: &Value) -> Value {
        let ppp = ctx.pixels_per_point();
        let (content, inner, outer, native, focused) = ctx.input(|i| {
            let v = i.viewport();
            let native = v.native_pixels_per_point.unwrap_or(ppp);
            (
                i.content_rect(),
                v.inner_rect,
                v.outer_rect,
                native,
                i.focused,
            )
        });
        let rect = |r: Rect| json!([r.min.x, r.min.y, r.width(), r.height()]);
        let name = p["name"].as_str();
        let contains = p["contains"].as_str();
        let value = p["value"].as_str();
        let mut widgets = Vec::new();
        if let Some(update) = &output.platform_output.accesskit_update {
            for (_, node) in &update.nodes {
                // Named widgets, and fields (which may have only a value).
                let field = node.role() == egui::accesskit::Role::TextInput;
                let Some(label) = node.label().or(field.then_some("")) else {
                    continue;
                };
                let keep = match (name, contains) {
                    (Some(n), _) => label == n,
                    (None, Some(c)) => label.contains(c),
                    (None, None) => true,
                } && value.is_none_or(|v| node.value() == Some(v));
                let Some(b) = node.bounds().filter(|_| keep) else {
                    continue;
                };
                widgets.push(json!({
                    "name": label,
                    "role": format!("{:?}", node.role()),
                    "value": node.value(),
                    "rect": [b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0],
                }));
            }
        }
        // Top to bottom, then left to right: the order a reader meets them.
        widgets.sort_by(|a, b| {
            let key = |w: &Value| (w["rect"][1].as_f64(), w["rect"][0].as_f64());
            key(a)
                .partial_cmp(&key(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let canvas = ctx.data(|d| d.get_temp::<ScreenMap>(canvas_id()));
        let mut out = json!({
            "pixels_per_point": ppp,
            "window": {
                "size": [content.width(), content.height()],
                "pixels": [(content.width() * ppp).round(), (content.height() * ppp).round()],
                "inner": inner.map(rect),
                "outer": outer.map(rect),
                "native_pixels_per_point": native,
                "focused": focused,
            },
            "canvas": canvas.as_ref().map(|m| rect(m.rect)),
            "pointer": ctx.input(|i| i.pointer.latest_pos()).map(|p| json!([p.x, p.y])),
            "text_focused": ctx.text_edit_focused(),
            "widgets": widgets,
        });
        if let Some(points) = p["world"].as_array() {
            let screen: Vec<Value> = points
                .iter()
                .map(|w| match world_to_screen(ctx, w) {
                    Ok(s) => json!([s.x, s.y]),
                    Err(_) => Value::Null,
                })
                .collect();
            out["screen"] = json!(screen);
        }
        out
    }
}

/// A drawing point `[x, y]` (mm) on screen, through the canvas the app last drew.
fn world_to_screen(ctx: &egui::Context, w: &Value) -> Result<Pos2, String> {
    let (Some(x), Some(y)) = (w[0].as_f64(), w[1].as_f64()) else {
        return Err("world must be [x, y] in mm".to_owned());
    };
    let map = ctx
        .data(|d| d.get_temp::<ScreenMap>(canvas_id()))
        .ok_or_else(|| "no canvas drawn yet".to_owned())?;
    Ok(map.to_screen(drift_core::DVec2::new(x, y)))
}

/// A still of the window as PNG bytes.
fn png(image: &egui::ColorImage) -> Option<Vec<u8>> {
    let [w, h] = image.size;
    let data: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    let size = tiny_skia::IntSize::from_wh(u32::try_from(w).ok()?, u32::try_from(h).ok()?)?;
    tiny_skia::Pixmap::from_vec(data, size)?.encode_png().ok()
}

fn is_pointer_event(e: &Event) -> bool {
    matches!(
        e,
        Event::PointerMoved(_)
            | Event::MouseMoved(_)
            | Event::PointerButton { .. }
            | Event::PointerGone
            | Event::MouseWheel { .. }
            | Event::Touch { .. }
            | Event::Zoom(_)
    )
}

impl egui::Plugin for ControlPlugin {
    fn debug_name(&self) -> &'static str {
        "drift-control"
    }

    fn setup(&mut self, ctx: &egui::Context) {
        // Widgets' names and places, for `ui.inspect`.
        ctx.enable_accesskit();
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // Stills asked for earlier frames.
        let shots = &mut self.shots;
        input.events.retain(|e| {
            let Event::Screenshot {
                user_data, image, ..
            } = e
            else {
                return true;
            };
            let Some(tag) = user_data
                .data
                .as_ref()
                .and_then(|d| d.downcast_ref::<Shot>())
                .map(|s| s.0)
            else {
                return true;
            };
            if let Some(i) = shots.iter().position(|(t, _)| *t == tag) {
                let (_, reply) = shots.swap_remove(i);
                let [w, h] = image.size;
                let answer = png(image)
                    .map(|bytes| {
                        json!({
                            "png": crate::agent::link::base64_encode(&bytes),
                            "width": w,
                            "height": h,
                        })
                    })
                    .ok_or_else(|| "couldn't encode the still".to_owned());
                let _ = reply.send(answer);
            }
            false
        });
        if self.driven {
            input.events.retain(|e| !is_pointer_event(e));
        }
        let waiting: Vec<Request> = match self.requests.lock() {
            Ok(r) => r.try_iter().collect(),
            Err(_) => Vec::new(),
        };
        for req in waiting {
            self.take(ctx, req);
        }
        if let Some(step) = self.steps.pop_front() {
            if let Some(m) = step.modifiers {
                self.modifiers = m;
            }
            input.events.extend(step.events);
            self.after_frame.extend(step.reply);
        }
        if !self.steps.is_empty() || !self.commands.is_empty() || !self.inspect.is_empty() {
            ctx.request_repaint();
        }
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        for command in self.commands.drain(..) {
            ui.ctx().send_viewport_cmd(command);
        }
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        for (reply, params) in self.inspect.drain(..) {
            let _ = reply.send(Ok(Self::inspection(ctx, output, &params)));
        }
        for (reply, answer) in self.after_frame.drain(..) {
            let _ = reply.send(Ok(answer));
        }
        if !self.steps.is_empty() || !self.shots.is_empty() {
            ctx.request_repaint();
        }
    }
}
