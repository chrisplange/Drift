//! The live link: AI assistants (through `drift-mcp`) editing the drawing in front here.
//!
//! With the preference on, Drift listens on localhost (see [`crate::agent::link`]). Calls
//! run between frames on this window's editor, each one undo step, and what a call made is
//! picked so it shows.
//!
//! The link follows the tab in front (#766). An assistant's first call after the user has
//! switched drawings is refused, naming the one in front now, so that a job of many calls
//! never lands half in one drawing and half in another unnoticed. Every other reply names
//! the drawing it is about.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::agent::{self, LiveChange, LiveDoc, ToolOutput, link::LinkServer};
use crate::app::proposal_ui;
use crate::app::user_context::{self, Picks, Seen};
use crate::*;

/// The link while it is on, and what it last told assistants about this window.
#[derive(Default)]
pub(crate) struct Link {
    pub(crate) server: Option<LinkServer>,
    /// Where the link file goes (tests use their own folder).
    pub(crate) dir: Option<PathBuf>,
    /// Why the link couldn't start (it isn't tried again until the preference is turned
    /// off and on).
    pub(crate) failed: Option<String>,
    /// Where `drift-mcp` is, if not next to this program (tests use their own).
    pub(crate) mcp_server: Option<PathBuf>,
    /// When this window last told assistants it is the one in use, and under which name.
    touched: (f64, String),
    /// The drawing ([`Drawing::id`]) each connected assistant is working on: the one its last
    /// call ran on, or was told of. (By connection: one assistant being told of a switch
    /// doesn't tell the others.)
    on: BTreeMap<u64, u64>,
    /// The undo steps each assistant knows of, by its connection and the drawing.
    seen: BTreeMap<(u64, u64), Seen>,
    /// What an assistant's call last left picked, and in which drawing: not the user's picks.
    pub(crate) picked: Option<(u64, Picks)>,
    /// The user's answers to what assistants proposed, by connection, for each one's next reply.
    answers: BTreeMap<u64, Vec<Value>>,
    /// Proposals waiting for the user's answer: whose each is, its number, what it is and of
    /// which drawing.
    waiting: Vec<(u64, u64, String, String)>,
    /// What the user asked an assistant's help with (AI Assist), and the drawing
    /// ([`Drawing::id`]) it is about: given to the assistant with the answer to its next
    /// call on that drawing, once.
    pub(crate) assist: Option<(u64, Value)>,
}

/// The most curves an AI Assist request lists by id (more are told by their number and
/// where they are).
const ASSIST_IDS: usize = 200;

/// Whether a call changes the drawing in front (not a file, a tab, or nothing at all).
fn changes_drawing(job: &agent::link::Job) -> bool {
    let only_tries = job.tool == "run_script" && job.args["check"] == json!(true);
    let elsewhere = ["new_drawing", "open_drawing", "save_drawing", "export"];
    !only_tries
        && !elsewhere.contains(&job.tool.as_str())
        && !agent::tools()
            .iter()
            .any(|t| t.name == job.tool && t.read_only)
}

impl Link {
    pub(crate) fn await_answer(&mut self, client: u64, serial: u64, note: &str, drawing: &str) {
        let (note, drawing) = (note.to_owned(), drawing.to_owned());
        self.waiting.push((client, serial, note, drawing));
    }

    /// Proposal `serial` waits no more.
    pub(crate) fn answered(&mut self, serial: u64) {
        self.waiting.retain(|(_, s, ..)| *s != serial);
    }

    /// How many drawings assistants are known to know, for the tests.
    #[cfg(test)]
    pub(crate) fn known(&self) -> usize {
        self.seen.len()
    }
}

fn refusal(error: String) -> ToolOutput {
    ToolOutput {
        json: json!({ "error": error }),
        image: None,
        is_error: true,
    }
}

