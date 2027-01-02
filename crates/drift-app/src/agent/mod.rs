//! Tools for AI assistants: create, inspect, constrain, edit, render and analyse a drawing.
//!
//! A [`Session`] holds one drawing in an [`Editor`] and runs tools on it by name with JSON
//! arguments ([`Session::call`]); [`tools`] lists them with their JSON schemas. Nothing here
//! knows about a transport: the `drift-mcp` server speaks MCP over stdio with it, and an
//! in-app assistant can call the same tools.
//!
//! The tools follow how Drift is meant to be used: place approximate geometry, then state
//! intent with relations and dimensions and let the solver make it exact. Every tool that
//! changes the drawing is one undo step, and all or nothing: if any part of it fails (a
//! relation that conflicts, say), the drawing is left as it was.

mod analyze;
mod annotations;

#[cfg(not(target_arch = "wasm32"))]
pub use drift_edit::prefs::saved_new_rules;
mod args;
mod arrays;
mod blocks;
mod clear_spot;
mod constrain;
mod edit;
mod files;
mod geometry;
mod inspect;
mod laid;
mod layout;
mod lettering;
mod library;
#[cfg(not(target_arch = "wasm32"))]
pub mod link;
mod notes;
mod plan_dims;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod propose;
pub(crate) mod raster;
mod regions;
mod render;
mod schema;
mod script;
mod sheets;
mod simplify;
pub(crate) mod sketch;
mod text;
mod walls;

use std::path::PathBuf;

use serde_json::{Value, json};

use drift_edit::editor::Editor;
use drift_edit::fills::PatternLibrary;
use drift_platform::version::Version;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use schema::check as check_args;
pub use schema::{INSTRUCTIONS, ToolSpec, tools};

/// What a tool returns: a JSON result (or error), and a picture for `render`.
#[derive(Clone, Debug)]
pub struct ToolOutput {
    pub json: Value,
    /// A PNG image.
    pub image: Option<Vec<u8>>,
    pub is_error: bool,
}

type Res = Result<Value, String>;

/// One drawing being worked on by an assistant.
pub struct Session {
    pub editor: Editor,
    /// Where the drawing was opened from or last saved to.
    path: Option<PathBuf>,
    /// Which version of that file the drawing comes from.
    version: Version,
    meta: drift_io::Metadata,
    /// Files may only be read and written inside this folder (when set).
    root: Option<PathBuf>,
    patterns: PatternLibrary,
    /// A CPU-only egui context, for laying out dimension and note text.
    ctx: Option<eframe::egui::Context>,
    /// Working on the drawing open in Drift (the live link), rather than on its own.
    live: Option<Live>,
    /// The rules a new drawing (and an older file) is given, as Drift gives them.
    new_rules: drift_core::DrawingRules,
    /// Inside a batch or a script: the files to write once all of it has succeeded (a
    /// failure undoes the drawing's changes, but couldn't undo a file).
    to_write: Option<Vec<files::ToWrite>>,
    /// A script's arrays are copies of their own, as if each said `plain`: the solver's test
    /// drawings are of related copies, which is what they are there to try.
    pub(crate) plain_arrays: bool,
    /// Trying an assistant's proposal on a copy of the drawing: no file is written.
    trying: bool,
    /// While a batch runs: when its scripts with loops are given up.
    scripts_by: Option<web_time::Instant>,
    /// Shapes the next picture shows dashed in amber over the drawing: what a Simplify
    /// changed, as it was.
    ghost: Vec<drift_core::Shape>,
    /// Labels the next picture shows over the drawing: the numbers of its closed areas.
    marks: Vec<(drift_core::DVec2, String)>,
    /// The next picture is on tinted paper, so that a paper fill (opaque, in the paper's
    /// colour) shows white against it and can be told from an area with no fill.
    tinted: bool,
}

