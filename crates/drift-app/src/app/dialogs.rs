//! Modal prompts and windows.

use crate::app::document::Confirmed;
use crate::*;
use drift_edit::editor::{EditError, Swap};
use std::collections::HashMap;

/// The windows Esc closes, by their egui ids, frontmost first when egui can't tell.
const WINDOWS: &[&str] = &[
    "unrestored",
    "Licenses",
    "About Drift",
    "Keyboard shortcuts",
    "Solver benchmark",
    "output_sheets",
    "cad_export",
    "save_block",
    "insert_block",
    "replace_block",
    "linked_files",
    "png_export",
    "pdf_placement",
    "import_report",
    "sketch_check",
    "distribute",
    "grid_system",
    "find_replace",
    super::title_block_editor::EDITOR,
    "Drawing settings",
    "Sheet setup",
    "Preferences",
];

/// Those of [`WINDOWS`] that are worked beside the canvas, to look over the drawing and fix
/// it: its tools and keys go on working while they are open.
const BESIDE: &[&str] = &["import_report", "sketch_check"];

/// How long the system's file picker is open before the drawing says it is waiting for it, in
/// seconds: longer than one normally takes to appear.
const PICKER_NOTICE_S: f64 = 2.0;

/// Put the window with the title `id` in front of the others (it may be open behind one).
pub(crate) fn bring_to_front(ctx: &egui::Context, id: &str) {
    ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::new(id)));
}

impl DriftApp {
    /// A modal prompt is up (it takes the keyboard and closes itself on Esc).
    pub(crate) fn modal_open(&self) -> bool {
        self.pending.is_some()
            || self.drawing.editor.out.pending_driven.is_some()
            || self.drawing.swap_prompt.is_some()
            || self.drawing.renaming.is_some()
            || self.drawing.naming_group.is_some()
            || self.drawing.renumber.is_some()
            || self.drawing.confirm_delete_view.is_some()
            || self.drawing.confirm_delete_set
            || self.drawing.views_list.confirm_delete
            || self.drawing.confirm_delete_sheet.is_some()
            || self.drawing.confirm_delete_block.is_some()
            || self.pending_import.is_some()
            || self.pending_model.is_some()
            || self.model_update.is_some()
            || self.dropped.is_some()
            || self.lossy_save_open()
            || self.drawing.changed_save.is_some()
            || self.file_set.as_ref().is_some_and(|s| s.folder.is_some())
            || self.files.picker_open()
    }

    fn lossy_save_open(&self) -> bool {
        self.drawing.lossy_save.is_some()
    }