impl DriftApp {
    /// Each frame: start or stop the link to match the preference, keep its file current,
    /// and run the calls waiting for this window.
    pub(crate) fn link_tick(&mut self, ctx: &egui::Context, now: f64) {
        if !self.ai_link {
            self.link.server = None;
            self.link.failed = None;
            self.link.on.clear();
            self.link.seen.clear();
            self.link.answers.clear();
            self.link.picked = None;
            return;
        }
        if self.link.server.is_none() && self.link.failed.is_none() {
            let dir = self.link.dir.clone().or_else(agent::link::link_dir);
            let waker = ctx.clone();
            let started = dir
                .ok_or_else(|| "no folder for the link file".to_owned())
                .and_then(|dir| {
                    LinkServer::start(&dir, &self.drawing.file.name, move || {
                        waker.request_repaint()
                    })
                    .map_err(|e| e.to_string())
                });
            match started {
                Ok(server) => self.link.server = Some(server),
                Err(e) => {
                    self.set_status(format!("Couldn't start the AI link: {e}"), true, now);
                    self.link.failed = Some(e);
                    return;
                }
            }
        }
        // Assistants use the window used last: say so while this one has the focus (at most
        // every few seconds), and whenever the drawing's name changes.
        let focused = ctx.input(|i| i.focused);
        let (at, name) = &self.link.touched;
        if (focused && now - at > 3.0) || *name != self.drawing.file.name {
            self.link.touched = (now, self.drawing.file.name.clone());
            if let Some(server) = &mut self.link.server {
                server.touch(&self.drawing.file.name);
            }
        }
        // Once the user has picked anything else, no picks are an assistant's (not those same
        // ones picked again either).
        if let Some((on, picks)) = &self.link.picked
            && *on == self.drawing.id
            && !self.picks_are(picks)
        {
            self.link.picked = None;
        }
        // Calls wait while the user is in the middle of an edit.
        while !self.tool.is_busy() && !self.drawing.editor.doc.in_transaction() {
            let Some(job) = self.link.server.as_ref().and_then(LinkServer::poll) else {
                break;
            };
            self.run_link_call(ctx, job, now);
        }
    }

    /// AI Assist: ask a connected assistant's help with what a clean-up left. `what` is what
    /// was run ("Simplify", "Reduce to outline"), `tried` its settings, `did` what it says it
    /// did, and `curves` what it was of as it is now (none: the whole drawing).
    ///
    /// An assistant only acts when the user speaks to it, so nothing is sent: the request
    /// waits for the assistant's next call on this drawing and goes with that answer, and
    /// words to start the assistant with are put on the clipboard for the user to paste
    /// into its chat.
    pub(crate) fn ai_assist(
        &mut self,
        ctx: &egui::Context,
        what: &str,
        tried: Value,
        did: &str,
        curves: Option<&std::collections::BTreeSet<drift_core::EntityId>>,
        now: f64,
    ) {
        let doc = &self.drawing.editor.doc;
        let ids: Vec<drift_core::EntityId> = match curves {
            Some(only) => only
                .iter()
                .copied()
                .filter(|id| doc.contains(*id))
                .collect(),
            None => {
                let all = doc.iter().filter(|(_, e)| !e.kind.is_point());
                all.map(|(id, _)| id).collect()
            }
        };
        let mut bounds = drift_core::Bounds::EMPTY;
        for shape in ids.iter().filter_map(|id| doc.shape(*id)) {
            let b = shape.bounds();
            bounds.include(b.min);
            bounds.include(b.max);
        }
        let name = self.drawing.file.name.clone();
        let mut request = json!({
            "from": "the user pressed AI Assist in Drift: they ran this clean-up and the result is not what they want. Look at it (`render` the area), say what you see, and make it better; ask them what they want different if they haven't said. Each change you make is an undo step of theirs",
            "ran": what,
            "with": tried,
            "it_did": did,
            "of": if curves.is_some() { "the curves picked" } else { "the whole drawing" },
            "curves": ids.len(),
        });
        if !ids.is_empty() {
            request["bounds"] = json!([bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y]);
        }
        if ids.len() <= ASSIST_IDS {
            request["ids"] = json!(ids.iter().map(ToString::to_string).collect::<Vec<_>>());
        }
        if curves.is_some() && !ids.is_empty() {
            self.drawing.editor.selection = ids.iter().copied().collect();
        }
        self.link.assist = Some((self.drawing.id, request));
        ctx.copy_text(format!(
            "AI Assist from Drift: I ran {what} on \"{name}\" and the result isn't what I want. \
             Drift is holding the details for you (they come with your next call on the \
             drawing, as `ai_assist`). Please look at the result and improve it. What I want \
             different: "
        ));
        let connected = self.link.server.as_ref().map_or(0, LinkServer::connected);
        let text = if !self.ai_link {
            "AI Assist needs the AI link: tick Let AI assistants edit the open drawing in \
             Preferences (Updates & Labs). The request is on the clipboard for when it is on."
        } else if connected == 0 {
            "AI Assist: no assistant is connected yet. The request is on the clipboard: paste \
             it into your assistant's chat and say what you want different."
        } else {
            "AI Assist: the request is on the clipboard. Paste it into your assistant's chat \
             and say what you want different."
        };
        self.set_status(text.into(), false, now);
    }

