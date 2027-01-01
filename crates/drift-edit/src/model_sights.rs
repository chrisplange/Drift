//! Views of a model that its file asks for besides those an import sets out or a mark cuts:
//! what each orthographic camera sent from Blender sees, and, of a plan's model, what was built
//! in Blender from above, over the plan itself (the plan has no lines for that, and a section or
//! an elevation never shows it there).
//!
//! Each is a record of its own with one view ([`drift_core::ModelSource::camera`],
//! [`drift_core::ModelSource::in_place`]), so it is drawn again in place as any view of a model
//! is, and what is dimensioned on it stays. A camera's view goes beside the drawing with a view
//! round it, named as the camera is; what goes over the plan is where the model has it, at full
//! size, with no view of its own.

use std::collections::BTreeSet;

use drift_core::{DVec2, ModelId, ModelSource};
use drift_io::model::{Extras, Model, ModelFile, Redrawn, Sight};

use crate::editor::Editor;
use crate::model_views::ModelReport;

/// Millimeters to one unit of the file the add-on writes.
const METER: f64 = 1000.0;

/// What the step is called.
const LABEL: &str = "Update 3D views";

/// What over the plan is called where there is something to say of it.
const OVER_PLAN: &str = "What was added in Blender, in the plan";

/// What [`Editor::update_sights`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sighted {
    /// How many were drawn for the first time, and how many again.
    pub new: usize,
    pub again: usize,
    /// Why one wasn't, by its name.
    pub notes: Vec<String>,
    /// The cameras of those, and how each stood ([`SightJob::state`]).
    pub undrawn: Vec<(String, u64)>,
    /// What it did to what is on those drawn again.
    pub report: ModelReport,
}

impl Sighted {
    pub fn is_nothing(&self) -> bool {
        self.new + self.again == 0 && self.notes.is_empty()
    }
}

/// Which sights aren't as the file has them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SightsBehind {
    /// The model itself has changed since one was drawn, or one of its own was never drawn.
    pub model: bool,
    /// The cameras that were moved, or sent as views, since the model was sent, and how each
    /// stands now ([`SightJob::state`]).
    pub cameras: Vec<(String, u64)>,
}

impl SightsBehind {
    pub fn any(&self) -> bool {
        self.model || !self.cameras.is_empty()
    }
}

/// One sight to draw, apart from the drawing: that takes a while for a big model, and can be done
/// on another thread.
pub struct SightJob {
    sight: Sight,
    file: ModelFile,
    known: Option<(ModelId, ModelSource)>,
}

impl SightJob {
    /// The camera's name; "" for what goes over the plan.
    pub fn camera(&self) -> &str {
        &self.sight.camera
    }

    /// What tells how the camera stands, and in which file, from any other.
    pub fn state(&self) -> u64 {
        self.file.hash
    }

    pub fn draw(self, model: &Model) -> SightDrawn {
        let to = match &self.known {
            Some((_, old)) => {
                let from = self.sight.changed(old).unwrap_or_else(|| old.clone());
                model.redraw_framed(&from, &self.file, from.unit_mm, self.sight.frame.as_ref())
            }
            None => model.first_sight(&self.file, METER, &self.sight),
        };
        SightDrawn { job: self, to }
    }
}

/// It drawn, to be [put](Editor::put_sight) in the drawing.
pub struct SightDrawn {
    pub job: SightJob,
    to: Result<Redrawn, String>,
}

/// What became of one.
#[derive(Clone, Debug, PartialEq)]
pub enum PutSight {
    New,
    Again(ModelReport),
    /// Left as it is: what is on it would be lost, or changed, as this says.
    Held(Vec<String>),
    /// Its record isn't what it was drawn from any more: it is to be drawn again.
    Stale,
}

/// The sights a model's file asks for: each camera, and what a plan's model has besides the
/// drawing's own, if it has any.
pub fn sights(model: &Model, extras: &Extras) -> Vec<Sight> {
    let mut all: Vec<Sight> = extras.cameras.iter().map(Sight::of).collect();
    let added = model.parts.iter().any(|p| !extras.own.contains(p));
    if extras.plan && added {
        all.push(Sight::over_plan(&extras.own));
    }
    all
}

fn name_of(sight: &Sight) -> &str {
    if sight.in_place {
        OVER_PLAN
    } else {
        &sight.camera
    }
}

/// What of a sum is the file's. The rest tells how a moved camera stands: so it shows in a saved
/// drawing too whether a view is of another file, or only of where its camera was.
const OF_FILE: u64 = !0 << 32;

fn same_file(a: u64, b: u64) -> bool {
    (a ^ b) & OF_FILE == 0
}

/// The file as a sight's record keeps it: with a sum of its own for a camera that was moved since
/// the file was written, so that only the views whose cameras moved are drawn again.
fn file_for(file: &ModelFile, extras: &Extras, sight: &Sight) -> ModelFile {
    let moved = extras.moved.get(&sight.camera).filter(|_| !sight.in_place);
    ModelFile {
        hash: file.hash ^ moved.map_or(0, |sum| (sum & !OF_FILE).max(1)),
        ..file.clone()
    }
}

impl Editor {
    /// Do `work`, and make the steps it took one step, called `label`: what one click asked
    /// for is one thing to take back.
    pub fn as_one_step<T>(&mut self, label: &str, work: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.history.undo_depth();
        let out = work(self);
        let steps = self.history.undo_depth().saturating_sub(before);
        if steps > 1 {
            self.history.squash_last(steps, label);
        }
        out
    }