    /// Saving would leave out things from a newer Drift: ask first. Cancel saves nothing (and
    /// whatever was to follow the save, such as closing, doesn't happen).
    fn lossy_save_prompt(&mut self, ctx: &egui::Context) {
        let Some(as_new) = self.drawing.lossy_save else {
            return;
        };
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::new("lossy_save"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                theme::dialog_title(ui, &format!("Save {}?", self.drawing.file.name), false);
                ui.label(app::document::LOSSY_SAVE);
                ui.label("To keep the file as it is, save to a new file with Save As.");
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                    let dark = ui.visuals().dark_mode;
                    if ui.add(theme::primary_button("Save anyway", dark)).clicked() {
                        choice = Some(true);
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if let Some(save) = choice {
            self.drawing.lossy_save = None;
            if save {
                let confirmed = Confirmed {
                    lossy: true,
                    ..Confirmed::default()
                };
                self.write_file(as_new, confirmed);
            } else {
                self.stop_closing();
            }
        }
    }

    /// Saving would go over what something else has written to the file since: ask first.
    /// Cancel saves nothing (and whatever was to follow the save doesn't happen).
    fn changed_save_prompt(&mut self, ctx: &egui::Context) {
        let Some(lossy) = self.drawing.changed_save else {
            return;
        };
        enum Choice {
            Over,
            SaveAs,
            Cancel,
        }
        let mut choice = None;
        let path = self.drawing.file.path.as_deref();
        let name = path.map_or(self.drawing.file.name.clone(), drift_platform::file_name);
        let modal = egui::Modal::new(egui::Id::new("changed_save"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                theme::dialog_title(ui, &format!("Save over {name}?"), false);
                ui.label(app::document::CHANGED_SAVE);
                ui.label(format!(
                    "Saving over it replaces those changes (kept as {name}.bak until the next \
                     save). To keep both, use Save As."
                ));
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                    if ui.button("Save over it").clicked() {
                        choice = Some(Choice::Over);
                    }
                    let dark = ui.visuals().dark_mode;
                    if ui.add(theme::primary_button("Save As…", dark)).clicked() {
                        choice = Some(Choice::SaveAs);
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        if let Some(choice) = choice {
            self.drawing.changed_save = None;
            let confirmed = Confirmed {
                lossy,
                changed: true,
            };
            match choice {
                Choice::Over => self.write_file(false, confirmed),
                Choice::SaveAs => self.write_file(true, confirmed),
                Choice::Cancel => self.stop_closing(),
            }
        }
    }

    /// Whether a window is open over the canvas, by its id in [`WINDOWS`].
    fn window_open(&self, id: &str) -> bool {
        match id {
            "unrestored" => self.unrestored.is_some(),
            "Licenses" => self.show_licences,
            "About Drift" => self.show_about,
            "Keyboard shortcuts" => self.show_shortcuts,
            "Solver benchmark" => self.benchmark.is_some(),
            "output_sheets" => self.drawing.output_dialog.is_some(),
            "cad_export" => self.cad_dialog,
            "save_block" => self.save_block.is_some(),
            "insert_block" => self.insert_block.is_some(),
            "replace_block" => self.replace_block.is_some(),
            "linked_files" => self.show_linked_files,
            "png_export" => self.png_dialog.is_some(),
            "pdf_placement" => self.pdf_place_dialog.is_some(),
            "import_report" => self.drawing.import_report.is_some(),
            "sketch_check" => self.drawing.sketch_check.is_some(),
            "distribute" => self.drawing.distribute.is_open(),
            "grid_system" => self.drawing.grid_ui.is_open(),
            "find_replace" => self.drawing.find.is_open(),
            "Drawing settings" => self.show_drawing_settings,
            super::title_block_editor::EDITOR => self.drawing.title_block_editor.is_some(),
            "Sheet setup" => self.show_sheet_setup,
            "Preferences" => self.show_settings,
            _ => false,
        }
    }

    fn close_window(&mut self, id: &str) {
        match id {
            "unrestored" => self.unrestored = None,
            "Licenses" => self.show_licences = false,
            "About Drift" => self.show_about = false,
            "Keyboard shortcuts" => self.show_shortcuts = false,
            "Solver benchmark" => self.benchmark = None,
            "output_sheets" => self.drawing.output_dialog = None,
            "cad_export" => self.cad_dialog = false,
            "save_block" => self.save_block = None,
            "insert_block" => self.insert_block = None,
            "replace_block" => self.replace_block = None,
            "linked_files" => {
                self.show_linked_files = false;
                self.link_review = None;
            }
            "png_export" => self.png_dialog = None,
            "pdf_placement" => self.pdf_place_dialog = None,
            "import_report" => self.drawing.import_report = None,
            "sketch_check" => self.drawing.sketch_check = None,
            "distribute" => self.drawing.distribute.close(),
            "grid_system" => self.drawing.grid_ui.close(),
            "find_replace" => self.drawing.find.close(),
            "Drawing settings" => self.show_drawing_settings = false,
            super::title_block_editor::EDITOR => {
                // (With changes made, it asks first.)
                self.drawing.title_block_editor.take_if(|e| e.may_close());
            }
            "Sheet setup" => {
                self.show_sheet_setup = false;
                self.drawing.sheets_list.setup = false;
            }
            "Preferences" => self.show_settings = false,
            _ => {}
        }
    }

    /// A dialog or window is open: the canvas's keys wait until it is closed. (Not for those
    /// in [`BESIDE`].)
    pub(crate) fn any_dialog_open(&self) -> bool {
        self.modal_open()
            || WINDOWS
                .iter()
                .any(|id| !BESIDE.contains(id) && self.window_open(id))
    }

    /// The canvas has something Esc would end first: a tool in hand or at work, or something
    /// being typed or chosen over it.
    fn canvas_takes_escape(&self, ctx: &egui::Context) -> bool {
        self.tool.is_busy()
            || self.tool.kind() != ToolKind::Select
            || self.matching_properties()
            || self.drawing.typing.is_some()
            || self.palette.is_some()
            || self.pie.is_some()
            || ctx.text_edit_focused()
            || self.text_was_focused
    }

    /// A window is open that isn't modal, and is kept by the app though it is about the drawing
    /// in front: with another in front, it would export, or put a block in, that one.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn window_on_front_open(&self) -> bool {
        [
            "cad_export",
            "png_export",
            "pdf_placement",
            "save_block",
            "insert_block",
            "replace_block",
        ]
        .iter()
        .any(|id| self.window_open(id))
    }

    /// Sheet setup is the only window open. It is used beside the sheet, which shows each
    /// change as it is made, so undo and redo go on working (other windows hold them back).
    pub(crate) fn only_sheet_setup_open(&self) -> bool {
        self.show_sheet_setup
            && !self.modal_open()
            && WINDOWS
                .iter()
                .all(|id| *id == "Sheet setup" || BESIDE.contains(id) || !self.window_open(id))
    }

    /// Open Drawing settings, in front of any other window.
    pub(crate) fn open_drawing_settings(&mut self, ctx: &egui::Context) {
        self.show_drawing_settings = true;
        bring_to_front(ctx, "Drawing settings");
    }

    /// Open Drawing settings on one of its pages.
    pub(crate) fn open_drawing_settings_at(
        &mut self,
        ctx: &egui::Context,
        page: crate::app::start_ui::DrawingPage,
    ) {
        use crate::app::start_ui::DrawingPage;
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(DrawingPage::KEY), page));
        self.open_drawing_settings(ctx);
    }

    /// Open Sheet setup for the sheet on the canvas, in front of any other window.
    pub(crate) fn open_shown_sheet_setup(&mut self, ctx: &egui::Context) {
        self.show_sheet_setup = true;
        self.drawing.sheets_list.setup = false;
        bring_to_front(ctx, "Sheet setup");
    }

    /// Esc closes the frontmost open window, and is used up so that it doesn't also cancel
    /// the tool or clear what is picked. (Modal prompts close themselves on Esc.)
    pub(crate) fn close_top_dialog(&mut self, ctx: &egui::Context) {
        // The tool rail's flyout is frontmost: Esc closes it and leaves the tool alone.
        if self.rail_flyout.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.rail_flyout = None;
            return;
        }
        if self.modal_open() || !WINDOWS.iter().any(|id| self.window_open(id)) {
            return;
        }
        // So do the Keynotes window, while it is in front or typed in, and the picker of one.
        if self.keynotes_take_escape(ctx) {
            return;
        }
        // Typing on the sheet beside the window takes Esc first: the text goes back.
        if ctx.memory(|m| m.has_focus(super::sheet_fields::field_id())) {
            return;
        }
        // A menu open in the window takes Esc first: it closes, and the window stays.
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        let top = ctx.memory(|m| m.areas().top_layer_id(egui::Order::Middle));
        let front = WINDOWS
            .iter()
            .find(|id| self.window_open(id) && top.is_some_and(|l| l.id == egui::Id::new(**id)))
            .or_else(|| WINDOWS.iter().find(|id| self.window_open(id)));
        // Beside the canvas, a window waits for Esc until the canvas has no more use for it.
        if !self.any_dialog_open() && self.canvas_takes_escape(ctx) {
            return;
        }
        if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            return;
        }
        // (It leaves a height being typed as it was, too, and nobody else sees it now.)
        self.drawing.height_text = None;
        if let Some(id) = front {
            self.close_window(id);
        }
    }

