//! The model that comes back from Blender (`Plan.drift-model.obj`, which the add-on keeps beside
//! the drawing) followed: when it changes, or a section or elevation mark does, Drift offers to
//! draw it at the marks again. A notice, never a dialog in the way; and by itself only if
//! Preferences say so, and then only where nothing on the views would be lost. (The work is
//! [`drift_edit::model_marks`].)
//!
//! The file is looked at as linked files are: every couple of seconds, on a thread of its own,
//! which reads it too. What it holds stays in memory, as a mark that is moved has it drawn again.
//! Only where there is a file beside the drawing, so not in a browser.

use std::path::PathBuf;
use std::sync::Arc;

use drift_core::MarkCut;
use drift_edit::model_views::ModelReport;
use drift_io::model::{Model, ModelFile, path_beside};

use crate::app::document::is_sketch_file;
use crate::app::import_ui::reading;
use crate::app::model_ui::SWITCH;
use crate::app::model_update::{counts, lists, show_lists};
use crate::*;

/// How often the file is looked at (seconds).
const EVERY_S: f64 = 2.0;
/// A file larger than this isn't read (bytes): its views would take minutes.
const LARGEST: u64 = 512 * 1024 * 1024;

/// The preference that lets it do so by itself.
pub(crate) const BY_ITSELF: &str = "Update the views from Blender by itself";

/// What there is to draw: the model's sum, and where the marks have it cut.
type Offer = (u64, Vec<MarkCut>);

fn same(a: &Offer, b: &Offer) -> bool {
    let (was, now) = (&a.1, &b.1);
    let one = |(a, b): (&MarkCut, &MarkCut)| (a.mark, a.arm) == (b.mark, b.arm) && a.is_as(b);
    a.0 == b.0 && was.len() == now.len() && was.iter().zip(now).all(one)
}

/// The model beside one drawing, as seen since it was opened here.
#[derive(Default)]
pub(crate) struct ModelFollow {
    /// Where it would be.
    path: Option<PathBuf>,
    /// When it was last written, as last seen.
    time: Option<u64>,
    /// It, read.
    model: Option<(ModelFile, Arc<Model>)>,
    /// What else it says: the cameras sent as views, and which of its objects are the drawing's.
    extras: drift_io::model::Extras,
    /// What the marks ask for, as of a revision of the drawing: worked out once for each.
    behind: Option<(u64, u64, Option<Vec<MarkCut>>)>,
    /// What was offered and answered, or done by itself: undone, it isn't done again.
    settled: Option<Offer>,
    /// What there was to draw where the user undid to: offered, but not done by itself, which
    /// would do again what was undone, and leave nothing to redo.
    undone: Option<Offer>,
    /// Why it wasn't done by itself.
    held: Vec<String>,
    /// What the last update has to say.
    report: Option<ModelReport>,
    looked_at: Option<f64>,
    looking: Option<std::sync::mpsc::Receiver<News>>,
    due: bool,
}

/// What a look found.
struct News {
    path: PathBuf,
    /// None: it isn't there.
    time: Option<u64>,
    /// Read, if it was written since it was last seen.
    read: Option<(ModelFile, Result<Model, String>)>,
    extras: drift_io::model::Extras,
}

/// Look at the file, and read it if it was written since `seen`. (Off the interface's thread.)
fn look(path: PathBuf, seen: Option<u64>, read: bool) -> News {
    let time = drift_platform::version::file_time(&path);
    let changed = read && time.is_some() && time != seen;
    let mut extras = Default::default();
    let read = changed.then(|| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let bytes = match std::fs::metadata(&path) {
            Ok(m) if m.len() > LARGEST => Err("it is too big".to_owned()),
            _ => std::fs::read(&path).map_err(|e| e.to_string()),
        };
        match bytes {
            Ok(bytes) => {
                let model = reading(|| Model::read_beside(&name, &bytes));
                extras = drift_io::model::Extras::said(&bytes);
                (ModelFile::new(&name, &bytes), model)
            }
            Err(e) => (ModelFile::new(&name, &[]), Err(e)),
        }
    });
    News {
        path,
        time,
        read,
        extras,
    }
}

