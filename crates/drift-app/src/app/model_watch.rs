//! Views drawn from an imported 3D model follow its file: the drawing keeps where the file was
//! from its own folder ([`drift_core::ModelSource::relative`]; never the whole path), and Drift
//! remembers where it read a file since it was started. So it looks at it every couple of seconds while the
//! drawing is open, says when it has changed, and File → Update 3D views… (or the status bar)
//! reads it without asking where it is. Nothing is drawn without being asked: the update's own
//! dialog says first what will change.
//!
//! (Views at the drawing's marks follow the model beside the drawing: see `model_follow`.)

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use drift_core::{BlockLink, ModelId, ModelSource};
use drift_io::model::ModelFile;

use crate::app::document::is_sketch_file;
use crate::*;

/// How often the files are looked at (seconds).
const EVERY_S: f64 = 2.0;
/// A file larger than this isn't summed (bytes): its views would take minutes.
const LARGEST: u64 = 512 * 1024 * 1024;

/// A model's file as last looked at: where, when it was written, and the sum of its bytes.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    path: PathBuf,
    time: Option<u64>,
    sum: Option<u64>,
}

/// The files of one drawing's imported models, as seen since it was opened here.
#[derive(Default)]
pub(crate) struct ModelWatch {
    seen: HashMap<ModelId, Seen>,
    /// The changes that were said: each is said once.
    said: HashMap<ModelId, u64>,
    looked_at: Option<f64>,
    looking: Option<std::sync::mpsc::Receiver<Vec<(ModelId, Seen)>>>,
}

/// Look at each file, and sum those written since they were last seen. (Off the interface's
/// thread.)
fn look(asks: Vec<(ModelId, Seen)>) -> Vec<(ModelId, Seen)> {
    let one = |(id, was): (ModelId, Seen)| {
        let time = drift_platform::version::file_time(&was.path);
        if time == was.time && was.sum.is_some() {
            return (id, was);
        }
        let small = std::fs::metadata(&was.path).is_ok_and(|m| m.len() <= LARGEST);
        let bytes = small.then(|| std::fs::read(&was.path).ok()).flatten();
        let sum = bytes.map(|b| BlockLink::sum_of(&b));
        let path = was.path;
        (id, Seen { path, time, sum })
    };
    asks.into_iter().map(one).collect()
}

/// Where the file of a model's record is now: where it was from the drawing's folder (the two
/// may have been moved together). Only a file that is there.
fn file_of(m: &ModelSource, drawing: Option<&Path>) -> Option<PathBuf> {
    let folder = drawing.filter(|p| is_sketch_file(p)).and_then(Path::parent);
    let beside = folder.and_then(|dir| drift_platform::relative::from_folder(dir, &m.relative));
    beside.filter(|p| p.is_file())
}

impl DriftApp {
    /// A model's file just read from `path`, with where that is for the drawing to keep.
    pub(crate) fn located(&self, file: ModelFile, path: Option<&FilePath>) -> ModelFile {
        let Some(path) = path.and_then(|p| std::path::absolute(p).ok()) else {
            return file;
        };
        let drawing = self.drawing.file.path.as_deref();
        let folder = drawing.filter(|p| is_sketch_file(p)).and_then(Path::parent);
        let relative = folder.and_then(|dir| drift_platform::relative::relative_to(&path, dir));
        file.at(&relative.unwrap_or_default())
    }

    /// Where the file of one of the drawing's models is, if it is there: where it was read
    /// since Drift was started, or where the drawing says it is from its folder.
    pub(crate) fn model_file(&self, id: ModelId) -> Option<PathBuf> {
        let m = self.drawing.editor.doc.model(id)?;
        let read = self.model_paths.of(&m.file, m.hash).cloned();
        read.filter(|p| p.is_file())
            .or_else(|| file_of(m, self.drawing.file.path.as_deref()))
    }