/// A drawing open in Drift, lent to the tools for one call through the live link.
pub struct LiveDoc<'a> {
    pub editor: &'a mut Editor,
    pub path: Option<PathBuf>,
    /// Which version of that file it comes from.
    pub version: Version,
    pub meta: drift_io::Metadata,
    /// The app's own context, whose fonts lay out annotations as on screen.
    pub ctx: eframe::egui::Context,
    /// The rules Drift starts new drawings with.
    pub new_rules: drift_core::DrawingRules,
}

/// What Drift must do after a live call: the tools made or opened another drawing, or saved
/// this one.
#[derive(Clone, Debug)]
pub enum LiveChange {
    /// A new or opened drawing, for a tab of its own. The drawing lent for the call is as it
    /// was, unsaved changes and all.
    Opened {
        doc: Box<drift_core::Document>,
        path: Option<PathBuf>,
        version: Version,
        meta: drift_io::Metadata,
    },
    /// The drawing was written to `path`, as it was at `revision` (taken when it was saved,
    /// so a later change in the same call still reads as unsaved, #596).
    Saved {
        path: PathBuf,
        version: Version,
        meta: drift_io::Metadata,
        revision: u64,
    },
}

#[derive(Default)]
struct Live {
    /// The user's drawing, once the call has made or opened another ([`Session::replace`]).
    lent: Option<Editor>,
    saved: Option<LiveChange>,
}

/// Run tool `name` on the drawing open in Drift, as one undo step in its own history.
/// Files are kept inside `root` when it is given. Returns the result and anything Drift
/// must do about it (a new or opened drawing to show, or this one saved).
pub fn call_live(
    doc: LiveDoc<'_>,
    name: &str,
    args: &Value,
    root: Option<PathBuf>,
) -> (ToolOutput, Option<LiveChange>) {
    let mut s = Session {
        editor: std::mem::take(doc.editor),
        path: doc.path,
        version: doc.version,
        meta: doc.meta,
        root: None,
        patterns: PatternLibrary::default(),
        ctx: Some(doc.ctx),
        live: Some(Live::default()),
        new_rules: doc.new_rules,
        to_write: None,
        plain_arrays: false,
        scripts_by: None,
        trying: false,
        ghost: Vec::new(),
        marks: Vec::new(),
        tinted: false,
    };
    if let Some(root) = root {
        s = s.with_root(root);
    }
    let out = s.call(name, args);
    let live = s.live.unwrap_or_default();
    let change = match live.lent {
        Some(lent) => {
            let made = std::mem::replace(&mut s.editor, lent);
            (!out.is_error).then_some(LiveChange::Opened {
                doc: Box::new(made.doc),
                path: s.path,
                version: s.version,
                meta: s.meta,
            })
        }
        None => live.saved,
    };
    *doc.editor = s.editor;
    (out, change)
}

/// Entities as `list_entities` gives them.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn describe(doc: &drift_core::Document, ids: &[drift_core::EntityId]) -> Value {
    let described = ids.iter().map(|id| inspect::describe_entity(doc, *id));
    Value::Array(described.collect())
}

/// What was picked before a call, for one that changes nothing in the end: what it took apart
/// or used up on the way is picked again once it is undone.
struct Picked {
    entities: std::collections::BTreeSet<drift_core::EntityId>,
    copies: std::collections::BTreeSet<drift_core::InstanceId>,
    fills: std::collections::BTreeSet<drift_core::FillId>,
    texts: std::collections::BTreeSet<drift_core::TextId>,
    midpoints: std::collections::BTreeSet<drift_core::EntityId>,
    notes: Vec<drift_core::AnnotationRef>,
    annotation: Option<drift_core::AnnotationId>,
    area: Option<drift_core::DVec2>,
    room: Option<drift_core::RoomId>,
    underlay: Option<drift_core::UnderlayId>,
}

