//! File → Update 3D views…: a drawing's views of a 3D model drawn again from its changed file, in
//! place. The dialog says first what will change and what can't be kept; nothing changes until
//! Update views is clicked, and then it is one undo step. (The work is
//! [`drift_edit::model_views`].)

use std::collections::HashMap;

use drift_core::ModelId;
use drift_edit::model_views::ModelReport;
use drift_io::model::{Model, ModelFile, Redrawn, is_model};

use crate::app::document::Picking;
use crate::app::import_ui::reading;
use crate::app::model_ui::UNITS;
use crate::*;

/// What the picker for a model's changed file takes.
pub(crate) const MODEL_FILE: FileType = FileType {
    name: "3D model (OBJ or STL)",
    extensions: &drift_io::model::EXTENSIONS,
};

/// Where the model files read since Drift was started are, by name and sum: a drawing keeps no
/// folder's name.
#[derive(Default)]
pub(crate) struct ModelPaths(HashMap<(String, u64), FilePath>);

impl ModelPaths {
    pub fn keep(&mut self, file: &ModelFile, path: Option<FilePath>) {
        if let Some(path) = path {
            self.0.insert((file.name.clone(), file.hash), path);
        }
    }

    /// (A browser gives a file's bytes and not where it is: there it is always asked for.)
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn of(&self, name: &str, hash: u64) -> Option<&FilePath> {
        self.0.get(&(name.to_owned(), hash))
    }
}

/// A changed file read, waiting for its dialog.
pub(crate) struct ModelUpdate {
    /// The drawing it is for.
    of: u64,
    pub file: ModelFile,
    path: Option<FilePath>,
    model: Model,
    /// What else the add-on for Blender says of it: the cameras sent as views.
    extras: drift_io::model::Extras,
    /// Which of the drawing's models it is, and the file's unit.
    pub which: ModelId,
    pub unit_mm: f64,
    /// What it comes to, and what that was worked out for.
    plan: Option<(PlannedFor, Result<Plan, String>)>,
}

/// The model, the file's unit, and the drawing's revision.
type PlannedFor = (ModelId, f64, u64);

struct Plan {
    to: Redrawn,
    report: ModelReport,
}

impl ModelUpdate {
    /// What it comes to, once that was worked out.
    #[cfg(test)]
    pub fn report(&self) -> Option<Result<&ModelReport, &str>> {
        let (_, plan) = self.plan.as_ref()?;
        Some(match plan {
            Ok(plan) => Ok(&plan.report),
            Err(e) => Err(e),
        })
    }
}

impl DriftApp {
    /// A model's file with where it is, for the drawing to keep. (A browser gives no place.)
    pub(crate) fn located_file(&self, file: ModelFile, _path: Option<&FilePath>) -> ModelFile {
        #[cfg(not(target_arch = "wasm32"))]
        return self.located(file, _path);
        #[cfg(target_arch = "wasm32")]
        file
    }

    /// The models the drawing has views of, with their files' names.
    fn drawn_models(&self) -> Vec<(ModelId, String)> {
        let doc = &self.drawing.editor.doc;
        // (Those at the drawing's marks follow the file beside it: see `model_follow`.)
        // (What a camera sees, and what is over the plan, are drawn again with these.)
        let own =
            (doc.models()).filter(|(_, m)| !m.at_marks() && m.camera.is_empty() && !m.in_place);
        let drawn = own.filter(|(id, _)| doc.model_is_drawn(*id));
        drawn.map(|(id, m)| (id, m.file.clone())).collect()
    }

    /// Whether there are views to update.
    pub(crate) fn has_model_views(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let follows = self.drawing.model_follow.is_there();
        #[cfg(target_arch = "wasm32")]
        let follows = false;
        self.model_views && (follows || !self.drawn_models().is_empty())
    }

