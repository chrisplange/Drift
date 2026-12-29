//! What Drift writes for Blender beside a drawing, as the drawing changes: the profiles file
//! (the blocks marked as Blender profiles) and, while the drawing is linked, the link file
//! (all of it). Both are written on every save too.
//!
//! The files are made on a thread of their own, from a copy of the drawing (which shares
//! everything until one of the two is changed), so a big drawing doesn't hold up a drag.

#[cfg(not(target_arch = "wasm32"))]
use crate::app::document::is_sketch_file;
use crate::*;

/// The files are rewritten at most this often (seconds)…
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const LIVE_S: f64 = 0.1;
/// …and in a big drawing less often: making them (on their own thread) takes at most one part in
/// `WRITING` of the time, and what is done first on the window's (finishing a block being edited,
/// in a copy) one in `COPYING`.
#[cfg(not(target_arch = "wasm32"))]
const WRITING: f64 = 4.0;
#[cfg(not(target_arch = "wasm32"))]
const COPYING: f64 = 20.0;
/// A write that failed is tried again after this long (seconds), then twice as long each time,
/// this many times. Then the next change tries.
#[cfg(not(target_arch = "wasm32"))]
const RETRY_S: f64 = 1.0;
#[cfg(not(target_arch = "wasm32"))]
const TRIES: i32 = 5;

/// A drawing's live files for Blender.
#[derive(Default)]
pub(crate) struct LiveFiles {
    /// The drawing's link file is there, so it is kept up to date.
    linked: bool,
    #[cfg(not(target_arch = "wasm32"))]
    live: Live,
    /// Tests: writing the link file fails, as it does while another program holds it.
    #[cfg(test)]
    pub(crate) held: bool,
}

/// How far they are.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Live {
    /// The drawing's file as they were last looked at: another one starts afresh.
    path: Option<std::path::PathBuf>,
    /// The document revision there is nothing to write for: the files hold it, are being given
    /// it, or needn't be.
    settled: Option<u64>,
    /// The one they were last written from, here.
    holds: Option<u64>,
    /// They were written from changes that aren't saved.
    unsaved: bool,
    /// When they were last begun to be written, and how long after that they may be again.
    began: Option<f64>,
    rest: f64,
    /// How many writes on end have failed.
    failed: i32,
    writing: Option<std::thread::JoinHandle<Wrote>>,
}

/// What a write came to.
#[cfg(not(target_arch = "wasm32"))]
struct Wrote {
    revision: u64,
    /// The link file was still there.
    linked: bool,
    done: bool,
    /// How long it took (s).
    took: f64,
}

#[cfg(not(target_arch = "wasm32"))]
impl LiveFiles {
    fn held(&self) -> bool {
        #[cfg(test)]
        return self.held;
        #[cfg(not(test))]
        false
    }