    /// Run one tool on the drawing in front.
    fn call_front(
        &mut self,
        ctx: &egui::Context,
        tool: &str,
        args: &Value,
        root: Option<&Path>,
    ) -> (ToolOutput, Option<LiveChange>) {
        let doc = LiveDoc {
            editor: &mut self.drawing.editor,
            path: self.drawing.file.path.clone(),
            version: self.drawing.file.version,
            meta: self.drawing.file.meta.clone(),
            ctx: ctx.clone(),
            new_rules: self.new_rules,
        };
        agent::call_live(doc, tool, args, root.map(Path::to_owned))
    }

    fn run_link_call(&mut self, ctx: &egui::Context, job: agent::link::Job, now: f64) {
        // Another drawing is in front than the one this assistant was on, and it wasn't the
        // assistant that put it there: told once, and on that drawing from then on.
        let front = self.drawing.id;
        let switched = (self.link.on.insert(job.client, front)).is_some_and(|on| on != front);
        // What the user did since its last call here.
        let here = (job.client, front);
        self.forget_gone();
        self.miss_proposals();
        let history = &self.drawing.editor.history;
        let seen = (self.link.seen.entry(here)).or_insert_with(|| Seen::new(history));
        seen.catch_up(history);
        // (Asking what the user is doing is how to learn of a switch: it is answered.)
        if job.tool == user_context::TOOL {
            let mut out = match agent::check_args(&job.tool, &job.args) {
                Ok(()) => {
                    let mut seen = self.link.seen.remove(&here).unwrap_or_default();
                    let out = self.user_context(&mut seen);
                    self.link.seen.insert(here, seen);
                    out
                }
                Err(e) => refusal(e),
            };
            out.json["drawing"] = json!(self.drawing.file.name);
            if switched {
                out.json["switched"] = json!(
                    "the user switched to this drawing since your last call: ids from the other \
                     one don't apply here"
                );
            }
            if let Some(p) = &self.drawing.proposal {
                out.json["proposal_waiting"] = json!(p.note);
            }
            self.give_assist(&mut out);
            self.give_answers(job.client, &mut out);
            job.reply(out);
            return;
        }
        if switched {
            let name = &self.drawing.file.name;
            job.reply(refusal(format!(
                "the user switched to {name}: that drawing is in front in Drift now, not the \
                 one you were working on. This call was not run and nothing was changed. If you \
                 mean to work on {name}, call again (ids from the other drawing don't apply to \
                 it); if not, ask the user to bring the other drawing back to the front."
            )));
            return;
        }
        // Opening a drawing changes the one in front, as clicking a tab does. Neither is done
        // under a window or a question, which is about the drawing in front, and what the user
        // is typing isn't cut off.
        if matches!(job.tool.as_str(), "new_drawing" | "open_drawing")
            && (self.any_dialog_open() || ctx.egui_wants_keyboard_input())
        {
            job.reply(refusal(
                "the user has a window or a question open in Drift, or is typing: ask them to \
                 finish, then call again (nothing was changed)"
                    .into(),
            ));
            return;
        }
        let mut out = if job.tool == proposal_ui::TOOL {
            match agent::check_args(&job.tool, &job.args) {
                Ok(()) => self.propose(ctx, job.client, &job.args, job.root.clone()),
                Err(e) => refusal(e),
            }
        } else if self.ai_proposes && changes_drawing(&job) {
            refusal(format!(
                "the user wants to see changes to the drawing before they are made, so `{}` was \
                 not run and nothing was changed: put the same call in `propose`",
                job.tool
            ))
        } else {
            self.link_change(
                ctx,
                job.client,
                &job.tool,
                &job.args,
                job.root.as_deref(),
                now,
            )
        };
        let news = (self.link.seen.get_mut(&(job.client, self.drawing.id))).is_some_and(Seen::hint);
        if let Some(o) = out.json.as_object_mut() {
            o.insert("drawing".into(), json!(self.drawing.file.name));
            if news {
                o.insert(
                    "user_edits".into(),
                    json!(
                        "the drawing was changed in Drift, not by you, since you last \
                         looked: user_context says what was done or undone"
                    ),
                );
            }
        }
        self.give_assist(&mut out);
        self.give_answers(job.client, &mut out);
        job.reply(out);
        ctx.request_repaint();
    }