    /// Read the model's file again if it is known where that is, or ask for it.
    pub(crate) fn start_model_update(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.drawing.model_follow.is_there() {
            if self.drawn_models().is_empty() {
                self.update_at_marks_now();
                return;
            }
            // (Those of an imported model come after: its file is asked for.)
            self.update_at_marks_if_behind();
        }
        let what = Picking::Model {
            of: self.drawing.id,
        };
        // The one whose file has changed, or the only one: read from where it was last read
        // here, or where the drawing says it is.
        #[cfg(not(target_arch = "wasm32"))]
        let which = match (self.changed_model(), &self.drawn_models()[..]) {
            (Some((id, _)), _) => Some(id),
            (None, [(id, _)]) => Some(*id),
            _ => None,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(id) = which
            && let Some(path) = self.model_file(id)
        {
            self.picking = Some(what);
            self.files.open_path(&path);
            return;
        }
        self.pick_file(what);
    }

    /// A file chosen for the drawing's views: ask before anything changes.
    pub(crate) fn read_model_update(
        &mut self,
        name: &str,
        path: Option<FilePath>,
        contents: &[u8],
    ) -> Result<(), String> {
        if !is_model(name) {
            return Err("it isn't a 3D model Drift can read (OBJ or STL)".into());
        }
        let models = self.drawn_models();
        let file = self.located_file(ModelFile::new(name, contents), path.as_ref());
        let own = models
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(&file.name));
        let Some((which, _)) = own.or(models.first()) else {
            return Err("the drawing has no views of a 3D model that it can update".into());
        };
        let which = *which;
        let model = reading(|| Model::read(name, contents))?;
        self.model_update = Some(ModelUpdate {
            of: self.drawing.id,
            file,
            path,
            model,
            extras: drift_io::model::Extras::said(contents),
            which,
            unit_mm: self.unit_of(which),
            plan: None,
        });
        Ok(())
    }

    fn unit_of(&self, id: ModelId) -> f64 {
        let doc = &self.drawing.editor.doc;
        doc.model(id).map_or(1.0, |m| m.unit_mm)
    }

    /// What the update comes to: done on a copy of the drawing.
    fn plan_model_update(&self, ask: &ModelUpdate) -> Result<Plan, String> {
        reading(|| {
            let ed = &self.drawing.editor;
            let source = ed.doc.model(ask.which).ok_or("its views are gone")?;
            let to = ask.model.redraw(source, &ask.file, ask.unit_mm)?;
            let report = ed.plan_model_update(ask.which, &to)?;
            Ok(Plan { to, report })
        })
    }

