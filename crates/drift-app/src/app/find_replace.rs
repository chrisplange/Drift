//! Find and replace: the window that looks through the drawing's words (texts, notes, hole
//! callouts' suffixes and the text around dimensions' values, in the model and on every
//! sheet), lists where they are, shows one on a click and replaces them all in one undo
//! step. It also lists the dimensions that show text instead of their value.

use drift_core::{AnnotationRef, Bounds, SheetId};
use drift_edit::find_text::{Find, Hit, Picked, Scope, TextSpot, find_text, replaced_values};

use crate::*;

/// Where the window looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LookIn {
    Picked,
    Sheet,
    Model,
    #[default]
    Drawing,
}

impl LookIn {
    fn label(self) -> &'static str {
        match self {
            LookIn::Picked => "What is picked",
            LookIn::Sheet => "This sheet",
            LookIn::Model => "The model",
            LookIn::Drawing => "The whole drawing",
        }
    }
}

/// What a list of hits was found for.
#[derive(PartialEq)]
struct Asked {
    lineage: u64,
    revision: u64,
    find: Find,
    scope: Scope,
    replaced_values: bool,
}

/// The window's state.
#[derive(Default)]
pub(crate) struct FindUi {
    open: bool,
    /// The Find field takes the keyboard on the next frame.
    focus: bool,
    pub(crate) find: Find,
    /// What to put in their place.
    pub(crate) with: String,
    pub(crate) look_in: LookIn,
    /// Listing the dimensions whose value is replaced by text, whatever is typed.
    pub(crate) replaced_values: bool,
    found: Option<(Asked, Vec<Hit>)>,
    /// Looking in what is picked, after a click on a row picked that row's alone: what was
    /// picked before (still what is looked in), and what the click left picked. A pick made
    /// any other way since is what is looked in again.
    held: Option<(Scope, Scope)>,
    /// The hit clicked last.
    shown: Option<TextSpot>,
}

impl FindUi {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.found = None;
        self.held = None;
    }
}

/// A hit's row: where it is, what it is and its words on one line.
fn row_label(doc: &drift_core::Document, hit: &Hit) -> String {
    let place = match hit.spot.sheet().and_then(|s| doc.sheet(s)) {
        Some(sheet) => crate::app::sheet_editor::sheet_label(sheet),
        None => "Model".to_owned(),
    };
    let words = hit.text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "{place} · {} · {}",
        hit.spot.kind(),
        theme::shortened(&words, 48)
    )
}

