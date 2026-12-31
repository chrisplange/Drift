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

use drift_core::{DVec2, ModelId, ModelSource};
use drift_io::model::{Extras, Model, ModelFile, Sight};

use crate::editor::Editor;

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
    /// What on those drawn again couldn't be kept: dimensions and the like.
    pub lost: Vec<String>,
}

impl Sighted {
    pub fn is_nothing(&self) -> bool {
        self.new + self.again == 0 && self.notes.is_empty()
    }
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

/// The file as a sight's record keeps it: with a sum of its own for a camera that was moved since
/// the file was written, so that only the views whose cameras moved are drawn again.
fn file_for(file: &ModelFile, extras: &Extras, sight: &Sight) -> ModelFile {
    let moved = extras.moved.get(&sight.camera);
    ModelFile {
        hash: file.hash ^ moved.filter(|_| !sight.in_place).unwrap_or(&0),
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

    /// Whether any sight the file asks for isn't drawn, or isn't as the file has it now.
    pub fn sights_behind(&self, model: &Model, file: &ModelFile, extras: &Extras) -> bool {
        sights(model, extras)
            .iter()
            .any(|s| match self.sight_record(&file.name, s) {
                Some((_, m)) => m.hash != file_for(file, extras, s).hash || s.changed(m).is_some(),
                None => true,
            })
    }

    /// What of the drawing would be lost by drawing the model where the drawing and the file ask
    /// for it, `at_marks` and as sights, or why it can't be.
    pub fn lost_by_drawing(
        &self,
        model: &Model,
        file: &ModelFile,
        extras: &Extras,
        at_marks: bool,
    ) -> Result<Vec<String>, String> {
        let mut trial = Editor::new(self.doc.clone());
        trial.prefs = self.prefs.clone();
        let mut lost = Vec::new();
        if at_marks {
            lost = trial.update_at_marks(model, file)?.lost;
        }
        lost.extend(trial.update_sights(model, file, extras).lost);
        Ok(lost)
    }

    /// Draw each sight the file asks for: again in place where it was drawn before, and for the
    /// first time where it wasn't. One step; one that can't be drawn is said, and the others are
    /// drawn all the same.
    pub fn update_sights(&mut self, model: &Model, file: &ModelFile, extras: &Extras) -> Sighted {
        self.as_one_step(LABEL, |ed| ed.draw_sights(model, file, extras))
    }

    fn draw_sights(&mut self, model: &Model, file: &ModelFile, extras: &Extras) -> Sighted {
        let mut done = Sighted::default();
        for sight in sights(model, extras) {
            let file = &file_for(file, extras, &sight);
            let known = self.sight_record(&file.name, &sight);
            let known = known.map(|(id, m)| (id, m.clone()));
            let drawn = match known {
                Some((_, old)) if old.hash == file.hash && sight.changed(&old).is_none() => {
                    continue;
                }
                Some((id, old)) => {
                    let from = sight.changed(&old).unwrap_or(old);
                    let to = model.redraw_framed(&from, file, from.unit_mm, sight.frame.as_ref());
                    to.and_then(|to| self.update_model(id, &to)).map(|report| {
                        done.lost.extend(report.lost);
                        false
                    })
                }
                None => model.first_sight(file, METER, &sight).and_then(|mut to| {
                    if sight.in_place {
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
                    self.put_model_views(None, &to).map(|_| true)
                }),
            };
            match drawn {
                Ok(true) => done.new += 1,
                Ok(false) => done.again += 1,
                Err(why) => done.notes.push(format!("{}: {why}", name_of(&sight))),
            }
        }
        done
    }
}
