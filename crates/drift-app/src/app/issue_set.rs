//! Exporting a set of sheets, a file for each: what each is called, the folder they go in, and
//! asking before any there are written over.

use std::collections::BTreeSet;

use drift_core::{Sheet, SheetId};
use drift_draft::page::Drawing;
use eframe::egui;

use crate::app::sheets_ui::{AI_FILE, Output, PDF_FILE, SVG_FILE};
use crate::sheet_notes::SheetFields;
use crate::*;

/// What sheets' files are called until the drawing says: the number and the name.
pub(crate) const FILE_NAMES: &str = "{number} {name}";
/// The longest a file's name is, before its extension (bytes: a file system's limit is 255, and
/// writing one takes a few more).
const LONGEST: usize = 180;

/// Files made and waiting for a folder.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileSet {
    /// Each with its name, extension and all.
    pub(crate) files: Vec<(String, Vec<u8>)>,
    /// The folder picked, while it is asked whether what is in it is to be replaced.
    pub(crate) folder: Option<std::path::PathBuf>,
}

/// The names of the files `pattern` makes for `sheets`, without extensions: what a file can't
/// be called written another way, a blank one by the sheet's place, and no two alike (whatever
/// their case).
pub(crate) fn file_names(
    doc: &drift_core::Document,
    pattern: &str,
    sheets: &[SheetId],
) -> Vec<String> {
    let pattern = match pattern.trim() {
        "" => FILE_NAMES,
        p => p,
    };
    let mut taken = BTreeSet::new();
    let name = |id: &SheetId| {
        let sheet: &Sheet = doc.sheet(*id)?;
        let filled = SheetFields::at(doc, sheet, *id).fill_cell(pattern);
        // (Dots at the end of a file's name aren't kept: there may be nothing else of it.)
        let filled = match filled.trim().trim_end_matches(['.', ' ']) {
            "" => {
                let place = doc.sheets().position(|(s, _)| s == *id).unwrap_or(0);
                format!("Sheet {}", place + 1)
            }
            f => f.to_owned(),
        };
        let mut name = drift_edit::block_files::file_name(&filled);
        while name.len() > LONGEST {
            name.pop();
        }
        Some(name.trim_end_matches(['.', ' ']).to_owned())
    };
    let names: Vec<String> = sheets.iter().filter_map(name).collect();
    names
        .into_iter()
        .map(|name| {
            let mut free = name.clone();
            let mut n = 2;
            while !taken.insert(free.to_uppercase().to_lowercase()) {
                free = format!("{name} ({n})");
                n += 1;
            }
            free
        })
        .collect()
}