    /// Run an assistant's call on the drawing in front, with what the window does of it: the
    /// drawing it opened or saved, and what it made picked. What it did is that assistant's.
    pub(crate) fn link_change(
        &mut self,
        ctx: &egui::Context,
        client: u64,
        tool: &str,
        args: &Value,
        root: Option<&Path>,
        now: f64,
    ) -> ToolOutput {
        let front = self.drawing.id;
        let here = (client, front);
        let before: std::collections::BTreeSet<_> =
            self.drawing.editor.doc.iter().map(|(id, _)| id).collect();
        let picks = self.picks();
        let (mut out, change) = self.call_front(ctx, tool, args, root);
        match change {
            Some(LiveChange::Opened {
                doc,
                path,
                version,
                meta,
            }) => {
                if let Some(p) = &path {
                    self.remember(p.clone());
                }
                if let Some(index) = path.as_deref().and_then(|p| self.tab_with_file(p)) {
                    // Open already: it comes to the front as it is, as for the user, and the
                    // reply is about what is there rather than what is in the file.
                    self.show_drawing(index);
                    let opened = out.json["opened"].take();
                    out = self.call_front(ctx, "drawing_info", &json!({}), root).0;
                    out.json["opened"] = opened;
                    out.json["notes"] = json!([
                        "it was open in Drift already: this is that drawing, with any changes \
                         not saved yet"
                    ]);
                } else {
                    let name = path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map_or(UNTITLED.into(), |n| n.to_string_lossy().into_owned());
                    self.open_drawing(*doc, name, path, meta, true);
                    self.drawing.file.version = version;
                }
                // The assistant's own switch, which it needn't be told of.
                self.link.on.insert(client, self.drawing.id);
            }
            Some(LiveChange::Saved {
                path,
                version,
                meta,
                revision,
            }) => {
                self.drawing.file.name = path
                    .file_name()
                    .map_or(self.drawing.file.name.clone(), |n| {
                        n.to_string_lossy().into_owned()
                    });
                self.drawing.file.meta = meta;
                self.drawing.file.clean_revision = Some(revision);
                self.remember(path.clone());
                self.drawing.file.path = Some(path);
                self.drawing.file.version = version;
            }
            None => {
                // What the call made is picked, so it shows on the canvas.
                let doc = &self.drawing.editor.doc;
                let made: std::collections::BTreeSet<_> = doc
                    .iter()
                    .filter(|(id, e)| !before.contains(id) && !e.kind.is_point())
                    .map(|(id, _)| id)
                    .collect();
                if !made.is_empty() {
                    self.drawing.editor.selection = made;
                }
            }
        }
        self.drawing.editor.sync();
        // What the call did is the assistant's, in the drawing now in front.
        let id = self.drawing.id;
        let history = &self.drawing.editor.history;
        if id == front {
            if let Some(seen) = self.link.seen.get_mut(&here) {
                seen.settle(history);
            }
            if !self.picks_are(&picks) {
                self.link.picked = Some((id, self.picks()));
            }
        } else {
            let other = self.link.seen.entry((client, id));
            other.or_insert_with(|| Seen::new(history));
        }
        if out.is_error
            && let Some(e) = out.json["error"].as_str()
        {
            self.set_status(format!("Assistant: {e}"), false, now);
        }
        out
    }

