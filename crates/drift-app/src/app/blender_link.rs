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
/// …and in a big drawing less often: copying the drawing (on the window's thread) takes at most
/// one part in `COPYING` of the time, and making the files (on their own) one in `WRITING`.
#[cfg(not(target_arch = "wasm32"))]
const COPYING: f64 = 20.0;
#[cfg(not(target_arch = "wasm32"))]
const WRITING: f64 = 4.0;

/// A drawing's live files for Blender.
#[derive(Default)]
pub(crate) struct LiveFiles {
    /// The drawing's file as they were last looked at: another one starts afresh.
    #[cfg(not(target_arch = "wasm32"))]
    path: Option<std::path::PathBuf>,
    /// The document revision the files hold, or are being given.
    #[cfg(not(target_arch = "wasm32"))]
    written: Option<u64>,
    /// When they were last begun to be written, and how long after that they may be again.
    #[cfg(not(target_arch = "wasm32"))]
    began: f64,
    #[cfg(not(target_arch = "wasm32"))]
    rest: f64,
    /// The drawing's link file is there, so it is kept up to date.
    linked: bool,
    /// The write under way: whether the drawing was still linked, and how long it took (s).
    #[cfg(not(target_arch = "wasm32"))]
    writing: Option<std::thread::JoinHandle<(bool, f64)>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl LiveFiles {
    /// Wait for the write under way, if there is one.
    pub(crate) fn finish(&mut self) {
        if let Some(job) = self.writing.take()
            && let Ok((linked, took)) = job.join()
        {
            self.linked = linked;
            self.rest = self.rest.max(took * WRITING);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for LiveFiles {
    fn drop(&mut self) {
        self.finish();
    }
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
        let revision = self.editor.doc.revision();
        let doc = self.editor.doc_as_saved();
        let profiles = profiles::update_beside(path, doc.blocks());
        let linked = blender_link::update_beside(path, &doc);
        drop(doc);
        self.blender.linked = linked.as_ref().is_ok_and(|l| *l);
        self.blender.path = Some(path.to_owned());
        self.blender.written = Some(revision);
        let profiles = profiles
            .map_err(|e| format!(", but the Blender profiles could not be written: {e}"))?;
        let linked =
            linked.map_err(|e| format!(", but the Blender link could not be updated: {e}"))?;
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

    /// Keep the files for Blender in step with the drawing: rewrite them when it has changed,
    /// at most every [`LIVE_S`]. Returns how long to wait before a change still to be written
    /// can go out.
    ///
    /// The profiles file is written while a block is a profile. It is only deleted on saving,
    /// so unmarking the last one by mistake (or undoing its mark) loses nothing in Blender.
    fn keep_blender(&mut self, now: f64) -> Option<f64> {
        use drift_io::{blender_link, profiles};
        let Some(path) = self.file.path.as_deref().filter(|p| is_sketch_file(p)) else {
            self.blender = LiveFiles::default();
            return None;
        };
        let revision = self.editor.doc.revision();
        if self.blender.path.as_deref() != Some(path) {
            self.blender.finish();
            let linked = blender_link::is_linked(path);
            // A drawing as its file has it needs no new files, but ones already there may be
            // from changes that were never saved: they are brought back in step.
            let there = linked || profiles::path_beside(path).is_file();
            let saved = self.file.clean_revision == Some(revision);
            self.blender = LiveFiles {
                path: Some(path.to_owned()),
                written: (saved && !there).then_some(revision),
                linked,
                began: f64::NEG_INFINITY,
                rest: 0.0,
                writing: None,
            };
        }
        if self.blender.written == Some(revision) {
            return None;
        }
        if self
            .blender
            .writing
            .as_ref()
            .is_some_and(|j| !j.is_finished())
        {
            return Some(0.02);
        }
        self.blender.finish();
        let marked = self.editor.doc.blocks().any(|(_, b)| b.profile);
        if !marked && !self.blender.linked {
            self.blender.written = Some(revision);
            return None;
        }
        let due = self.blender.began + self.blender.rest;
        if now < due {
            return Some(due - now);
        }
        let path = path.to_owned();
        let started = std::time::Instant::now();
        let doc = self.editor.doc_as_saved().into_owned();
        self.blender.began = now;
        self.blender.rest = (started.elapsed().as_secs_f64() * COPYING).max(LIVE_S);
        self.blender.written = Some(revision);
        let linked = self.blender.linked;
        // A failed write is tried again on the next change, and saving reports it.
        self.blender.writing = std::thread::Builder::new()
            .name("blender link".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let mut linked = linked;
                // (A value that isn't a number would make them unreadable.)
                if doc.first_non_finite().is_none() {
                    if marked {
                        let _ = profiles::update_beside(&path, doc.blocks());
                    }
                    linked = linked && blender_link::update_beside(&path, &doc).unwrap_or(true);
                }
                (linked, started.elapsed().as_secs_f64())
            })
            .ok();
        None
    }
}

impl DriftApp {
    /// The live link to Blender: keep the drawing in front's files for it up to date (see
    /// `Drawing::keep_blender`). Returns how long to wait before a change can go out.
    pub(crate) fn live_blender(&mut self, now: f64) -> Option<f64> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.drawing.keep_blender(now);
        #[cfg(target_arch = "wasm32")]
        {
            let _ = now;
            None
        }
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
            let start = !blender_link::is_linked(&path);
            let done = if start {
                blender_link::write_beside(&path, &self.drawing.editor.doc_as_saved())
            } else {
                blender_link::unlink(&path)
            };
            let name = blender_link::path_beside(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            match done {
                Ok(()) => {
                    self.drawing.blender.linked = start;
                    self.status_next = Some(if start {
                        format!(
                            "Linked to Blender: import {name}, beside the drawing, with the Drift \
                             Profiles add-on. It follows the drawing as you work"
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