    /// The imported models whose files are known, and where.
    fn watched(&self) -> Vec<(ModelId, PathBuf)> {
        let doc = &self.drawing.editor.doc;
        let own = doc
            .models()
            .filter(|(id, m)| !m.at_marks() && doc.model_is_drawn(*id));
        own.filter_map(|(id, _)| Some((id, self.model_file(id)?)))
            .collect()
    }

    /// The first imported model whose file isn't what its views were drawn from any more.
    pub(crate) fn changed_model(&self) -> Option<(ModelId, &Path)> {
        if !self.model_views {
            return None;
        }
        let doc = &self.drawing.editor.doc;
        let mut all: Vec<_> = self.drawing.model_watch.seen.iter().collect();
        all.sort_by_key(|(id, _)| **id);
        all.into_iter().find_map(|(id, seen)| {
            let m = doc.model(*id).filter(|m| !m.at_marks())?;
            let other = seen.sum.is_some_and(|sum| m.hash != 0 && sum != m.hash);
            (other && doc.model_is_drawn(*id)).then_some((*id, seen.path.as_path()))
        })
    }

    /// Once a frame, shown or not: look at the files when that is due.
    pub(crate) fn watch_models(&mut self, ctx: &egui::Context) {
        // (Tests look when they mean to.)
        if cfg!(test) {
            return;
        }
        if let Some(wait) = self.watch_tick(super::blender_link::clock()) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.05)));
        }
    }

    fn watch_tick(&mut self, now: f64) -> Option<f64> {
        if let Some(looking) = &self.drawing.model_watch.looking {
            match looking.try_recv() {
                Ok(news) => {
                    self.drawing.model_watch.looking = None;
                    self.use_watch_news(news);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return Some(EVERY_S),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.drawing.model_watch.looking = None;
                }
            }
        }
        if !self.model_views {
            return None;
        }
        let asks = self.watch_asks();
        if asks.is_empty() {
            return None;
        }
        let watch = &mut self.drawing.model_watch;
        let since = watch.looked_at.map_or(f64::INFINITY, |t| now - t);
        if since < EVERY_S {
            return Some(EVERY_S - since);
        }
        watch.looked_at = Some(now);
        let (send, receive) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("model files".into())
            .spawn(move || {
                let _ = send.send(look(asks));
                if let Some(ctx) = super::document::WAKE.get() {
                    ctx.request_repaint();
                }
            });
        if spawned.is_ok() {
            watch.looking = Some(receive);
        }
        Some(EVERY_S)
    }

    /// What to look at: each watched file, with what was last seen of it there.
    fn watch_asks(&mut self) -> Vec<(ModelId, Seen)> {
        let watched = self.watched();
        let seen = &mut self.drawing.model_watch.seen;
        seen.retain(|id, was| watched.iter().any(|(w, p)| w == id && *p == was.path));
        let ask = |(id, path): (ModelId, PathBuf)| {
            let new = Seen {
                path,
                time: None,
                sum: None,
            };
            (id, seen.get(&id).cloned().unwrap_or(new))
        };
        watched.into_iter().map(ask).collect()
    }

    fn use_watch_news(&mut self, news: Vec<(ModelId, Seen)>) {
        for (id, seen) in news {
            self.drawing.model_watch.seen.insert(id, seen);
        }
        let Some((id, path)) = self.changed_model() else {
            return;
        };
        let name = drift_platform::file_name(path);
        let sum = self.drawing.model_watch.seen[&id].sum.unwrap_or(0);
        if self.drawing.model_watch.said.insert(id, sum) != Some(sum) {
            self.status_next = Some(format!(
                "{name} has changed. Click Model changed in the status bar, or choose File \
                 \u{2192} Update 3D views\u{2026}, to draw its views again"
            ));
        }
    }

    /// Look at the files now, on this thread.
    #[cfg(test)]
    pub(crate) fn look_at_model_files_now(&mut self) {
        let news = look(self.watch_asks());
        self.use_watch_news(news);
    }
}