/// Which file `path` is on its disk, by whatever name it is called; `None` if there is none.
#[cfg(unix)]
fn which_file(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// Which file `path` is on its disk, by whatever name it is called; `None` if there is none.
#[cfg(all(not(unix), not(target_arch = "wasm32")))]
fn which_file(path: &std::path::Path) -> Option<std::path::PathBuf> {
    std::fs::canonicalize(path).ok()
}

impl DriftApp {
    /// The sheets the output dialog is ticked for, in order.
    pub(crate) fn chosen_sheets(&self) -> Vec<SheetId> {
        let left_out = &self.drawing.pdf_left_out;
        let sheets = self.drawing.editor.doc.sheets().map(|(id, _)| id);
        sheets.filter(|id| !left_out.contains(id)).collect()
    }

    /// Open the dialog that chooses the sheets, ticked as the drawing keeps them.
    pub(crate) fn open_output_dialog(&mut self, kind: Output) {
        self.drawing.output_dialog = Some(kind);
        self.refill_output_dialog();
        self.fill_file_names();
    }

    /// The dialog's pattern of names as the drawing has it.
    pub(crate) fn fill_file_names(&mut self) {
        let names = &self.drawing.editor.doc.project().file_names;
        let names = if names.is_empty() { FILE_NAMES } else { names };
        self.drawing.output_names = names.to_owned();
    }

    /// The dialog's pattern of names as the drawing's is, if a step made it another than `was`.
    pub(crate) fn follow_file_names(&mut self, was: &str) {
        let now = &self.drawing.editor.doc.project().file_names;
        if now != was {
            let now = if now.is_empty() { FILE_NAMES } else { now };
            self.drawing.output_names = now.to_owned();
        }
    }

    /// The dialog's ticks as the drawing's sheets say (it was opened, or a step was undone
    /// under it).
    pub(crate) fn refill_output_dialog(&mut self) {
        let sheets = self.drawing.editor.doc.sheets();
        let out = sheets.filter(|(_, s)| !s.exported).map(|(id, _)| id);
        self.drawing.pdf_left_out = out.collect();
        self.drawing.output_once = false;
    }

    /// Keep in the drawing what the dialog was set to: the sheets ticked, unless they were
    /// picked for this once, and the pattern of the files' names. One undo step, if either
    /// changed.
    pub(crate) fn keep_output_choice(&mut self) {
        let left_out = self.drawing.pdf_left_out.clone();
        let once = self.drawing.output_once;
        let doc = &self.drawing.editor.doc;
        let sheets: Vec<(SheetId, Sheet)> = doc
            .sheets()
            .filter(|(id, s)| !once && s.exported == left_out.contains(id))
            .map(|(id, s)| (id, s.clone()))
            .collect();
        let pattern = match self.drawing.output_names.trim() {
            FILE_NAMES => "",
            p => p,
        };
        let mut project = doc.project().clone();
        let renamed = project.file_names != pattern;
        if sheets.is_empty() && !renamed {
            return;
        }
        project.file_names = pattern.to_owned();
        let label = if sheets.is_empty() {
            "Names of exported files"
        } else {
            "Sheets to export"
        };
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        for (id, mut s) in sheets {
            s.exported = !s.exported;
            doc.set_sheet(id, s);
        }
        doc.set_project(project);
        self.drawing.editor.commit(label);
    }

    /// `sheets` as pages, each with its place in the whole set.
    fn pages_of(
        &mut self,
        painter: &egui::Painter,
        sheets: &[SheetId],
        kind: Output,
    ) -> Vec<Drawing> {
        let all: Vec<SheetId> = self.drawing.editor.doc.sheets().map(|(id, _)| id).collect();
        let pages = self.pages_for(painter, kind == Output::Ai);
        let pages = all.into_iter().zip(pages);
        let chosen = pages.filter(|(id, _)| sheets.contains(id));
        chosen.map(|(_, page)| page).collect()
    }

    /// A file for each of `sheets`: its name, and what is in it.
    pub(crate) fn sheet_files(
        &mut self,
        painter: &egui::Painter,
        sheets: &[SheetId],
        kind: Output,
    ) -> Vec<(String, Vec<u8>)> {
        let doc = &self.drawing.editor.doc;
        let names = file_names(doc, &doc.project().file_names, sheets);
        let pages = self.pages_of(painter, sheets, kind);
        let several = pages.len() > 1;
        let mut said = Vec::new();
        let mut files = Vec::new();
        for (name, page) in names.into_iter().zip(pages) {
            files.push(match kind {
                Output::Svg => (
                    format!("{name}.svg"),
                    drift_io::svg::write(&page).into_bytes(),
                ),
                Output::Ai => match drift_io::ai::write(&page) {
                    Ok((bytes, note)) => {
                        let of = |note| match several {
                            true => format!("{name}: {note}"),
                            false => note,
                        };
                        said.extend(note.map(of));
                        (format!("{name}.ai"), bytes)
                    }
                    Err(e) => {
                        said.push(format!("Couldn't export {name}: {e}"));
                        continue;
                    }
                },
                Output::Pdf | Output::Print => {
                    let title = page
                        .sheet
                        .as_ref()
                        .map_or(String::new(), |s| s.title.clone());
                    (format!("{name}.pdf"), drift_io::pdf::write(&[page], &title))
                }
            });
        }
        self.export_note = (!said.is_empty()).then(|| said.join(". "));
        if files.is_empty() && self.export_note.is_some() {
            self.status_next = self.export_note.take();
        }
        files
    }

    /// Export the sheets ticked, a file each: one is saved as any export is, several go in a
    /// folder (in a browser, in one .zip).
    pub(crate) fn export_set(&mut self, painter: &egui::Painter, kind: Output) {
        let sheets = self.chosen_sheets();
        let mut files = self.sheet_files(painter, &sheets, kind);
        let file = match kind {
            Output::Svg => SVG_FILE,
            Output::Ai => AI_FILE,
            Output::Pdf | Output::Print => PDF_FILE,
        };
        if files.len() < 2 {
            if let Some((name, bytes)) = files.pop() {
                self.files.export(&name, file, bytes);
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let folder = None;
            self.file_set = Some(FileSet { files, folder });
            self.pick_folder(crate::app::document::FolderFor::Set);
        }
        #[cfg(target_arch = "wasm32")]
        {
            const ZIP_FILE: drift_platform::FileType = drift_platform::FileType {
                name: "ZIP",
                extensions: &["zip"],
            };
            match drift_io::zip::write(&files) {
                Some(zip) => {
                    let name = format!("{}.zip", self.file_stem());
                    self.files.export(&name, ZIP_FILE, zip);
                }
                None => self.status_next = Some("Too much for one file: export fewer".into()),
            }
        }
    }

    /// The folder for the files waiting was picked: they are written, or if some are there
    /// already it is asked first.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn put_file_set(&mut self, folder: std::path::PathBuf, now: f64) {
        let Some(set) = &mut self.file_set else {
            return;
        };
        let there = set.files.iter().any(|(n, _)| folder.join(n).exists());
        set.folder = Some(folder);
        if !there {
            self.write_file_set(now);
        }
    }

    /// Write the files waiting into the folder picked for them.
    #[cfg(not(target_arch = "wasm32"))]
    fn write_file_set(&mut self, now: f64) {
        let Some(FileSet {
            files,
            folder: Some(folder),
        }) = self.file_set.take()
        else {
            return;
        };
        let note = self.export_note.take();
        let all = files.len();
        let mut failed: Vec<(&str, std::io::Error)> = Vec::new();
        let mut written = Vec::new();
        for (name, bytes) in &files {
            let none = drift_platform::Backup::None;
            // (Two names Drift tells apart may be one to the disk, as an accent written two
            // ways is to a Mac's: the second isn't written over the first.)
            let mut path = folder.join(name);
            let mut n = 2;
            while which_file(&path).is_some_and(|f| written.contains(&f)) {
                let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
                path = folder.join(format!("{stem} ({n}).{ending}"));
                n += 1;
            }
            match drift_platform::write_atomic(&path, bytes, none) {
                Ok(()) => written.extend(which_file(&path)),
                Err(e) => failed.push((name, e)),
            }
        }
        // (Every one is tried: the one a viewer holds open doesn't stop the rest.)
        let said = match failed.first() {
            None => format!("Exported {all} files to {}", folder.display()),
            Some((name, e)) => {
                let more = match failed.len() {
                    1 => String::new(),
                    n => format!(" and {} more", n - 1),
                };
                let written = all - failed.len();
                format!(
                    "Exported {written} of {all} files: {name}{more} could not be written ({e})"
                )
            }
        };
        let said = match note {
            Some(note) => format!("{said}. {note}"),
            None => said,
        };
        self.set_status(said, !failed.is_empty(), now);
        self.block_folders.rescan();
    }

    /// Some of the files are in the folder already: replace them, or write nothing.
    pub(crate) fn replace_files_prompt(&mut self, ctx: &egui::Context) {
        let Some(FileSet {
            files,
            folder: Some(folder),
        }) = &self.file_set
        else {
            return;
        };
        let there = files.iter().filter(|(n, _)| folder.join(n).exists());
        let there: Vec<&str> = there.map(|(n, _)| n.as_str()).collect();
        let title = match there.len() {
            1 => format!("Replace {}?", there[0]),
            n => format!("Replace {n} files?"),
        };
        let text = format!(
            "{} already in {}.",
            if there.len() == 1 {
                "It is"
            } else {
                "They are"
            },
            folder.display()
        );
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::new("replace_files"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                theme::dialog_title(ui, &title, false);
                ui.label(text);
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                    let dark = ui.visuals().dark_mode;
                    if ui.add(theme::primary_button("Replace", dark)).clicked() {
                        choice = Some(true);
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        match choice {
            #[cfg(not(target_arch = "wasm32"))]
            Some(true) => self.write_file_set(ctx.input(|i| i.time)),
            Some(_) => {
                self.file_set = None;
                self.export_note = None;
            }
            None => {}
        }
    }
}