    /// While the system's file picker is open, the drawing waits for it: its answer opens a
    /// file over the document or saves it, so nothing may change underneath. Input stops at
    /// once, but the notice saying so waits [`PICKER_NOTICE_S`]: shown straight away, it would
    /// flash up before every picker and make opening one feel slow.
    fn picker_notice(&mut self, ctx: &egui::Context) {
        if !self.files.picker_open() {
            self.picker_since = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let left = PICKER_NOTICE_S - (now - *self.picker_since.get_or_insert(now));
        if left > 0.0 {
            egui::Modal::new(egui::Id::new("file picker"))
                .backdrop_color(egui::Color32::TRANSPARENT)
                .frame(egui::Frame::NONE)
                .show(ctx, |_| {});
            ctx.set_cursor_icon(egui::CursorIcon::Progress);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            return;
        }
        egui::Modal::new(egui::Id::new("file picker"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(320.0);
                theme::dialog_title(ui, "Waiting for the file dialog", false);
                ui.label("Choose a file in the file dialog, or cancel it, to go on drawing.");
            });
    }

    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        self.drop_dialog(ctx);
        self.import_dialog(ctx);
        self.model_dialog(ctx);
        self.model_update_dialog(ctx);
        self.start_panel(ctx);
        self.about_window(ctx);
        self.report_window(ctx);
        self.unrestored_window(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.left_behind_window(ctx);
        self.licences_window(ctx);
        self.settings_window(ctx);
        self.drawing_settings_window(ctx);
        self.sheet_setup_window(ctx);
        self.title_block_editor_window(ctx);
        self.relation_pie(ctx);
        self.selection_filter_pie(ctx);
        self.snap_pie(ctx);
        self.rename_dialog(ctx);
        self.new_group_dialog(ctx);
        self.renumber_dialog(ctx);
        self.type_picker(ctx);
        self.types_table_window(ctx);
        self.keynotes_window(ctx);
        self.categories_window(ctx);
        self.keynote_picker(ctx);
        self.delete_confirm_dialog(ctx);
        self.import_report_window(ctx);
        self.output_window(ctx);
        self.cad_window(ctx);
        self.save_block_window(ctx);
        self.insert_block_window(ctx);
        self.replace_block_window(ctx);
        self.linked_files_window(ctx);
        self.png_window(ctx);
        self.pdf_place_window(ctx);
        self.sketch_check_window(ctx);
        self.distribute_window(ctx);
        self.grid_system_window(ctx);
        self.find_replace_window(ctx);
        self.simplify_review_window(ctx);
        self.outline_review_window(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.proposal_window(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.update_notice(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.model_notice(ctx);
        self.picker_notice(ctx);
        self.swap_prompt(ctx);

        if let Some(action) = self.pending {
            #[derive(PartialEq)]
            enum Choice {
                Save,
                Discard,
                Cancel,
            }
            let mut choice = None;
            let modal = egui::Modal::new(egui::Id::new("discard"))
                .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
                .show(ctx, |ui| {
                ui.set_width(380.0);
                theme::dialog_title(ui, &format!("Save changes to {}?", self.drawing.file.name), false);
                ui.label(match action {
                    Pending::Quit => "Your changes will be lost if you close without saving.",
                    Pending::Close(_) => {
                        "Your changes will be lost if you close the drawing without saving."
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    Pending::Update => {
                        "Drift closes to install the update. Your changes will be lost if you don't save them."
                    }
                    _ => "Your changes will be lost if you don't save them.",
                });
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                    if ui.button("Don't save").clicked() {
                        choice = Some(Choice::Discard);
                    }
                    let dark = ui.visuals().dark_mode;
                    if ui.add(theme::primary_button("Save", dark)).clicked() {
                        choice = Some(Choice::Save);
                    }
                });
            });
            if modal.should_close() && choice.is_none() {
                choice = Some(Choice::Cancel);
            }
            if let Some(choice) = choice {
                self.pending = None;
                match choice {
                    Choice::Save => {
                        // Carry on once the file is written (a cancelled save dialog
                        // leaves things as they are).
                        self.after_save = Some((action, self.drawing.editor.doc.revision()));
                        self.save();
                    }
                    Choice::Discard if action.closes_window() => {
                        // This drawing is answered: on to the next with unsaved changes,
                        // or (none left) out.
                        self.drawing.discard_at = Some(self.drawing.editor.doc.revision());
                        self.request(action);
                    }
                    Choice::Discard => self.perform(action),
                    Choice::Cancel => self.stop_closing(),
                }
            }
        }

        self.lossy_save_prompt(ctx);
        self.changed_save_prompt(ctx);
        self.replace_files_prompt(ctx);

        let mut open = self.benchmark.is_some();
        let mut close = false;
        theme::dialog(ctx, "Solver benchmark")
            .open(&mut open)
            .show(ctx, |ui| {
                close = theme::dialog_title(ui, "Solver benchmark", true);
                ui.label(format!("Running on {}", self.backend));
                for line in self.benchmark.iter().flatten() {
                    ui.monospace(line);
                }
            });
        if !open || close {
            self.benchmark = None;
        }

        let mut open = self.show_shortcuts;
        let mut close = false;
        let filter = &mut self.shortcut_filter;
        theme::dialog(ctx, "Keyboard shortcuts")
            .open(&mut open)
            .resizable(true)
            .default_size([660.0, 560.0])
            .show(ctx, |ui| {
                if theme::dialog_title(ui, "Keyboard shortcuts", true) {
                    close = true;
                }
                let field = crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(filter)
                        .hint_text("Filter, e.g. \"dimension\" or \"Ctrl\"")
                        .desired_width(f32::INFINITY),
                );
                // Focus the filter as the window opens.
                let seen = egui::Id::new("shortcuts_seen");
                if !ui.data(|d| d.get_temp::<bool>(seen).unwrap_or(false)) {
                    field.request_focus();
                    ui.data_mut(|d| d.insert_temp(seen, true));
                }
                let query = filter.trim().to_lowercase();
                theme::scroll(
                    ui,
                    egui::ScrollArea::vertical().auto_shrink([false, false]),
                    |ui| {
                        let mut any = false;
                        // The command registry's keys, then the keys tools take.
                        let sections =
                            crate::commands::shortcut_sections(cfg!(target_os = "macos"));
                        for (section, rows) in sections {
                            let rows: Vec<(String, String)> = rows
                                .into_iter()
                                .map(|(keys, title, does)| {
                                    let action = if title.is_empty() {
                                        does
                                    } else {
                                        format!("{title}: {does}")
                                    };
                                    (keys, action)
                                })
                                .filter(|(k, a)| {
                                    query.is_empty()
                                        || k.to_lowercase().contains(&query)
                                        || a.to_lowercase().contains(&query)
                                        || section.to_lowercase().contains(&query)
                                })
                                .collect();
                            if rows.is_empty() {
                                continue;
                            }
                            any = true;
                            theme::section(ui, section);
                            for (keys, action) in rows {
                                ui.horizontal(|ui| {
                                    // Keys in a column just wide enough for the longer
                                    // ones ("Ctrl+Shift+Z"); the description beside them.
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(150.0, 22.0),
                                        egui::Layout::left_to_right(egui::Align::Center)
                                            .with_main_wrap(true),
                                        |ui| {
                                            ui.set_min_width(150.0);
                                            theme::keycaps(ui, &keys);
                                        },
                                    );
                                    ui.add(egui::Label::new(action).wrap());
                                });
                                ui.add_space(3.0);
                            }
                        }
                        if !any {
                            ui.add_space(12.0);
                            ui.label(egui::RichText::new("No shortcut matches").weak());
                        }
                    },
                );
            });
        self.show_shortcuts = open && !close;
        if !self.show_shortcuts {
            ctx.data_mut(|d| d.remove::<bool>(egui::Id::new("shortcuts_seen")));
        }
    }

    /// A cheap fingerprint of the state the panels display.
    pub(crate) fn ui_signature(&self) -> impl PartialEq + use<> {
        let sel = &self.drawing.editor.selection;
        (
            // (With which drawing is in front, and how many there are: the tabs show both.)
            (self.tool.kind(), self.drawing.id, self.drawing_count()),
            self.drawing.editor.doc.revision(),
            (sel.len(), sel.first().copied(), sel.last().copied()),
            self.drawing.editor.hovered,
            self.grid_snap,
            (
                self.pending,
                self.drawing.editor.out.pending_driven.is_some(),
                self.drawing.swap_prompt.as_ref().map(|p| p.pick),
            ),
            self.drawing.editor.doc.constraint_count(),
            // (Entering or leaving a view on a sheet changes the rail, the tabs and the
            // Inspector, all drawn before the canvas where it happens.)
            (self.drawing.selected_constraint, self.in_view()),
            self.drawing.hovered_constraint,
            self.drawing.editor.hovered_midpoint,
            self.drawing.editor.selected_midpoints.len(),
            self.drawing
                .typing
                .as_ref()
                .map(|t| (t.values.clone(), t.active)),
        )
    }

    pub(crate) fn update_title(&mut self, ctx: &egui::Context) {
        let dirty = if self.is_dirty() { "• " } else { "" };
        let title = format!("{dirty}{} — Drift", self.drawing.file.name);
        if title != self.window_title {
            #[cfg(not(target_arch = "wasm32"))]
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            // eframe's web backend doesn't implement the title command; set it directly.
            #[cfg(target_arch = "wasm32")]
            if let Some(document) = eframe::web_sys::window().and_then(|w| w.document()) {
                let _ = ctx;
                document.set_title(&title);
            }
            self.window_title = title;
        }
    }

    /// A driven dimension `id` made driving would over-define the sketch: offer to swap it
    /// with a driving dimension in its way (#244), or say why it can't be.
    pub(crate) fn make_driving(&mut self, id: ConstraintId, now: f64) {
        let ed = &mut self.drawing.editor;
        match ed.set_driven(id, false) {
            Ok(()) => {}
            Err(EditError::Redundant | EditError::Conflict) => {
                let candidates = ed.conflicting_dimensions(Swap::Drive(id));
                if candidates.is_empty() {
                    self.set_status(
                        "Can't make it driving: it would over-define the sketch, and no \
                         driving dimension in its way can become a reference"
                            .to_owned(),
                        true,
                        now,
                    );
                } else {
                    self.drawing.swap_prompt = Some(SwapPrompt {
                        adding: Swap::Drive(id),
                        placement: None,
                        candidates,
                        pick: 0,
                    });
                }
            }
            Err(EditError::Invalid(why)) => {
                self.set_status(format!("Can't make it driving: {why}"), true, now);
            }
            Err(e) => self.set_status(format!("Can't make it driving: it {e}"), true, now),
        }
    }

    /// The prompt for a dimension that would over-define the sketch: swap it with the
    /// driving dimension in its way (the new one drives, that one becomes a reference), add
    /// it as a reference, or cancel (#244).
    fn swap_prompt(&mut self, ctx: &egui::Context) {
        // A dimension just refused: find what it could swap with, once.
        if let Some((constraint, placement)) = self.drawing.editor.out.pending_driven
            && self
                .drawing
                .swap_prompt
                .as_ref()
                .is_none_or(|p| p.adding != Swap::Add(constraint))
        {
            let candidates = self
                .drawing
                .editor
                .conflicting_dimensions(Swap::Add(constraint));
            self.drawing.swap_prompt = Some(SwapPrompt {
                adding: Swap::Add(constraint),
                placement,
                candidates,
                pick: 0,
            });
        }
        let Some(prompt) = self.drawing.swap_prompt.as_mut() else {
            return;
        };
        #[derive(PartialEq)]
        enum Choice {
            Swap,
            Reference,
            Cancel,
        }
        let ed = &self.drawing.editor;
        let name = |id: ConstraintId| -> String {
            let Some(c) = ed.doc.constraint(id) else {
                return id.to_string();
            };
            let text = ed.dimension_edit_text(id).unwrap_or_default();
            format!("{} {text}", c.type_name().to_lowercase())
        };
        let adding_name = match prompt.adding {
            Swap::Add(c) => c.type_name().to_lowercase(),
            Swap::Drive(id) => name(id),
        };
        let mut names: Vec<String> = prompt.candidates.iter().map(|id| name(*id)).collect();
        // Rows that read alike (a chain of equal steps) are numbered in order; the one
        // picked shows as hovered on the canvas.
        let alike: Vec<usize> = names
            .iter()
            .map(|n| names.iter().filter(|m| *m == n).count())
            .collect();
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (n, count) in names.iter_mut().zip(alike) {
            if count > 1 {
                let k = seen.entry(n.clone()).or_default();
                *k += 1;
                *n = format!("{n} ({k} of {count})");
            }
        }
        let adding = matches!(prompt.adding, Swap::Add(_));
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::new("driven"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                let title = if adding {
                    "This dimension over-defines the sketch"
                } else {
                    "Make this dimension driving?"
                };
                theme::dialog_title(ui, title, false);
                match names.as_slice() {
                    [] => {
                        ui.label(format!(
                            "This {adding_name} would over-define the sketch. Add it as a \
                             reference (driven) dimension that shows the measurement without \
                             constraining it?"
                        ));
                    }
                    [one] => {
                        ui.label(format!(
                            "This {adding_name} would over-define the sketch. Swap: it drives, \
                             and the {one} becomes a reference that shows what it measures."
                        ));
                    }
                    many => {
                        ui.label(format!(
                            "This {adding_name} would over-define the sketch. Swap: it drives, \
                             and the dimension picked here becomes a reference."
                        ));
                        ui.add_space(6.0);
                        theme::scroll(ui, egui::ScrollArea::vertical().max_height(220.0), |ui| {
                            for (i, n) in many.iter().enumerate() {
                                if theme::radio(ui, prompt.pick == i, n).clicked() {
                                    prompt.pick = i;
                                }
                            }
                        });
                    }
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                    let dark = ui.visuals().dark_mode;
                    if names.is_empty() {
                        if adding
                            && ui
                                .add(theme::primary_button("Add as reference", dark))
                                .clicked()
                        {
                            choice = Some(Choice::Reference);
                        }
                    } else {
                        if adding && ui.button("Add as reference").clicked() {
                            choice = Some(Choice::Reference);
                        }
                        if ui.add(theme::primary_button("Swap", dark)).clicked() {
                            choice = Some(Choice::Swap);
                        }
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        let picked = prompt.candidates.get(prompt.pick).copied();
        let Some(choice) = choice else {
            return;
        };
        let Some(SwapPrompt {
            adding, placement, ..
        }) = self.drawing.swap_prompt.take()
        else {
            return;
        };
        self.drawing.editor.out.pending_driven = None;
        let ed = &mut self.drawing.editor;
        let label = match adding {
            Swap::Add(c) => c.type_name(),
            Swap::Drive(_) => "Make driving",
        };
        let done = match (choice, adding, picked) {
            (Choice::Swap, _, Some(old)) => ed.swap_dimension(adding, placement, old).map(|new| {
                // Its value next, as for a dimension just placed: typed in, it undoes with
                // the swap.
                ed.out.pending_edit = Some(new);
            }),
            (Choice::Reference, Swap::Add(c), _) => {
                ed.add_driven_dimension(c, placement).map(|_| ())
            }
            _ => Ok(()),
        };
        if let Err(e) = done {
            ed.out.notice = Some(format!("{label}: {e}"));
        }
    }
}