impl DriftApp {
    /// Open Find and replace, looking where the canvas is: the sheet shown, or the model.
    pub(crate) fn open_find_replace(&mut self, ctx: &egui::Context) {
        self.abort_operation();
        let on_sheet = self.drawing.view.sheet_preview && self.current_sheet().is_some();
        let f = &mut self.drawing.find;
        if !f.open {
            f.look_in = if on_sheet {
                LookIn::Sheet
            } else {
                LookIn::Model
            };
        }
        f.open = true;
        f.focus = true;
        ctx.move_to_top(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("find_replace"),
        ));
    }

    /// The sheet on the canvas, if one is.
    fn sheet_shown(&self) -> Option<SheetId> {
        self.current_sheet()
            .filter(|_| self.drawing.view.sheet_preview)
    }

    /// Where the window looks now. What is picked stays what it was through a click on a
    /// row, which picks that row's alone: the list is still of them all, and Replace all
    /// still changes them all.
    pub(crate) fn find_scope(&self) -> Scope {
        let now = self.scope_now();
        match &self.drawing.find.held {
            Some((kept, after)) if self.drawing.find.look_in == LookIn::Picked && *after == now => {
                kept.clone()
            }
            _ => now,
        }
    }

    /// Where the window looks, by what is shown and picked this moment. This sheet with the
    /// model shown is the model.
    fn scope_now(&self) -> Scope {
        match (self.drawing.find.look_in, self.sheet_shown()) {
            (LookIn::Picked, Some(sheet)) => Scope::Picked(Picked {
                on_sheet: Some((sheet, self.picked_sheet_annotations())),
                ..Picked::default()
            }),
            (LookIn::Picked, None) => Scope::Picked(Picked {
                texts: self.drawing.editor.selected_texts.clone(),
                annotations: self.picked_annotations(),
                on_sheet: None,
            }),
            (LookIn::Sheet, Some(sheet)) => Scope::Sheet(sheet),
            (LookIn::Model, _) | (LookIn::Sheet, None) => Scope::Model,
            (LookIn::Drawing, _) => Scope::Drawing,
        }
    }

    /// What the window lists, found again only when the drawing or what is asked changes.
    /// It is taken out of the window's state for the frame; [`Self::keep_found`] puts it
    /// back.
    fn take_found(&mut self) -> (Asked, Vec<Hit>) {
        let doc = &self.drawing.editor.doc;
        let asked = Asked {
            lineage: doc.lineage(),
            revision: doc.revision(),
            find: self.drawing.find.find.clone(),
            scope: self.find_scope(),
            replaced_values: self.drawing.find.replaced_values,
        };
        match self.drawing.find.found.take() {
            Some((was, hits)) if was == asked => (asked, hits),
            _ => {
                // (A pick made some other way than from the list: that is looked in now.)
                if self.drawing.find.held.is_some() && asked.scope == self.scope_now() {
                    self.drawing.find.held = None;
                }
                let hits = if asked.replaced_values {
                    replaced_values(doc, &asked.scope)
                } else {
                    find_text(doc, &asked.find, &asked.scope)
                };
                (asked, hits)
            }
        }
    }

    fn keep_found(&mut self, found: (Asked, Vec<Hit>)) {
        self.drawing.find.found = Some(found);
    }

    /// Replace every hit, as one undo step, and say what happened.
    pub(crate) fn replace_all_found(&mut self, now: f64) {
        self.abort_operation();
        let scope = self.find_scope();
        let f = &self.drawing.find;
        let (find, with) = (f.find.clone(), f.with.clone());
        let done = self.drawing.editor.replace_text(&find, &with, &scope);
        // (Taken back whole: the editor's own notice says why.)
        if !done.undone || !self.drawing.editor.out.has_message() {
            self.set_status(done.summary(), done.count == 0, now);
        }
    }

    /// Let go of everything picked in the model: geometry, blocks, midpoints, texts, fills,
    /// areas, dimensions, notes and a note's leader.
    pub(crate) fn clear_model_picks(&mut self) {
        let ed = &mut self.drawing.editor;
        ed.selection.clear();
        ed.selected_instances.clear();
        ed.selected_midpoints.clear();
        ed.selected_texts.clear();
        ed.selected_fills.clear();
        ed.selected_region = None;
        ed.annotation_picks.clear();
        ed.selected_annotation = None;
        ed.selected_room = None;
        self.drawing.selected_constraint = None;
        self.drawing.selected_leader = None;
    }

    /// Why a click on the row for `spot` can't pick it on the canvas (`None`: it can). A
    /// dimension or note the canvas doesn't draw isn't picked unseen, and nothing is picked
    /// outside a block or group open for editing.
    fn found_out_of_reach(&self, spot: TextSpot) -> Option<&'static str> {
        let r = match spot {
            TextSpot::Text(id) => {
                let outside = self.drawing.editor.edit_scope().is_some();
                let hidden = {
                    let doc = &self.drawing.editor.doc;
                    let layer = doc.text(id).and_then(|t| doc.layer(t.layer));
                    !layer.is_some_and(|l| l.visible)
                };
                return if outside {
                    Some("That text is outside what's being edited (Esc finishes editing)")
                } else if hidden {
                    Some("That text is on a hidden layer")
                } else {
                    None
                };
            }
            TextSpot::Note(id) | TextSpot::HoleSuffix(id) | TextSpot::Spot(id, _) => {
                AnnotationRef::Annotation(id)
            }
            TextSpot::Dimension(id, _) => AnnotationRef::Dimension(id),
            TextSpot::SheetNote(..) | TextSpot::SheetDimension(..) | TextSpot::SheetTable(..) => {
                return None;
            }
        };
        if !self.show_dimensions {
            Some("Dimensions and notes are switched off on the canvas (Alt+D shows them)")
        } else if !self.on_canvas(r) {
            Some("It is set not to show on the canvas")
        } else {
            None
        }
    }

    /// Show where `spot` is (its sheet, or the model) and pick what holds it. What the
    /// canvas doesn't draw, or is outside what is being edited, is left unpicked, and the
    /// status line says why.
    pub(crate) fn show_found(&mut self, spot: TextSpot, now: f64) {
        self.abort_operation();
        self.drawing.find.shown = Some(spot);
        if let Some(why) = self.found_out_of_reach(spot) {
            self.set_status(why.into(), true, now);
            return;
        }
        // (A pick made from the list isn't a target for Match properties.)
        self.drawing.matching = None;
        let kept = (self.drawing.find.look_in == LookIn::Picked).then(|| self.find_scope());
        self.pick_found(spot);
        self.drawing.find.held = kept.map(|kept| (kept, self.scope_now()));
    }

    fn pick_found(&mut self, spot: TextSpot) {
        if let TextSpot::SheetNote(sheet, id)
        | TextSpot::SheetDimension(sheet, id, _)
        | TextSpot::SheetTable(sheet, id, _) = spot
        {
            self.show_sheet(Some(sheet));
            self.ensure_select_tool();
            self.pick_sheet_annotations([id].into());
            return;
        }
        self.show_sheet(None);
        self.ensure_select_tool();
        self.clear_model_picks();
        let ed = &mut self.drawing.editor;
        match spot {
            TextSpot::Text(id) => {
                ed.selected_texts.insert(id);
            }
            TextSpot::Note(id) | TextSpot::HoleSuffix(id) | TextSpot::Spot(id, _) => {
                ed.selected_annotation = Some(id)
            }
            TextSpot::Dimension(id, _) => {
                self.drawing.selected_constraint = Some(id);
                // (What it measures, brought into view: its label is beside that.)
                let ed = &self.drawing.editor;
                let mut bounds: Bounds = ed
                    .doc
                    .constraint(id)
                    .into_iter()
                    .flat_map(|c| c.entities())
                    .filter_map(|e| ed.doc.shape(e))
                    .map(|s| s.bounds())
                    .collect();
                if !bounds.is_empty() {
                    let pad = (bounds.max - bounds.min)
                        .max_element()
                        .max(self.grid().major);
                    bounds.min -= DVec2::splat(pad * 0.5);
                    bounds.max += DVec2::splat(pad * 0.5);
                    self.ease_zoom();
                    self.drawing.view.fit_target = Some(bounds);
                }
                return;
            }
            TextSpot::SheetNote(..) | TextSpot::SheetDimension(..) | TextSpot::SheetTable(..) => {}
        }
        self.zoom_to_selection();
    }

    pub(crate) fn find_replace_window(&mut self, ctx: &egui::Context) {
        if !self.drawing.find.open {
            return;
        }
        let title = "Find and replace";
        let dark = ctx.global_style().visuals.dark_mode;
        let on_sheet = self.sheet_shown().is_some();
        let found = self.take_found();
        let hits = &found.1;
        let rows: Vec<String> = {
            let doc = &self.drawing.editor.doc;
            hits.iter().map(|h| row_label(doc, h)).collect()
        };
        let f = &mut self.drawing.find;
        let shown = f.shown;
        let (mut close, mut replace, mut show) = (false, false, None);
        theme::dialog(ctx, title)
            .id(egui::Id::new("find_replace"))
            .show(ctx, |ui| {
                ui.set_width(400.0);
                let mut looks_at_sheet = false;
                close = theme::dialog_title(ui, title, true);
                let listing = f.replaced_values;
                theme::row(ui, "Find", |ui| {
                    ui.add_enabled_ui(!listing, |ui| {
                        let field = theme::field(
                            ui,
                            egui::TextEdit::singleline(&mut f.find.words)
                                .id(egui::Id::new("find_replace_find"))
                                .hint_text("Words in texts, notes and dimensions")
                                .desired_width(ui.available_width()),
                        );
                        if std::mem::take(&mut f.focus) {
                            field.request_focus();
                        }
                    });
                });
                theme::row(ui, "Replace with", |ui| {
                    ui.add_enabled_ui(!listing, |ui| {
                        theme::field(
                            ui,
                            egui::TextEdit::singleline(&mut f.with)
                                .id(egui::Id::new("find_replace_with"))
                                .desired_width(ui.available_width()),
                        );
                    });
                });
                theme::row(ui, "", |ui| {
                    ui.add_enabled_ui(!listing, |ui| {
                        theme::checkbox(ui, &mut f.find.match_case, "Match case");
                        theme::checkbox(ui, &mut f.find.whole_word, "Whole word");
                    });
                });
                theme::row(ui, "Look in", |ui| {
                    let now = match f.look_in {
                        LookIn::Sheet if !on_sheet => LookIn::Model,
                        other => other,
                    };
                    egui::ComboBox::from_id_salt("find_replace_look_in")
                        .icon(crate::theme::combo_icon)
                        .selected_text(now.label())
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            let all = [
                                LookIn::Picked,
                                LookIn::Sheet,
                                LookIn::Model,
                                LookIn::Drawing,
                            ];
                            for to in all {
                                if to == LookIn::Sheet && !on_sheet {
                                    continue;
                                }
                                if ui.selectable_label(now == to, to.label()).clicked() {
                                    f.look_in = to;
                                    f.held = None;
                                }
                            }
                        });
                    if now == LookIn::Sheet {
                        looks_at_sheet = true;
                    }
                });
                if looks_at_sheet {
                    theme::hint(
                        ui,
                        "The sheet's own notes, dimensions and typed tables. What its views show of the \
                         model's is found in the model.",
                    );
                }
                ui.add_space(4.0);
                if theme::toggle_chip(ui, listing, "Replaced values")
                    .on_hover_text(
                        "List the dimensions that show text in place of their value, such as \
                         EQ: what they show no longer follows what they measure",
                    )
                    .clicked()
                {
                    f.replaced_values = !listing;
                }
                ui.add_space(6.0);
                let times: usize = hits.iter().map(|h| h.count).sum();
                let s = |n: usize| if n == 1 { "" } else { "s" };
                let summary = if listing {
                    match hits.len() {
                        0 => "No dimension shows text in place of its value".to_owned(),
                        n => format!("{n} dimension{} with a replaced value", s(n)),
                    }
                } else if f.find.words.is_empty() {
                    "Type what to look for".to_owned()
                } else if hits.is_empty() {
                    "Nothing found".to_owned()
                } else {
                    let places = hits.len();
                    format!(
                        "Found {times} time{} in {places} place{}",
                        s(times),
                        s(places)
                    )
                };
                theme::hint(ui, &summary);
                // As much room with nothing found as with a long list: the window, centered as it
                // is, would otherwise move at each letter typed. (The rest of it is some 330
                // points.)
                let least = 3.0 * theme::LIST_ROW;
                let room = (ctx.content_rect().height() - 330.0).clamp(least, 220.0);
                let area = egui::ScrollArea::vertical()
                    .max_height(room)
                    .min_scrolled_height(room)
                    .auto_shrink([false, false]);
                theme::scroll_rows(ui, area, theme::LIST_ROW, rows.len(), |ui, range| {
                    let listed = hits.iter().zip(&rows);
                    for (hit, row) in listed.skip(range.start).take(range.len()) {
                        let picked = shown == Some(hit.spot);
                        if theme::list_row(ui, picked, row).clicked() {
                            show = Some(hit.spot);
                        }
                    }
                });
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    replace = ui
                        .add_enabled(
                            !listing && !hits.is_empty(),
                            theme::primary_button("Replace all", dark),
                        )
                        .on_disabled_hover_text(if listing {
                            "Switch off Replaced values to replace words"
                        } else {
                            "Nothing found to replace"
                        })
                        .clicked();
                });
            });
        self.keep_found(found);
        let now = ctx.input(|i| i.time);
        if let Some(spot) = show {
            self.show_found(spot, now);
        }
        if replace {
            self.replace_all_found(now);
        }
        if close {
            self.drawing.find.close();
        }
    }
}