    pub(crate) fn model_update_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.model_update.take() else {
            return;
        };
        let models = self.drawn_models();
        if ask.of != self.drawing.id || !models.iter().any(|(id, _)| *id == ask.which) {
            return;
        }
        let key = (ask.which, ask.unit_mm, self.drawing.editor.doc.revision());
        if ask.plan.as_ref().is_none_or(|(of, _)| *of != key) {
            ask.plan = Some((key, self.plan_model_update(&ask)));
        }
        let source = self.drawing.editor.doc.model(ask.which);
        let (was_file, was_hash) = source.map_or(("", 0), |m| (m.file.as_str(), m.hash));
        let same_file = was_hash == ask.file.hash;
        let mut choice = None;
        let mut other_file = false;
        let (mut which, mut unit_mm) = (ask.which, ask.unit_mm);
        let window = ctx.content_rect().size();
        let modal = egui::Modal::new(egui::Id::new("model_update"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width((window.x - 64.0).clamp(280.0, 460.0));
                theme::dialog_title(ui, "Update 3D views", false);
                let most = (window.y - 150.0).max(80.0);
                let area = egui::ScrollArea::vertical().max_height(most);
                theme::scroll(ui, area, |ui| {
                    ui.label(format!("From {}.", ask.file.name));
                    if models.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label("Views of");
                            model_menu(ui, &models, &mut which);
                        });
                    } else if !was_file.eq_ignore_ascii_case(&ask.file.name) {
                        theme::hint(ui, &format!("The views were drawn from {was_file}."));
                    }
                    ui.horizontal(|ui| {
                        ui.label("File's unit");
                        unit_menu(ui, &mut unit_mm);
                    });
                    match &ask.plan {
                        Some((_, Ok(plan))) => comes_to(ui, plan, same_file),
                        Some((_, Err(e))) => {
                            let red = ui.visuals().error_fg_color;
                            ui.colored_label(red, format!("The views can't be updated: {e}."));
                        }
                        None => {}
                    }
                });
                let report = match &ask.plan {
                    Some((_, Ok(plan))) => Some(&plan.report),
                    _ => None,
                };
                let ready = report.is_some_and(|r| !r.is_nothing());
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                    let go = theme::primary_button("Update views", ui.visuals().dark_mode);
                    if ui.add_enabled(ready, go).clicked() {
                        choice = Some(true);
                    }
                    other_file = ui.button("Another file…").clicked();
                    let lists = report.map(lists).unwrap_or_default();
                    if !lists.is_empty()
                        && ui
                            .button("Copy")
                            .on_hover_text("Copy these lists, to go by afterwards")
                            .clicked()
                    {
                        ui.ctx().copy_text(as_text(&lists));
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if which != ask.which {
            (ask.which, unit_mm) = (which, self.unit_of(which));
        }
        ask.unit_mm = unit_mm;
        if other_file {
            self.pick_file(Picking::Model { of: ask.of });
            return;
        }
        match choice {
            Some(true) => self.finish_model_update(ask, ctx.input(|i| i.time)),
            Some(false) => {}
            None => self.model_update = Some(ask),
        }
    }

    fn finish_model_update(&mut self, ask: ModelUpdate, now: f64) {
        let Some((_, Ok(plan))) = ask.plan else {
            return;
        };
        self.abort_operation();
        let name = ask.file.name.clone();
        let done = reading(|| {
            let ed = &mut self.drawing.editor;
            ed.update_model(ask.which, &plan.to)
        });
        match done {
            Ok(report) => {
                self.model_paths.keep(&ask.file, ask.path);
                let ed = &mut self.drawing.editor;
                let before = ed.history.undo_depth();
                let sighted = reading(|| Ok(ed.update_sights(&ask.model, &ask.file, &ask.extras)));
                if ed.history.undo_depth() > before {
                    ed.history.squash_last(2, "Update 3D views");
                }
                let mut said = format!("Updated the views from {name}: {}", counts(&report));
                said.push_str(&super::model_ui::sights_said(&sighted.unwrap_or_default()));
                if !report.lost.is_empty() {
                    let lost = report.lost.len();
                    said.push_str(&format!(". {lost} on them couldn't be kept"));
                }
                self.set_status(said, false, now);
            }
            Err(e) => {
                self.take_back_views();
                self.set_status(format!("Could not update the views: {e}"), true, now);
            }
        }
    }

    /// After an update that failed: one that panicked has left its step open.
    pub(crate) fn take_back_views(&mut self) {
        let ed = &mut self.drawing.editor;
        if ed.doc.in_transaction() {
            ed.doc.rollback();
            ed.doc.set_constants([]);
            ed.sync();
        }
    }
}

fn model_menu(ui: &mut egui::Ui, models: &[(ModelId, String)], which: &mut ModelId) {
    let name = models.iter().find(|(id, _)| id == which);
    egui::ComboBox::from_id_salt("model_update_which")
        .icon(theme::combo_icon)
        .selected_text(name.map_or("", |(_, n)| n.as_str()))
        .show_ui(ui, |ui| {
            for (id, name) in models {
                ui.selectable_value(which, *id, name);
            }
        });
}