    /// What is in an assistant's drawing now is as it knows it, its own doing.
    pub(crate) fn settle_assistant(&mut self, client: u64) {
        let history = &self.drawing.editor.history;
        if let Some(seen) = self.link.seen.get_mut(&(client, self.drawing.id)) {
            seen.settle(history);
        }
    }

    /// Before a change of an assistant's that the user lets through: what they did meanwhile is
    /// still news to it.
    pub(crate) fn catch_up_assistant(&mut self, client: u64) {
        let history = &self.drawing.editor.history;
        if let Some(seen) = self.link.seen.get_mut(&(client, self.drawing.id)) {
            seen.catch_up(history);
        }
    }

    /// Keep the user's answer to what `client` proposed for its next reply.
    pub(crate) fn tell_answer(&mut self, client: u64, mut answer: Value) {
        answer["drawing"] = json!(self.drawing.file.name);
        self.link.answers.entry(client).or_default().push(answer);
    }

    fn give_answers(&mut self, client: u64, out: &mut ToolOutput) {
        if let Some(o) = out.json.as_object_mut()
            && let Some(answers) = self.link.answers.remove(&client)
        {
            o.insert("proposal_answer".into(), json!(answers));
        }
    }

    /// A proposal whose drawing was closed, or replaced by another, gets that for an answer.
    fn miss_proposals(&mut self) {
        let there: Vec<u64> = (0..self.drawing_count())
            .filter_map(|i| Some(self.tab(i)?.proposal.as_ref()?.serial))
            .collect();
        let (wait, gone) = std::mem::take(&mut self.link.waiting)
            .into_iter()
            .partition(|(_, serial, ..)| there.contains(serial));
        self.link.waiting = wait;
        for (client, _, note, drawing) in gone {
            let answer = json!({
                "answer": "none: the user closed the drawing it was for",
                "note": note,
                "drawing": drawing,
            });
            self.link.answers.entry(client).or_default().push(answer);
        }
    }

    /// Forget what assistants that have gone knew, and what any knew of drawings since closed.
    fn forget_gone(&mut self) {
        let open: Vec<u64> = (0..self.drawing_count())
            .filter_map(|i| Some(self.tab(i)?.id))
            .collect();
        let Some(server) = &self.link.server else {
            return;
        };
        (self.link.seen)
            .retain(|(client, id), _| open.contains(id) && server.is_connected(*client));
        self.link
            .on
            .retain(|client, _| server.is_connected(*client));
        (self.link.answers).retain(|client, _| server.is_connected(*client));
        (self.link.waiting).retain(|(client, ..)| server.is_connected(*client));
    }

    /// What the user asked help with on this drawing (AI Assist) goes with the first answer.
    fn give_assist(&mut self, out: &mut ToolOutput) {
        let here = self.drawing.id;
        if let Some(o) = out.json.as_object_mut()
            && (self.link.assist.as_ref()).is_some_and(|(on, _)| *on == here)
            && let Some((_, request)) = self.link.assist.take()
        {
            o.insert("ai_assist".into(), request);
        }
    }

    /// The status bar's pill while the link is on: whether an assistant is connected, and a
    /// way to disconnect it.
    pub(crate) fn link_pill(&mut self, ui: &mut egui::Ui) {
        let Some(server) = &self.link.server else {
            return;
        };
        let connected = server.connected();
        let dark = ui.visuals().dark_mode;
        let (text, color) = if connected > 0 {
            ("Assistant connected", theme::accent(dark))
        } else {
            ("AI link on", ui.visuals().weak_text_color())
        };
        let pill = theme::pill(ui, text, color);
        let click = ui
            .interact(pill.rect, ui.id().with("ai_link"), egui::Sense::click())
            .on_hover_text(if connected > 0 {
                "An AI assistant is editing the drawing in front through drift-mcp. Its \
                 changes are undo steps like yours. Click to disconnect it."
            } else {
                "AI assistants (through drift-mcp) can connect to edit this drawing. Turn it \
                 off in Preferences → Experimental."
            });
        if click.clicked() && connected > 0 {
            server.disconnect_all();
        }
    }

