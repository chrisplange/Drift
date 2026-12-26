//! Title block templates in the sheet settings (#445): load one from a `.drifttb` file onto
//! the sheet shown, save the sheet's title block as one, and put it on every sheet. The last
//! one loaded is what new sheets start with (Preferences → General clears it).

use std::sync::Arc;

use drift_core::{Sheet, TitleBlockTemplate};

use crate::*;

/// What a template says that Drift doesn't know, in words; `None` if it is all known.
pub(crate) fn unknown_line(unknown: &[String]) -> Option<String> {
    let list: Vec<String> = unknown.iter().map(|u| format!("{{{u}}}")).collect();
    let line = format!("Not known, so shown as written: {}", list.join(", "));
    (!list.is_empty()).then_some(line)
}

impl DriftApp {
    /// Save `t` as a `.drifttb` file, with the drawing's logo.
    pub(crate) fn save_title_block_file(&mut self, t: &TitleBlockTemplate) {
        let logo = self.drawing.editor.doc.logo();
        let text = drift_io::title_blocks::save_title_block(t, Some(logo));
        let stem = match t.name.trim() {
            "" => "Title block",
            n => n,
        };
        let name = format!("{stem}.{}", drift_io::title_blocks::TITLE_BLOCK_EXTENSION);
        self.files.export(
            &name,
            crate::app::sheets_ui::TITLE_BLOCK_FILE,
            text.into_bytes(),
        );
    }

    /// The row under the title block menu: Edit…, Load…, Save…, and On every sheet.
    pub(crate) fn title_block_template_row(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) {
        let project = self.drawing.editor.doc.project().clone();
        let savable = drift_draft::sheet::builtin_template(sheet, &project);
        let template = sheet
            .template
            .clone()
            .filter(|_| sheet.template().is_some());
        let master = self.master_words(sheet);
        let others_differ = master.is_none()
            && template.as_ref().is_some_and(|t| {
                self.drawing
                    .editor
                    .doc
                    .sheets()
                    .any(|(_, s)| s.template() != Some(&**t))
            });
        let (mut edit, mut load, mut save, mut every) = (false, false, false, false);
        theme::row(ui, "Template", |ui| {
            edit =
                ui.add_enabled(savable.is_some(), egui::Button::new("Edit…"))
                    .on_hover_text(match &master {
                        Some((name, on)) => format!("Change {name}'s title block{on}"),
                        None => "Change this sheet's title block: its border, layout and fields"
                            .to_owned(),
                    })
                    .clicked();
            load = ui
                .button("Load…")
                .on_hover_text(match &master {
                    Some((name, on)) => {
                        format!("Load a title block file (.drifttb) into {name}{on}")
                    }
                    None => format!(
                        "Draw this sheet's title block from a template file (.drifttb). It is \
                         kept in the drawing{}.",
                        self.new_sheets_start()
                    ),
                })
                .clicked();
            save = ui
                .add_enabled(savable.is_some(), egui::Button::new("Save…"))
                .on_hover_text(
                    "Save this sheet's title block as a template file (.drifttb), with the \
                     drawing's logo",
                )
                .clicked();
            every = others_differ
                && ui
                    .button("On every sheet")
                    .on_hover_text(
                        "Draw every sheet's title block with this template. Sheets on a master \
                         with another leave it.",
                    )
                    .clicked();
        });
        if let (true, Some(id)) = (edit, self.current_sheet()) {
            self.edit_title_block(id);
        }
        if load {
            self.pick_file(crate::app::document::Picking::TitleBlock);
        }
        if let (true, Some(t)) = (save, savable) {
            self.save_title_block_file(&t);
        }
        if let (true, Some(t)) = (every, template) {
            sheet.set_template(Some(t.clone()));
            self.template_on_every_sheet(t);
        }
    }

    /// What is said of a title block loaded: whether new sheets start with it. Not where they
    /// follow the last sheet's master.
    fn new_sheets_start(&self) -> &'static str {
        let last = self.drawing.editor.doc.sheets().last();
        if last.is_some_and(|(_, s)| s.master.is_some()) {
            ""
        } else {
            ", and new sheets start with it"
        }
    }

    /// Draw every sheet's title block with `t`: one undo step.
    pub(crate) fn template_on_every_sheet(&mut self, t: Arc<TitleBlockTemplate>) {
        let doc = &mut self.drawing.editor.doc;
        let changed: Vec<_> = doc
            .sheets()
            .filter(|(_, s)| s.template() != Some(&*t))
            .map(|(id, s)| {
                let mut s = s.clone();
                s.set_template(Some(t.clone()));
                (id, s)
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        doc.begin();
        for (id, s) in changed {
            doc.set_sheet(id, s);
        }
        self.drawing.editor.commit("Title block on every sheet");
    }

    /// Use a `.drifttb` file's template for the sheet shown, and its logo for the drawing if
    /// it has one: one undo step. New sheets start with the template too.
    pub(crate) fn load_title_block(&mut self, text: &str) -> Result<String, String> {
        let (t, logo) =
            drift_io::title_blocks::load_title_block(text).map_err(|e| e.to_string())?;
        let logo = match logo {
            Some(svg) => Some(drift_draft::logo::parse(&svg).map(|_| svg)?),
            None => None,
        };
        let unknown = t.unknown_tokens(&self.drawing.editor.doc.project().custom);
        let name = t.name.clone();
        let t = Arc::new(t);
        let id = match self.current_sheet() {
            Some(id) => id,
            None => self.add_sheet(),
        };
        let Some(mut sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return Err("there is no sheet to put it on".into());
        };
        // (On a sheet that follows a master, it is the master's.)
        let words = self.master_words(&sheet);
        let master = sheet.master.filter(|_| words.is_some());
        if master.is_none() {
            sheet.set_template(Some(t.clone()));
        }
        let had_logo = logo
            .as_deref()
            .is_none_or(|svg| self.drawing.editor.doc.logo() == svg);
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        if let Some(mut m) = master.and_then(|id| doc.sheet_master(id).cloned()) {
            m.set_template(t.clone());
            // (By the name it has: nothing to refuse.)
            let _ = doc.set_sheet_master(master.unwrap_or_default(), m);
        } else {
            doc.set_sheet(id, sheet);
        }
        if let Some(svg) = &logo {
            doc.set_logo(svg.clone());
        }
        self.drawing.editor.commit("Title block template");
        if let Some(svg) = &logo {
            self.new_drawing.choose_logo(svg, had_logo);
        }
        if master.is_none() {
            self.new_drawing.title_block = Some(t);
        }
        let name = match name.trim() {
            "" => "The template".to_owned(),
            n => n.to_owned(),
        };
        let mut said = match words {
            Some((master, on)) => format!("{name} is now {master}'s title block{on}"),
            None => {
                let starts = self.new_sheets_start();
                format!("{name} is now this sheet's title block{starts}")
            }
        };
        if !unknown.is_empty() {
            let list: Vec<String> = unknown.iter().map(|u| format!("{{{u}}}")).collect();
            said.push_str(&format!(
                " ({} not known: shown as written)",
                list.join(", ")
            ));
        }
        Ok(said)
    }
}