    /// The record of a sight of the file called `file`, if it has been drawn and is still there.
    fn sight_record(&self, file: &str, sight: &Sight) -> Option<(ModelId, &ModelSource)> {
        let doc = &self.doc;
        let mut of_file = doc.models().filter(|(_, m)| m.file == file);
        of_file.find(|(id, m)| sight.is(m) && doc.model_is_drawn(*id))
    }

    /// Which sights the file asks for aren't drawn, or aren't as the file has them now.
    pub fn sights_behind(&self, model: &Model, file: &ModelFile, extras: &Extras) -> SightsBehind {
        let mut behind = SightsBehind::default();
        for s in sights(model, extras) {
            let now = file_for(file, extras, &s).hash;
            let moved = !s.in_place && extras.moved.contains_key(&s.camera);
            let (of_model, of_camera) = match self.sight_record(&file.name, &s) {
                Some((_, m)) if m.hash == now && s.changed(m).is_none() => continue,
                Some((_, m)) if same_file(m.hash, now) => (s.in_place, !s.in_place),
                Some(_) => (true, moved),
                None => {
                    let added = extras.added.contains(&s.camera) && !s.in_place;
                    (!added, added)
                }
            };
            behind.model |= of_model;
            if of_camera {
                behind.cameras.push((s.camera, now));
            }
        }
        behind
    }

    /// The sights to draw so that none is behind: all, or only those of the cameras `only`.
    pub fn sight_jobs(
        &self,
        model: &Model,
        file: &ModelFile,
        extras: &Extras,
        only: Option<&BTreeSet<String>>,
    ) -> Vec<SightJob> {
        let mut jobs = Vec::new();
        for sight in sights(model, extras) {
            if only.is_some_and(|only| sight.in_place || !only.contains(&sight.camera)) {
                continue;
            }
            let file = file_for(file, extras, &sight);
            let known = self.sight_record(&file.name, &sight);
            if known.is_some_and(|(_, m)| m.hash == file.hash && sight.changed(m).is_none()) {
                continue;
            }
            let known = known.map(|(id, m)| (id, m.clone()));
            jobs.push(SightJob { sight, file, known });
        }
        jobs
    }

    /// Put one in the drawing, in one step. `gently`: not where a dimension or anything else on it
    /// would be lost or say something else, or what was changed on it by hand would be undone.
    pub fn put_sight(&mut self, drawn: SightDrawn, gently: bool) -> Result<PutSight, String> {
        let SightDrawn { job, to } = drawn;
        let now = self.sight_record(&job.file.name, &job.sight);
        let same = match (&job.known, now) {
            (Some((id, was)), Some((there, m))) => *id == there && was == m,
            (None, None) => true,
            _ => false,
        };
        if !same {
            return Ok(PutSight::Stale);
        }
        let mut to = to?;
        let Some((id, _)) = job.known else {
            if job.sight.in_place {
                // Where the model has it: its middle is the drawing's own place.
                let middle = to.source.middle * to.source.unit_mm;
                let scale = self.doc.draft_style().scale;
                for now in &mut to.new {
                    now.view.at = DVec2::new(middle.x, middle.y);
                    now.view.scale = scale;
                }
            } else {
                self.set_out(&to.source, &mut to.new);
            }
            return self.put_model_views(None, &to).map(|_| PutSight::New);
        };
        if gently {
            let plan = self.plan_model_update(id, &to)?;
            let all = [plan.lost, plan.reads, plan.released, plan.overwritten].concat();
            if !all.is_empty() {
                return Ok(PutSight::Held(all));
            }
        }
        self.update_model(id, &to).map(PutSight::Again)
    }

    /// What of the drawing would be lost by drawing the model where the drawing and the file ask
    /// for it, `at_marks` and as sights. (What can't be drawn loses nothing.)
    pub fn lost_by_drawing(
        &self,
        model: &Model,
        file: &ModelFile,
        extras: &Extras,
        at_marks: bool,
    ) -> Vec<String> {
        let mut trial = Editor::new(self.doc.clone());
        trial.prefs = self.prefs.clone();
        let mut lost = Vec::new();
        if at_marks {
            lost.extend(
                trial
                    .update_at_marks(model, file)
                    .into_iter()
                    .flat_map(|r| r.lost),
            );
        }
        lost.extend(trial.update_sights(model, file, extras).report.lost);
        lost
    }

    /// Draw each sight the file asks for: again in place where it was drawn before, and for the
    /// first time where it wasn't. One step; one that can't be drawn is said, and the others are
    /// drawn all the same.
    pub fn update_sights(&mut self, model: &Model, file: &ModelFile, extras: &Extras) -> Sighted {
        self.as_one_step(LABEL, |ed| {
            let mut done = Sighted::default();
            for job in ed.sight_jobs(model, file, extras, None) {
                let (name, state) = (name_of(&job.sight).to_owned(), job.state());
                let camera = job.camera().to_owned();
                match ed.put_sight(job.draw(model), false) {
                    Ok(PutSight::New) => done.new += 1,
                    Ok(PutSight::Again(report)) => {
                        done.again += 1;
                        done.report.take(report);
                    }
                    Ok(PutSight::Held(_) | PutSight::Stale) => {}
                    Err(why) => {
                        done.notes.push(format!("{name}: {why}"));
                        done.undrawn.push((camera, state));
                    }
                }
            }
            done
        })
    }
}