    /// Preferences → Experimental: the AI link.
    pub(crate) fn link_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "AI assistants");
        ui.label(
            egui::RichText::new("Still taking shape: it may change between versions.")
                .small()
                .weak(),
        );
        crate::theme::checkbox(
            ui,
            &mut self.ai_link,
            "Let AI assistants edit the open drawing",
        )
        .on_hover_text(
            "Claude and other assistants connected through drift-mcp work on the drawing \
                 in front in this window, and you see each change as it is made. After you \
                 switch drawings, an assistant is told before it changes anything. Only \
                 programs running as you on this computer can connect.",
        );
        ui.add_enabled_ui(self.ai_link, |ui| {
            crate::theme::checkbox(
                ui,
                &mut self.ai_proposes,
                "Show me changes before they are made",
            )
            .on_hover_text(
                "Assistants can only propose changes to the drawing: each shows over it until \
                 you accept or reject it",
            );
        });
        if let Some(e) = &self.link.failed {
            ui.label(
                egui::RichText::new(format!("The link couldn't start: {e}"))
                    .small()
                    .color(ui.visuals().error_fg_color),
            );
        }
        let Some(server) = self.link.mcp_server.clone().or_else(mcp_server_path) else {
            return;
        };
        let shown = server.to_string_lossy().into_owned();
        if !server.is_file() {
            ui.label(
                egui::RichText::new(format!(
                    "drift-mcp isn't installed next to Drift ({shown})."
                ))
                .small()
                .weak(),
            );
            return;
        }
        theme::row(ui, "Server", |ui| {
            ui.add(egui::Label::new(egui::RichText::new(&shown).small()).truncate())
                .on_hover_text(format!(
                    "{shown}

drift-mcp, the MCP server assistants start to work with Drift"
                ));
        });
        if ui
            .button("Copy Claude Desktop config")
            .on_hover_text(
                "The mcpServers entry for claude_desktop_config.json (Claude Desktop → \
                 Settings → Developer → Edit Config). It lets the server use files in your \
                 Documents folder only.",
            )
            .clicked()
        {
            let root = std::env::home_dir()
                .map(|home| home.join("Documents"))
                .filter(|docs| docs.is_dir());
            ui.ctx().copy_text(claude_config(&server, root.as_deref()));
            let now = ui.input(|i| i.time);
            self.set_status(
                "Copied. Paste it into claude_desktop_config.json (merge it into mcpServers if \
                 there are other servers there), then restart Claude Desktop."
                    .to_owned(),
                false,
                now,
            );
        }
    }
}

/// Where the installed `drift-mcp` is: next to this program (in `Drift.app/Contents/MacOS`
/// on macOS).
fn mcp_server_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(
        exe.parent()?
            .join(format!("drift-mcp{}", std::env::consts::EXE_SUFFIX)),
    )
}

/// Claude Desktop's config with Drift's server in it, limited to `root` when there is one.
/// Windows paths are written with forward slashes, which read better in JSON and work the same.
fn claude_config(server: &std::path::Path, root: Option<&std::path::Path>) -> String {
    let path = |p: &std::path::Path| {
        let p = p.to_string_lossy();
        if cfg!(windows) {
            p.replace('\\', "/")
        } else {
            p.into_owned()
        }
    };
    let mut drift = serde_json::json!({ "command": path(server) });
    if let Some(root) = root {
        drift["args"] = serde_json::json!(["--root", path(root)]);
    }
    let config = serde_json::json!({ "mcpServers": { "drift": drift } });
    serde_json::to_string_pretty(&config).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_config_names_the_server_and_its_root() {
        let server = std::path::Path::new("/Applications/Drift.app/Contents/MacOS/drift-mcp");
        let root = std::path::Path::new("/Users/you/Documents");
        let config: serde_json::Value =
            serde_json::from_str(&claude_config(server, Some(root))).unwrap();
        let drift = &config["mcpServers"]["drift"];
        assert_eq!(
            drift["command"],
            "/Applications/Drift.app/Contents/MacOS/drift-mcp"
        );
        assert_eq!(
            drift["args"],
            serde_json::json!(["--root", "/Users/you/Documents"])
        );
        let bare: serde_json::Value = serde_json::from_str(&claude_config(server, None)).unwrap();
        assert!(bare["mcpServers"]["drift"].get("args").is_none());
    }
}