impl Picked {
    fn put_back(self, ed: &mut Editor) {
        ed.selection = self.entities;
        ed.selected_instances = self.copies;
        ed.selected_fills = self.fills;
        ed.selected_texts = self.texts;
        ed.selected_midpoints = self.midpoints;
        ed.annotation_picks = self.notes;
        ed.selected_annotation = self.annotation;
        ed.selected_region = self.area;
        ed.selected_room = self.room;
        ed.selected_underlay = self.underlay;
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// A session on a new, empty drawing.
    pub fn new() -> Self {
        Self {
            editor: new_editor(drift_core::Document::new()),
            path: None,
            version: Version::default(),
            meta: drift_io::Metadata::default(),
            root: None,
            patterns: PatternLibrary::default(),
            ctx: None,
            live: None,
            new_rules: drift_core::DrawingRules::default(),
            to_write: None,
            plain_arrays: false,
            scripts_by: None,
            trying: false,
            ghost: Vec::new(),
            marks: Vec::new(),
            tinted: false,
        }
    }

    /// Start new drawings (and give older files) these rules, as Drift does.
    pub fn with_new_rules(mut self, rules: drift_core::DrawingRules) -> Self {
        self.new_rules = rules;
        self
    }

    /// Work on a new or opened drawing from here on. The server's own drawing goes; the
    /// user's, in Drift, is kept to be handed back ([`call_live`]).
    fn replace(&mut self, doc: drift_core::Document) {
        let mut editor = Editor::new(doc);
        if let Some(live) = &mut self.live {
            // Drift's own preferences carry over to its next drawing.
            editor.prefs = self.editor.prefs.clone();
            live.lent = Some(std::mem::replace(&mut self.editor, editor));
        } else {
            editor.prefs.pick_any_area = true;
            self.editor = editor;
        }
    }

    fn picked(&self) -> Picked {
        let ed = &self.editor;
        Picked {
            entities: ed.selection.clone(),
            copies: ed.selected_instances.clone(),
            fills: ed.selected_fills.clone(),
            texts: ed.selected_texts.clone(),
            midpoints: ed.selected_midpoints.clone(),
            notes: ed.annotation_picks.clone(),
            annotation: ed.selected_annotation,
            area: ed.selected_region,
            room: ed.selected_room,
            underlay: ed.selected_underlay,
        }
    }

    /// Nothing has been done here yet: an empty drawing that came from no file.
    pub fn is_untouched(&self) -> bool {
        self.path.is_none() && self.editor.doc.is_empty() && self.editor.history.recorded() == 0
    }

    /// Only let tools read and write files inside `root`.
    pub fn with_root(mut self, root: PathBuf) -> Self {
        self.root = Some(root.canonicalize().unwrap_or(root));
        self
    }

    /// Run tool `name` with `args` (a JSON object).
    pub fn call(&mut self, name: &str, args: &Value) -> ToolOutput {
        // A bug in a tool must not close the window (or the server) and lose the drawing:
        // what the call had begun is undone, and the assistant told.
        match drift_platform::crash::catch(|| self.call_unguarded(name, args)) {
            Ok(out) => out,
            Err(message) => {
                if self.editor.doc.in_transaction() {
                    self.editor.doc.rollback();
                }
                self.editor.sync();
                ToolOutput {
                    json: json!({
                        "error": format!(
                            "{name} hit a bug in Drift and was undone ({message}); the drawing \
                             is as it was before the call"
                        )
                    }),
                    image: None,
                    is_error: true,
                }
            }
        }
    }

    /// [`Session::call`], unguarded.
    fn call_unguarded(&mut self, name: &str, args: &Value) -> ToolOutput {
        // (Every call sees the last edit with its fills followed.)
        self.editor.settle_areas();
        // (Left by a call that hit a bug part way.)
        self.to_write = None;
        self.scripts_by = None;
        let mut image = None;
        let empty = json!({});
        let args = if args.is_null() { &empty } else { args };
        // A misspelled argument is refused, not quietly ignored (#602). (Checked here and
        // for each call in a batch: Drift script's own calls are its to make.)
        if let Err(e) = schema::check(name, args) {
            return ToolOutput {
                json: json!({ "error": e }),
                image: None,
                is_error: true,
            };
        }
        if name == "run_script" {
            return script::call(self, args);
        }
        match self.dispatch(name, args, &mut image) {
            Ok(json) => ToolOutput {
                json,
                image,
                is_error: false,
            },
            Err(e) => ToolOutput {
                json: json!({ "error": e }),
                image: None,
                is_error: true,
            },
        }
    }

    fn dispatch(&mut self, name: &str, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
        if !a.is_object() {
            return Err("arguments must be a JSON object".into());
        }
        let step = |label: &str| format!("Assistant: {label}");
        match name {
            // Tests: a tool with a bug, part way through an edit.
            #[cfg(test)]
            "__panic" => {
                self.editor.doc.begin();
                self.editor.doc.add_point(drift_core::DVec2::new(1.0, 2.0));
                panic!("a tool's bug (injected)");
            }
            // Files and the session.
            "new_drawing" => files::new_drawing(self, a),
            "open_drawing" => files::open(self, a),
            "save_drawing" => files::save(self, a),
            "drawing_info" => inspect::info(self),
            // (A Drift window answers this itself: `app/user_context.rs`.)
            "user_context" | "propose" => Err(if self.live.is_some() {
                format!("{name} is a call of its own: it can't go in a batch")
            } else {
                format!(
                    "there is no user's window here: this is the server's own drawing. {name} \
                     works on a drawing open in Drift with its AI link on"
                )
            }),
            "undo" => self.undo_redo(a, true),
            "redo" => self.undo_redo(a, false),
            // Looking.
            "library" => library::list(self, a),
            "list_entities" => inspect::list_entities(self, a),
            "list_constraints" => inspect::list_constraints(self, a),
            "list_texts" => text::list_texts(self, a),
            "measure" => inspect::measure(self, a),
            "render" => render::render(self, a, image),
            "analyze" => analyze::analyze(self),
            "export" => files::export(self, a),
            // Changes, each one undo step.
            "add_geometry" => self.step(&step("add geometry"), |s| geometry::add(s, a)),
            "add_walls" => self.step(&step("walls"), |s| walls::add_walls(s, a)),
            "set_walls" => self.step(&step("walls"), |s| walls::set_walls(s, a)),
            "add_openings" => self.step(&step("openings"), |s| walls::add_openings(s, a)),
            "add_relations" => self.step(&step("add relations"), |s| constrain::relations(s, a)),
            "add_dimensions" => self.step(&step("add dimensions"), |s| constrain::dimensions(s, a)),
            "set_dimension" => {
                self.step(&step("set dimension"), |s| constrain::set_dimension(s, a))
            }
            "remove_constraints" => {
                self.step(&step("remove constraints"), |s| constrain::remove(s, a))
            }
            "set_scale" => self.step(&step("scale"), |s| edit::set_scale(s, a)),
            "set_variables" => self.step(&step("set variables"), |s| constrain::variables(s, a)),
            "move_point" => self.step(&step("move point"), |s| edit::move_point(s, a)),
            "transform" => self.step(&step("transform"), |s| edit::transform(s, a)),
            "edit_array" => self.step(&step("array"), |s| arrays::edit(s, a)),
            "offset" => self.step(&step("offset"), |s| edit::offset(s, a)),
            "trim_extend_split" => self.step(&step("trim"), |s| edit::trim(s, a)),
            "fillet_chamfer" => self.step(&step("fillet"), |s| edit::fillet(s, a)),
            "delete" => self.step(&step("delete"), |s| edit::delete(s, a)),
            "set_construction" => {
                self.step(&step("construction"), |s| edit::set_construction(s, a))
            }
            "layers" => self.step(&step("layers"), |s| edit::layers(s, a)),
            "add_fill" => self.step(&step("fill"), |s| edit::add_fill(s, a)),
            "set_rules" => self.step(&step("drawing settings"), |s| edit::set_rules(s, a)),
            "add_text" => self.step(&step("text"), |s| text::add_text(s, a)),
            "edit_text" => self.step(&step("edit text"), |s| text::edit_text(s, a)),
            "blocks" => {
                let label = blocks::label(a);
                self.step(&step(label), |s| blocks::blocks(s, a, image))
            }
            "annotations" => self.step(&step(annotations::label(a)), |s| {
                annotations::annotations(s, a)
            }),
            "notes" => self.step(&step(notes::label(a)), |s| notes::notes(s, a)),
            "views" => self.step(&step(sheets::views_label(a)), |s| sheets::views(s, a)),
            "sheets" => self.step(&step(sheets::sheets_label(a)), |s| sheets::sheets(s, a)),
            "sheet_dimensions" => self.step(&step(sheets::dims_label(a)), |s| {
                sheets::sheet_dimensions(s, a)
            }),
            "import_file" => self.step(&step("import"), |s| files::import(s, a, image)),
            "simplify" => self.step(&step("simplify"), |s| simplify::simplify(s, a, image)),
            "batch" => self.step(&step("batch"), |s| {
                s.scripts_by = Some(web_time::Instant::now() + script::LONGEST);
                let done = s.holding_files(|s| s.batch(a, image));
                s.scripts_by = None;
                let done = done?;
                s.write_held()?;
                Ok(done)
            }),
            "run_script" => script::in_batch(self, a, image),
            _ => Err(format!("unknown tool `{name}`")),
        }
    }

    /// Run `f` as one undo step labelled `label`: the steps it records are folded into one,
    /// or, if it fails, undone and forgotten. The result gains the sketch's status.
    fn step(&mut self, label: &str, f: impl FnOnce(&mut Self) -> Res) -> Res {
        let before = self.editor.history.recorded();
        self.editor.out.fill_changes.clear();
        let notice_before = self.editor.out.notice.clone();
        let info_before = self.editor.out.info.clone();
        // Where every point is, to say so if the edit shifts the sketch as a whole.
        let was = self.point_places();
        let picked = self.picked();
        let result = f(self);
        if self.editor.doc.in_transaction() {
            self.editor.doc.rollback();
        }
        let n = (self.editor.history.recorded() - before) as usize;
        match result {
            Ok(mut v) => {
                self.editor.history.squash_last(n, label);
                self.editor.sync();
                let fills = self.fill_changes();
                // What the edit had to say (relations a trim took off, …), left for the
                // window too.
                let notice = self
                    .editor
                    .out
                    .notice
                    .clone()
                    .filter(|n| notice_before.as_ref() != Some(n))
                    .or_else(|| {
                        let info = self.editor.out.info.clone();
                        info.filter(|n| info_before.as_ref() != Some(n))
                    });
                if let Some(o) = v.as_object_mut() {
                    if !fills.is_empty() {
                        o.insert("fills".into(), Value::Array(fills));
                    }
                    if let Some(notice) = notice {
                        o.insert("notice".into(), json!(notice));
                    }
                    // (A move asked for is no surprise.)
                    if !label.ends_with("transform")
                        && !label.ends_with("batch")
                        && let Some(by) = self.shifted_whole(&was)
                    {
                        o.insert(
                            "sketch_moved".into(),
                            json!({
                                "by": args::pt(by),
                                "note": "nothing pins the sketch in place, and this edit moved what was already drawn, all together, by that much: texts, fills' seeds and anything placed by coordinates are where they were. Fix a point (add_relations fix) to keep the sketch where it is, or undo",
                            }),
                        );
                    }
                    o.insert("sketch".into(), self.status());
                }
                Ok(v)
            }
            Err(e) => {
                let ed = &mut self.editor;
                ed.history.discard_last(n, &mut ed.doc);
                ed.out.notice = None;
                ed.out.info = None;
                ed.out.fill_changes.clear();
                picked.put_back(ed);
                ed.sync();
                Err(format!("{e} (nothing was changed)"))
            }
        }
    }

    /// What the step's edits did to fills beyond following their outlines (taken).
    fn fill_changes(&mut self) -> Vec<Value> {
        use drift_edit::fills::FillChange;
        std::mem::take(&mut self.editor.out.fill_changes)
            .into_iter()
            .map(|c| match c {
                FillChange::Divided { id, parts } => json!({
                    "id": id.to_string(),
                    "change": "divided",
                    "areas": parts,
                    "note": "an edit divided its area; it was kept whole and flagged",
                }),
                FillChange::Refound { id, before, after } => json!({
                    "id": id.to_string(),
                    "change": "refound",
                    "area_before_mm2": before.map(args::num),
                    "area_mm2": args::num(after),
                    "note": "it now fills the area around its seed",
                }),
                FillChange::Dropped { id } => json!({
                    "id": id.to_string(),
                    "change": "removed",
                    "note": "curves of its outline were deleted and no area is left around it",
                }),
                FillChange::Merged { id, into } => json!({
                    "id": id.to_string(),
                    "change": "removed",
                    "note": format!("it came to cover the same area as {into}, which kept it"),
                }),
                FillChange::Opened { id } => json!({
                    "id": id.to_string(),
                    "change": "kept",
                    "note": "its shape's outline was cut open and bounds no area: it shows the outline closed straight across the gap until it closes",
                }),
            })
            .collect()
    }

    /// Where each point of the sketch is.
    fn point_places(&self) -> Vec<(drift_core::EntityId, drift_core::DVec2)> {
        let doc = &self.editor.doc;
        doc.iter()
            .filter_map(|(id, e)| match e.kind {
                drift_core::EntityKind::Point(p) => Some((id, p)),
                _ => None,
            })
            .collect()
    }

    /// How far the sketch has moved as a whole since `was`: when nearly all of the points
    /// that were there (nine in ten, and eight at least) have gone the same way by the same
    /// distance, and it is more than a hair.
    fn shifted_whole(
        &self,
        was: &[(drift_core::EntityId, drift_core::DVec2)],
    ) -> Option<drift_core::DVec2> {
        let doc = &self.editor.doc;
        let moves: Vec<drift_core::DVec2> = was
            .iter()
            .filter_map(|(id, p)| Some(doc.point(*id).ok()? - *p))
            .collect();
        if moves.len() < 8 {
            return None;
        }
        // The move most of them made: the median, each way.
        let median = |pick: fn(&drift_core::DVec2) -> f64| {
            let mut v: Vec<f64> = moves.iter().map(pick).collect();
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let by = drift_core::DVec2::new(median(|m| m.x), median(|m| m.y));
        if by.length() < 0.01 {
            return None;
        }
        let near = by.length() * 1e-3 + 1e-6;
        let same = moves.iter().filter(|m| m.distance(by) <= near).count();
        (same * 10 >= moves.len() * 9).then_some(by)
    }

    /// Run `f` with the files it saves held back, for [`Self::write_held`] once all is well
    /// (dropped if `f` fails).
    fn holding_files<T, E>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, E>) -> Result<T, E> {
        self.to_write = Some(Vec::new());
        let result = f(self);
        if result.is_err() {
            self.to_write = None;
        }
        result
    }

    /// Write the files held back.
    fn write_held(&mut self) -> Result<(), String> {
        if self.trying {
            // (Kept, to be written if the user accepts.)
            return Ok(());
        }
        for file in self.to_write.take().unwrap_or_default() {
            file.write()?;
        }
        Ok(())
    }

    /// Several tools in order, as one undo step.
    fn batch(&mut self, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
        let calls = args::array(a, "calls")?;
        let mut results = Vec::with_capacity(calls.len());
        for (i, call) in calls.iter().enumerate() {
            let tool = call
                .get("tool")
                .and_then(Value::as_str)
                .ok_or(format!("calls[{i}] needs a `tool`"))?;
            let empty = json!({});
            let args = call.get("args").unwrap_or(&empty);
            let checked = schema::check(tool, args).and_then(|()| self.run_call(tool, args, image));
            match checked {
                Ok(v) => results.push(json!({ "tool": tool, "result": v })),
                Err(e) => return Err(format!("calls[{i}] ({tool}): {e}")),
            }
        }
        Ok(json!({ "results": results }))
    }

    /// One call within a batch or a script (which can't nest, or start another drawing).
    /// Nor can it save: a file written part way through would keep what a later failure
    /// undoes (#596). (An export inside one is written as it is then, and isn't undone.)
    fn run_call(&mut self, tool: &str, args: &Value, image: &mut Option<Vec<u8>>) -> Res {
        if matches!(
            tool,
            "batch" | "undo" | "redo" | "new_drawing" | "open_drawing"
        ) {
            return Err(format!("`{tool}` can't be used inside a batch or a script"));
        }
        if tool == "save_drawing" {
            return Err(
                "`save_drawing` can't be used inside a batch or a script: save after it, once \
                 it has succeeded"
                    .into(),
            );
        }
        if self.trying && tool == "export" {
            return Err(
                "an export can't be proposed: nothing is written until the user accepts".into(),
            );
        }
        let mut v = self.dispatch(tool, args, image)?;
        if let Some(o) = v.as_object_mut() {
            o.remove("sketch");
        }
        Ok(v)
    }

    fn undo_redo(&mut self, a: &Value, undo: bool) -> Res {
        let steps = args::opt_f64(a, "steps")?.unwrap_or(1.0).max(1.0) as usize;
        let mut done = Vec::new();
        for _ in 0..steps {
            let ed = &mut self.editor;
            let label = if undo {
                ed.history.undo_label()
            } else {
                ed.history.redo_label()
            }
            .map(str::to_owned);
            let ok = if undo { ed.undo() } else { ed.redo() };
            if !ok {
                break;
            }
            done.extend(label);
        }
        self.editor.sync();
        let key = if undo { "undone" } else { "redone" };
        Ok(json!({ key: done, "sketch": self.status() }))
    }

    /// A short summary of the sketch's state, added to every change's result.
    fn status(&self) -> Value {
        let a = self.editor.analysis();
        json!({
            "dof": a.dof,
            "fully_defined": a.dof == Some(0) && a.conflicts.is_empty(),
            "conflicts": a.conflicts.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
            "undo_steps": self.editor.history.undo_depth(),
        })
    }

    /// A painter for laying out annotation text, on a context that never draws.
    fn painter(&mut self) -> eframe::egui::Painter {
        use eframe::egui;
        let ctx = self.ctx.get_or_insert_with(|| {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            // A first frame loads the fonts. Nothing is ever drawn, so the font atlas it
            // makes isn't uploaded anywhere.
            let mut frame = ctx.run_ui(egui::RawInput::default(), |_| {});
            frame.textures_delta.clear();
            ctx
        });
        egui::Painter::new(
            ctx.clone(),
            egui::LayerId::background(),
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1000.0)),
        )
    }

    /// The drawing's name, for titles: its file's stem, or "Drawing".
    fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map_or("Drawing".into(), |s| s.to_string_lossy().into_owned())
    }
}

/// An editor set up as the assistant works: no automatic relations from drawing tools (the
/// tools add their own), and areas picked whether filled or not.
fn new_editor(doc: drift_core::Document) -> Editor {
    let mut ed = Editor::new(doc);
    ed.prefs.pick_any_area = true;
    ed
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod hunt_tests;

#[cfg(test)]
mod text_tests;

#[cfg(test)]
mod sheets_tests;

#[cfg(test)]
mod notes_tests;

#[cfg(test)]
mod annotations_tests;