    /// Wait for the write under way, if there is one.
    pub(crate) fn finish(&mut self) {
        let Some(job) = self.live.writing.take() else {
            return;
        };
        match job.join() {
            Ok(wrote) => {
                self.linked = wrote.linked;
                self.live.rest = self.live.rest.max(wrote.took * WRITING);
                if wrote.done {
                    self.live.holds = Some(wrote.revision);
                    self.live.failed = 0;
                } else {
                    self.live.fail();
                }
            }
            Err(_) => self.live.fail(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Live {
    /// A write failed: another program may have a file open, or the disk be full.
    fn fail(&mut self) {
        self.holds = None;
        self.failed += 1;
        if self.failed <= TRIES {
            self.settled = None;
            self.rest = self.rest.max(RETRY_S * 2f64.powi(self.failed - 1));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for LiveFiles {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Bring the link file of the drawing at `path` up to date (see
/// `drift_io::blender_link::update_beside`).
#[cfg(not(target_arch = "wasm32"))]
fn write_link(path: &std::path::Path, doc: &Document, held: bool) -> std::io::Result<bool> {
    if held {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    drift_io::blender_link::update_beside(path, doc)
}

/// Seconds since Drift started, whether or not its window is being drawn (egui's own time
/// stands still while it isn't).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clock() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

/// Whether any of `files` that is there was last written before the drawing at `path`.
#[cfg(not(target_arch = "wasm32"))]
fn any_older(files: &[std::path::PathBuf], path: &std::path::Path) -> bool {
    let time = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(saved) = time(path) else {
        return false;
    };
    files.iter().filter_map(|f| time(f)).any(|t| t < saved)
}

impl Drawing {
    /// Whether the drawing is linked to Blender.
    pub(crate) fn is_blender_linked(&self) -> bool {
        self.blender.linked
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drawing {
    /// After saving the drawing at `path`: write its files for Blender beside it, or delete
    /// the profiles left from before when no block is a profile now. What to add to
    /// "Saved …".
    pub(crate) fn save_for_blender(&mut self, path: &std::path::Path) -> Result<String, String> {
        use drift_io::{blender_link, profiles};
        // (One under way would go over what is written here.)
        self.blender.finish();
        // Saved as another file: the link is a file beside the old one, and stays there.
        let was = self.blender.live.path.take().filter(|p| p != path);
        let left = was.filter(|_| self.blender.linked);
        if let Some(old) = &left {
            self.unsaved_from(old);
        }
        let revision = self.editor.doc.revision();
        let doc = self.editor.doc_as_saved();
        let profiles = profiles::update_beside(path, doc.blocks());
        let up_to_date = left.is_none()
            && self.blender.live.holds == Some(revision)
            && self.blender.linked
            && blender_link::is_linked(path);
        let linked = if up_to_date {
            Ok(true)
        } else {
            write_link(path, &doc, self.blender.held())
        };
        drop(doc);
        let done = profiles.is_ok() && linked.is_ok();
        self.blender.linked = match &linked {
            Ok(linked) => *linked,
            Err(_) => blender_link::is_linked(path),
        };
        self.blender.live = Live {
            path: Some(path.to_owned()),
            settled: Some(revision),
            holds: Some(revision),
            ..Live::default()
        };
        if !done {
            self.blender.live.fail();
        }
        let profiles = profiles
            .map_err(|e| format!(", but the Blender profiles could not be written: {e}"))?;
        let linked =
            linked.map_err(|e| format!(", but the Blender link could not be updated: {e}"))?;
        if let Some(old) = left.filter(|_| !linked) {
            let old = old.file_name().unwrap_or_default().to_string_lossy();
            return Ok(format!(
                ". Blender still follows {old}: choose Link to Blender to have it follow this one"
            ));
        }
        let plural = |n| if n == 1 { "" } else { "s" };
        Ok(match (profiles, linked) {
            (profiles::Updated::Written(n), false) => {
                format!(" and {n} Blender profile{}", plural(n))
            }
            (profiles::Updated::Written(n), true) => {
                format!(", {n} Blender profile{} and the Blender link", plural(n))
            }
            (profiles::Updated::Removed, linked) => format!(
                "{} (no Blender profiles now: their file is removed)",
                if linked { " and the Blender link" } else { "" }
            ),
            (profiles::Updated::Nothing, true) => " and the Blender link".into(),
            (profiles::Updated::Nothing, false) => String::new(),
        })
    }

    /// The files for Blender beside the drawing at `path` hold changes that won't be saved
    /// there: put them back to what the drawing's own file has.
    fn unsaved_from(&mut self, path: &std::path::Path) {
        use drift_io::{blender_link, profiles};
        if !std::mem::take(&mut self.blender.live.unsaved) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        if let Ok((doc, ..)) = app::document::read_drawing(&text) {
            let _ = profiles::update_beside(path, doc.blocks());
            let _ = blender_link::update_beside(path, &doc);
        }
    }

    /// The drawing is being closed: Blender goes back to it as it was last saved, where it was
    /// shown changes that weren't.
    pub(crate) fn leave_blender(&mut self) {
        self.blender.finish();
        if let Some(path) = self.blender.live.path.take() {
            self.unsaved_from(&path);
        }
    }

    /// Keep the files for Blender in step with the drawing: rewrite them when it has changed,
    /// at most every [`LIVE_S`]. Returns how long to wait before a change still to be written
    /// can go out.
    ///
    /// The profiles file is written while a block is a profile. It is only deleted on saving,
    /// so unmarking the last one by mistake (or undoing its mark) loses nothing in Blender.
    fn keep_blender(&mut self, now: f64) -> Option<f64> {
        use drift_io::{blender_link, profiles};
        let Some(path) = self.file.path.as_deref().filter(|p| is_sketch_file(p)) else {
            if self.blender.live.path.is_some() {
                self.blender = LiveFiles::default();
            }
            return None;
        };
        let revision = self.editor.doc.revision();
        let saved = self.file.clean_revision == Some(revision);
        if self.blender.live.path.as_deref() != Some(path) {
            let beside = [profiles::path_beside(path), blender_link::path_beside(path)];
            // A drawing as its file has it needs nothing written, unless that has changed since
            // they were. (Newer ones may be another window's, with changes not saved yet.)
            let settled = saved && !any_older(&beside, path);
            self.blender.finish();
            self.blender.linked = blender_link::is_linked(path);
            self.blender.live = Live {
                path: Some(path.to_owned()),
                settled: settled.then_some(revision),
                ..Live::default()
            };
        }
        let live = &self.blender.live;
        if live.writing.as_ref().is_some_and(|j| j.is_finished()) {
            // (It may have failed, and have to be tried again.)
            self.blender.finish();
        }
        let live = &self.blender.live;
        if live.settled == Some(revision) {
            return None;
        }
        if live.writing.is_some() {
            return Some(0.02);
        }
        let marked = self.editor.doc.blocks().any(|(_, b)| b.profile);
        if !marked && !self.blender.linked {
            self.blender.live.settled = Some(revision);
            return None;
        }
        let due = live.began.map_or(now, |t| t + live.rest);
        if now < due {
            return Some(due - now);
        }
        let path = path.to_owned();
        let started = std::time::Instant::now();
        let doc = self.editor.doc_as_saved().into_owned();
        let held = self.blender.held();
        let live = &mut self.blender.live;
        live.began = Some(now);
        live.rest = (started.elapsed().as_secs_f64() * COPYING).max(LIVE_S);
        live.settled = Some(revision);
        live.unsaved = !saved;
        let mut linked = self.blender.linked;
        live.writing = std::thread::Builder::new()
            .name("blender link".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let mut done = true;
                // (A value that isn't a number would make them unreadable.)
                if doc.first_non_finite().is_none() {
                    if marked {
                        done = profiles::update_beside(&path, doc.blocks()).is_ok();
                    }
                    if linked {
                        match write_link(&path, &doc, held) {
                            Ok(there) => linked = there,
                            Err(_) => done = false,
                        }
                    }
                }
                if !done
                    && !cfg!(test)
                    && let Some(ctx) = app::document::WAKE.get()
                {
                    // To be tried again, whether or not anything else happens. (Tests share the
                    // window they would wake.)
                    ctx.request_repaint();
                }
                Wrote {
                    revision,
                    linked,
                    done,
                    took: started.elapsed().as_secs_f64(),
                }
            })
            .ok();
        if self.blender.live.writing.is_none() {
            self.blender.live.fail();
        }
        None
    }
}

/// What the status bar's Blender pill is asked to do.
#[cfg(not(target_arch = "wasm32"))]
enum PillAsks {
    Open,
    UpdateViews,
    Stop,
}

impl DriftApp {
    /// The status bar's word on the link to Blender, while the drawing in front is linked: that it
    /// is, or that the model Blender sent back has views to draw. A click has what there is to do
    /// about either, so nobody has to know that the link is under File → Export.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn blender_pill(&mut self, ui: &mut egui::Ui) {
        let linked = self.drawing.is_blender_linked();
        // (An imported model's file, wherever it is from: see `model_watch`.)
        let imported = self.changed_model().is_some();
        if !linked && !imported {
            return;
        }
        let waits = self.model_waits() || imported;
        let has_model = imported || (self.model_views && self.drawing.model_follow.is_there());
        let dark = ui.visuals().dark_mode;
        let (text, color, hover) = if !linked {
            (
                "Model changed",
                theme::amber(dark),
                "The file of a 3D model has changed since its views were drawn. Click for \
                 Update views, which says what will change first",
            )
        } else if waits {
            (
                "Blender model changed",
                theme::amber(dark),
                "The model Blender sent has sections or elevations to draw again. Click for \
                 Update views, and the rest of the link to Blender",
            )
        } else {
            (
                "Linked to Blender",
                theme::accent(dark),
                "Blender follows this drawing as you work. Click to open it in Blender, or to \
                 stop",
            )
        };
        let pill = theme::pill(ui, text, color);
        let click = ui
            .interact(
                pill.rect,
                ui.id().with("blender_link"),
                egui::Sense::click(),
            )
            .on_hover_text(hover);
        click.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
        let mut asked = None;
        egui::Popup::menu(&click).show(|ui| {
            if linked && ui.button("Open in Blender").clicked() {
                asked = Some(PillAsks::Open);
            }
            if has_model && ui.button("Update views").clicked() {
                asked = Some(PillAsks::UpdateViews);
            }
            if linked {
                ui.separator();
                if ui.button("Stop following").clicked() {
                    asked = Some(PillAsks::Stop);
                }
            }
        });
        match asked {
            Some(PillAsks::Open) => self.open_in_blender(),
            Some(PillAsks::UpdateViews) => self.start_model_update(),
            Some(PillAsks::Stop) => self.toggle_blender_link(),
            None => {}
        }
    }

    /// The live link to Blender: keep the files for it up to date, of every drawing that is open
    /// (a change just before another tab was shown still goes out), whether or not the window is
    /// in sight. See `Drawing::keep_blender`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn follow_in_blender(&mut self, ctx: &egui::Context) {
        if let Some(wait) = self.live_blender(clock()) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
    }

    /// Returns how long to wait before a change can go out.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn live_blender(&mut self, now: f64) -> Option<f64> {
        std::iter::once(&mut self.drawing)
            .chain(&mut self.parked)
            .filter_map(|d| d.keep_blender(now))
            .reduce(f64::min)
    }

    /// Drift is closing: see `Drawing::leave_blender`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn leave_blender(&mut self) {
        self.drawing.leave_blender();
        for drawing in &mut self.parked {
            drawing.leave_blender();
        }
    }

    /// Start keeping the link file beside the drawing, which is saved at `path`, if it isn't kept.
    /// Whether it wasn't.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn link_to_blender(&mut self, path: &std::path::Path) -> std::io::Result<bool> {
        use drift_io::blender_link;
        self.drawing.blender.finish();
        // (It may have been deleted by hand.)
        if self.drawing.blender.linked && blender_link::is_linked(path) {
            return Ok(false);
        }
        blender_link::write_beside(path, &self.drawing.editor.doc_as_saved())?;
        self.drawing.blender.linked = true;
        // (What isn't saved goes again if it never is: see `Drawing::leave_blender`.)
        let revision = self.drawing.editor.doc.revision();
        let live = &mut self.drawing.blender.live;
        if live.path.as_deref() != Some(path) {
            *live = Live {
                path: Some(path.to_owned()),
                ..Live::default()
            };
        }
        live.unsaved |= self.drawing.file.clean_revision != Some(revision);
        Ok(true)
    }

    /// Stop keeping the link file beside the drawing at `path`, and delete it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn unlink_from_blender(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        self.drawing.blender.finish();
        drift_io::blender_link::unlink(path)?;
        self.drawing.blender.linked = false;
        Ok(())
    }

    /// File → Export → Link to Blender: start keeping the link file beside the drawing, or
    /// stop, and delete it.
    pub(crate) fn toggle_blender_link(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use drift_io::blender_link;
            let Some(path) = self.drawing.file.path.clone().filter(|p| is_sketch_file(p)) else {
                self.status_error_next =
                    Some("Save the drawing first: the link to Blender is a file beside it".into());
                return;
            };
            self.drawing.blender.finish();
            // (As the menu shows it: the file may have been deleted by hand.)
            let start = !self.drawing.blender.linked;
            let done = if start {
                self.link_to_blender(&path).map(|_| ())
            } else {
                self.unlink_from_blender(&path)
            };
            let name = blender_link::path_beside(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let drawing = drift_platform::file_name(&path);
            match done {
                Ok(()) => {
                    self.status_next = Some(if start {
                        format!(
                            "Linked to Blender: drop {drawing} on Blender\u{2019}s 3D view, or \
                             choose File \u{2192} Import \u{2192} Drift there. It follows the \
                             drawing as you work"
                        )
                    } else {
                        format!(
                            "Blender link stopped: {name} is removed. What Blender made from it \
                             stays there"
                        )
                    });
                }
                Err(e) => {
                    self.status_error_next = Some(format!("Could not change {name}: {e}"));
                }
            }
        }
    }
}