impl ModelFollow {
    /// Whether there is a model to draw.
    pub(crate) fn is_there(&self) -> bool {
        self.model.is_some()
    }

    /// Look again as soon as may be.
    fn look_soon(&mut self) {
        self.due = true;
    }
}

impl DriftApp {
    fn model_beside(&self) -> Option<PathBuf> {
        let path = self.drawing.file.path.as_deref();
        path.filter(|p| is_sketch_file(p)).map(path_beside)
    }

    /// Once a frame, shown or not: see [`Self::model_tick`].
    pub(crate) fn follow_model(&mut self, ctx: &egui::Context) {
        // (Tests look when they mean to, as with linked files.)
        if cfg!(test) {
            return;
        }
        let back = |e: &egui::Event| matches!(e, egui::Event::WindowFocused(true));
        if ctx.input(|i| i.events.iter().any(back)) {
            self.drawing.model_follow.look_soon();
        }
        if let Some(wait) = self.model_tick(super::blender_link::clock()) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.05)));
        }
    }

    /// Take in what a look found, and start the next when it is due. Returns how long until then.
    fn model_tick(&mut self, now: f64) -> Option<f64> {
        let follow = &mut self.drawing.model_follow;
        if let Some(looking) = &follow.looking {
            match looking.try_recv() {
                Ok(news) => {
                    follow.looking = None;
                    self.use_model_news(news);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => follow.looking = None,
            }
        }
        self.update_by_itself();
        let path = self.model_beside();
        let on = self.model_views;
        let follow = &mut self.drawing.model_follow;
        if follow.path != path {
            *follow = ModelFollow {
                path: path.clone(),
                ..Default::default()
            };
        }
        // (While it is off there is only the one thing to say, and that once.)
        let path = path.filter(|_| on || !self.said_model_views_off)?;
        let since = follow.looked_at.map_or(f64::INFINITY, |t| now - t);
        if follow.looking.is_some() {
            return Some(EVERY_S);
        }
        if !follow.due && since < EVERY_S {
            return Some(EVERY_S - since);
        }
        follow.due = false;
        follow.looked_at = Some(now);
        let seen = follow.time;
        let (send, receive) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("blender model".into())
            .spawn(move || {
                let _ = send.send(look(path, seen, on));
                if let Some(ctx) = super::document::WAKE.get() {
                    ctx.request_repaint();
                }
            });
        if spawned.is_ok() {
            follow.looking = Some(receive);
        }
        Some(EVERY_S)
    }

    /// Look at the file now, on this thread.
    #[cfg(test)]
    pub(crate) fn look_at_model_now(&mut self) {
        let path = self.model_beside();
        let follow = &mut self.drawing.model_follow;
        if follow.path != path {
            *follow = ModelFollow {
                path: path.clone(),
                ..Default::default()
            };
        }
        if let Some(path) = path {
            let news = look(path, follow.time, self.model_views);
            self.use_model_news(news);
        }
        self.update_by_itself();
    }

    fn use_model_news(&mut self, news: News) {
        let has_marks = {
            let mut all = self.drawing.editor.doc.annotations();
            all.any(|(_, a)| a.set().is_some())
        };
        let follow = &mut self.drawing.model_follow;
        // (The drawing may have been saved as another since.)
        if follow.path.as_deref() != Some(news.path.as_path()) {
            return;
        }
        if !self.model_views {
            if news.time.is_some() && has_marks && !self.said_model_views_off {
                self.said_model_views_off = true;
                self.status_next = Some(format!(
                    "Blender wrote a model beside this drawing. To have its sections and \
                     elevations drawn, turn on {SWITCH} in Preferences \u{2192} Experimental"
                ));
            }
            return;
        }
        let Some(time) = news.time else {
            // (Gone: what was drawn stays, and there is nothing to offer.)
            (follow.time, follow.model) = (None, None);
            return;
        };
        let Some((file, model)) = news.read else {
            return;
        };
        follow.time = Some(time);
        follow.held.clear();
        match model {
            Ok(model) => {
                let first = follow.model.is_none();
                // (With marks and nothing to offer at them, it would seem not to have come.)
                let why = self.drawing.editor.no_marks_to_draw();
                let ed = &self.drawing.editor;
                let sights = ed.sights_behind(&model, &file, &news.extras);
                follow.extras = news.extras;
                if let Some(why) = why.filter(|_| first && has_marks && !sights) {
                    self.status_next = Some(nothing_to_draw(&file, &why));
                }
                follow.model = Some((file, Arc::new(model)));
            }
            Err(e) => {
                follow.model = None;
                self.status_error_next = Some(format!(
                    "{} can\u{2019}t be used, so nothing was drawn from it: {e}",
                    file.name
                ));
            }
        }
    }

    /// What there is to draw, if the views aren't as the model and the marks have them.
    fn model_behind(&mut self) -> Option<Vec<MarkCut>> {
        if !self.model_views {
            return None;
        }
        let doc = &self.drawing.editor.doc;
        let hash = self.drawing.model_follow.model.as_ref()?.0.hash;
        let revision = doc.revision();
        let known = self.drawing.model_follow.behind.as_ref();
        if let Some((_, _, cuts)) = known.filter(|(r, h, _)| (*r, *h) == (revision, hash)) {
            return cuts.clone();
        }
        // (In the middle of a drag, what the marks ask is still changing.)
        if doc.in_transaction() {
            return None;
        }
        let ed = &self.drawing.editor;
        let follow = &self.drawing.model_follow;
        // (With no mark to draw at, what its cameras see or was added in the plan may be.)
        let sights = (follow.model.as_ref())
            .is_some_and(|(file, model)| ed.sights_behind(model, file, &follow.extras));
        let cuts = ed.marks_behind(hash).or_else(|| sights.then(Vec::new));
        self.drawing.model_follow.behind = Some((revision, hash, cuts.clone()));
        cuts
    }

    /// Whether the model Blender sent has views to draw or redraw (whatever was answered).
    pub(crate) fn model_waits(&mut self) -> bool {
        self.model_behind().is_some()
    }

    /// The same, if it wasn't answered already.
    fn model_offer(&mut self) -> Option<Offer> {
        let cuts = self.model_behind()?;
        let follow = &self.drawing.model_follow;
        let hash = follow.model.as_ref()?.0.hash;
        let offer = (hash, cuts);
        let answered = follow.settled.as_ref().is_some_and(|s| same(s, &offer));
        (!answered).then_some(offer)
    }

    /// Update the views without being asked, if that is what the user wants, and it loses nothing.
    fn update_by_itself(&mut self) {
        if !self.model_by_itself
            || !self.drawing.model_follow.held.is_empty()
            || !self.may_follow_now()
        {
            return;
        }
        let Some(offer) = self.model_offer() else {
            return;
        };
        if self.drawing.editor.history.can_redo() {
            self.drawing.model_follow.undone = Some(offer);
            return;
        }
        if self.is_undone(&offer) {
            return;
        }
        let Some((file, model)) = self.drawing.model_follow.model.clone() else {
            return;
        };
        let ed = &self.drawing.editor;
        let extras = &self.drawing.model_follow.extras;
        match reading(|| ed.lost_by_drawing(&model, &file, extras)) {
            Ok(lost) if lost.is_empty() => self.draw_at_marks(offer),
            // (The notice says so.)
            Ok(lost) => self.drawing.model_follow.held = lost,
            Err(e) => {
                self.drawing.model_follow.settled = Some(offer);
                self.status_error_next = Some(not_drawn(&file, &e));
            }
        }
    }

    fn is_undone(&self, offer: &Offer) -> bool {
        let undone = self.drawing.model_follow.undone.as_ref();
        undone.is_some_and(|u| same(u, offer))
    }

    /// File → Update 3D views, for a drawing whose views are at its marks: whether or not they are
    /// behind, and whatever was answered before.
    pub(crate) fn update_at_marks_now(&mut self) {
        self.drawing.model_follow.settled = None;
        if let Some(offer) = self.model_offer() {
            self.draw_at_marks(offer);
            return;
        }
        let Some((file, model)) = self.drawing.model_follow.model.clone() else {
            return;
        };
        let ed = &self.drawing.editor;
        if let Some(why) = ed.no_marks_to_draw() {
            self.status_next = Some(nothing_to_draw(&file, &why));
            return;
        }
        // (Why a mark got nothing is said again, and what is in the way may be gone by now.)
        if ed.marks_undrawn() {
            match reading(|| ed.plan_at_marks(&model, &file)) {
                Ok(plan) if plan.is_nothing() => self.drawing.model_follow.report = Some(plan),
                Ok(_) => return self.draw_at_marks((file.hash, Vec::new())),
                Err(e) => {
                    self.status_error_next = Some(not_drawn(&file, &e));
                    return;
                }
            }
        }
        self.status_next = Some(format!("The views are as {} has them", file.name));
    }

    /// The same where there is another model's views to go on to: nothing to say if they aren't.
    pub(crate) fn update_at_marks_if_behind(&mut self) {
        if self.model_behind().is_some() {
            self.update_at_marks_now();
        }
    }

    /// Draw the model at the marks, in one step.
    fn draw_at_marks(&mut self, offer: Offer) {
        let Some((file, model)) = self.drawing.model_follow.model.clone() else {
            return;
        };
        self.abort_operation();
        let views = self.drawing.editor.doc.views().count();
        let extras = self.drawing.model_follow.extras.clone();
        let ed = &mut self.drawing.editor;
        // At the marks, where there is one to draw at; then what its cameras see, and what was
        // added in the plan.
        let at_marks = ed.draws_at_marks();
        let (done, sighted) = ed.as_one_step("Update 3D views", |ed| {
            let done = reading(|| match at_marks {
                true => ed.update_at_marks(&model, &file),
                false => Ok(ModelReport::default()),
            });
            let sighted = match &done {
                Ok(_) => reading(|| Ok(ed.update_sights(&model, &file, &extras))),
                Err(_) => Ok(Default::default()),
            };
            (done, sighted.unwrap_or_default())
        });
        let follow = &mut self.drawing.model_follow;
        follow.settled = Some(offer);
        follow.held.clear();
        match done {
            Ok(mut report) => {
                let made = self
                    .drawing
                    .editor
                    .doc
                    .views()
                    .count()
                    .saturating_sub(views);
                let mut said = match made {
                    0 => format!("Updated the views from {}: {}", file.name, counts(&report)),
                    1 => format!("Drew a view of {}, to the right of the drawing", file.name),
                    n => format!(
                        "Drew {n} views of {}, to the right of the drawing",
                        file.name
                    ),
                };
                if !at_marks && !sighted.is_nothing() {
                    said = format!("Drew from {}", file.name);
                }
                said.push_str(&super::model_ui::sights_said(&sighted));
                report.lost.extend(sighted.lost);
                if !report.lost.is_empty() {
                    let lost = report.lost.len();
                    said.push_str(&format!(". {lost} on them couldn't be kept"));
                }
                self.status_next = Some(said);
                let follow = &mut self.drawing.model_follow;
                follow.report = Some(report).filter(|r| !lists(r).is_empty());
            }
            Err(e) => {
                self.take_back_views();
                self.status_error_next = Some(not_drawn(&file, &e));
            }
        }
    }

    /// The notice that offers it, or says what an update couldn't keep, at the bottom right.
    pub(crate) fn model_notice(&mut self, ctx: &egui::Context) {
        if self.modal_open() || self.updates.showing() {
            return;
        }
        let offer = self.model_offer();
        if offer.is_none() && self.drawing.model_follow.report.is_none() {
            return;
        }
        let undone = self.model_by_itself && offer.as_ref().is_some_and(|o| self.is_undone(o));
        let first = !self.drawing.editor.doc.models().any(|(_, m)| m.at_marks());
        let follow = &self.drawing.model_follow;
        let name = follow.model.as_ref().map_or("", |(f, _)| f.name.as_str());
        let room = ctx.content_rect().size();
        let (mut update, mut close) = (false, false);
        egui::Window::new("Model from Blender")
            .id(egui::Id::new("model_notice"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -40.0])
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(340.0_f32.min(room.x - 64.0));
                let most = (room.y * 0.4).max(80.0);
                let Some((_, cuts)) = &offer else {
                    if let Some(report) = &follow.report {
                        ui.heading(match report.is_nothing() {
                            true => "The views are up to date",
                            false => "The views are updated",
                        });
                        let area = egui::ScrollArea::vertical().max_height(most);
                        theme::scroll(ui, area, |ui| show_lists(ui, report));
                    }
                    theme::dialog_buttons(ui, |ui| close = ui.button("Close").clicked());
                    return;
                };
                let (title, said) = if first {
                    ("Sections and elevations from Blender", {
                        let views = match cuts.len() {
                            0 => "what its cameras see, and what was added in the plan,".to_owned(),
                            1 => "a view at the drawing\u{2019}s mark".to_owned(),
                            n => format!("{n} views at the drawing\u{2019}s marks"),
                        };
                        format!("Drift can draw {views} from {name}, beside the drawing.")
                    })
                } else {
                    let why = format!(
                        "The model or the marks have changed since the views were drawn from {name}."
                    );
                    ("The views can be updated", why)
                };
                ui.heading(title);
                ui.add_space(4.0);
                ui.label(said);
                if undone {
                    ui.add_space(4.0);
                    ui.label("Not done by itself after an undo.");
                }
                if !follow.held.is_empty() {
                    ui.add_space(4.0);
                    ui.label("Not done by itself, as these can\u{2019}t be kept:");
                    let area = egui::ScrollArea::vertical().max_height(most);
                    theme::scroll(ui, area, |ui| {
                            for line in &follow.held {
                                ui.label(format!("\u{2022} {line}"));
                            }
                        });
                }
                theme::dialog_buttons(ui, |ui| {
                    close = ui
                        .button("Not now")
                        .on_hover_text("File \u{2192} Update 3D views\u{2026} does it later")
                        .clicked();
                    let go = theme::primary_button("Update views", ui.visuals().dark_mode);
                    update = ui.add(go).clicked();
                });
            });
        match offer {
            Some(offer) if update => {
                let views = self.drawing.editor.doc.views().count();
                self.draw_at_marks(offer);
                if first && self.drawing.editor.doc.views().count() > views {
                    // (They are out of sight else.)
                    self.show_sheet(None);
                    self.drawing.view.fit_target = Some(self.fit_bounds());
                }
            }
            Some(offer) if close => {
                self.drawing.model_follow.settled = Some(offer);
                self.drawing.model_follow.held.clear();
            }
            None if close => self.drawing.model_follow.report = None,
            _ => {}
        }
    }
}

fn nothing_to_draw(file: &ModelFile, why: &str) -> String {
    format!("Nothing is drawn from {}: {why}", file.name)
}

fn not_drawn(file: &ModelFile, why: &str) -> String {
    format!("The views weren\u{2019}t drawn from {}: {why}", file.name)
}