fn unit_menu(ui: &mut egui::Ui, unit_mm: &mut f64) {
    let now = UNITS.iter().find(|(.., mm)| mm == unit_mm);
    let said = now.map_or_else(
        || format!("{unit_mm} mm to one"),
        |(_, name, _)| (*name).to_owned(),
    );
    egui::ComboBox::from_id_salt("model_update_unit")
        .icon(theme::combo_icon)
        .selected_text(said)
        .show_ui(ui, |ui| {
            for (symbol, name, mm) in UNITS {
                ui.selectable_value(unit_mm, mm, format!("{name} ({symbol})"));
            }
        });
}

/// `12 lines changed, 3 new and 2 gone`.
pub(super) fn counts(r: &ModelReport) -> String {
    let lines = if r.changed == 1 { "line" } else { "lines" };
    let mut said = format!("{} {lines} changed", r.changed);
    match (r.added, r.gone) {
        (0, 0) => {}
        (added, 0) => said.push_str(&format!(" and {added} new")),
        (0, gone) => said.push_str(&format!(" and {gone} gone")),
        (added, gone) => said.push_str(&format!(", {added} new and {gone} gone")),
    }
    said
}

/// What there is to say of an update, by what it is about.
pub(super) fn lists(r: &ModelReport) -> Vec<(&'static str, &[String])> {
    let all: [(&str, &[String]); 5] = [
        ("Can't be kept", &r.lost),
        ("Read differently now", &r.reads),
        ("Only measure from now on", &r.released),
        ("Changed by hand", &r.overwritten),
        ("Also", &r.notes),
    ];
    all.into_iter().filter(|(_, l)| !l.is_empty()).collect()
}

fn as_text(lists: &[(&str, &[String])]) -> String {
    let mut text = String::new();
    for (title, lines) in lists {
        text.push_str(&format!("{title}\n"));
        for line in *lines {
            text.push_str(&format!("- {line}\n"));
        }
    }
    text
}

/// More lines than this of one kind aren't shown, only counted. (Copy has them all.)
const MOST_SHOWN: usize = 200;

/// What will become of the drawing.
fn comes_to(ui: &mut egui::Ui, plan: &Plan, same_file: bool) {
    let r = &plan.report;
    let amber = theme::amber(ui.visuals().dark_mode);
    ui.add_space(6.0);
    if (plan.to.scale - 1.0).abs() > 1e-6 {
        ui.colored_label(
            amber,
            format!(
                "The whole model is {} times as large as it was. If it is only in another unit, \
                 choose that above.",
                drift_core::Units::default().format(drift_core::Kind::Number, plan.to.scale)
            ),
        );
    }
    if r.is_nothing() {
        ui.label("The views are up to date.");
    } else {
        if same_file {
            theme::hint(
                ui,
                "The file hasn't changed, but the views aren't what Drift draws of it.",
            );
        }
        let mut said = counts(r);
        said.push('.');
        match r.dimensions_kept {
            0 => {}
            1 => said.push_str(" 1 dimension on them stays."),
            n => said.push_str(&format!(" {n} dimensions on them stay.")),
        }
        ui.label(said);
        if r.lost.is_empty() {
            ui.label("Nothing on them is lost.");
        }
    }
    show_lists(ui, r);
    if r.dimensions_kept > 0 && !r.is_nothing() {
        ui.add_space(6.0);
        theme::hint(
            ui,
            "Drift goes by where lines are. If something is now exactly where another like it \
             was, it can't tell them apart: check the dimensions that matter.",
        );
    }
}

/// All there is to say of an update.
pub(super) fn show_lists(ui: &mut egui::Ui, r: &ModelReport) {
    for (title, lines) in lists(r) {
        theme::section(ui, title);
        for line in lines.iter().take(MOST_SHOWN) {
            ui.horizontal_top(|ui| {
                ui.label("•");
                ui.add(egui::Label::new(line).wrap());
            });
        }
        if lines.len() > MOST_SHOWN {
            ui.label(format!("and {} more", lines.len() - MOST_SHOWN));
        }
    }
}
