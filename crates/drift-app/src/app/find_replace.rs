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

    /// Where the window looks now. This sheet with the model shown is the whole drawing.
    pub(crate) fn find_scope(&self) -> Scope {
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
            (LookIn::Model, _) => Scope::Model,
            (LookIn::Sheet | LookIn::Drawing, _) => Scope::Drawing,
        }
    }

    /// What the window lists: found again only when the drawing or what is asked changes.
    pub(crate) fn find_hits(&mut self) -> Vec<Hit> {
        let doc = &self.drawing.editor.doc;
        let asked = Asked {
            lineage: doc.lineage(),
            revision: doc.revision(),
            find: self.drawing.find.find.clone(),
            scope: self.find_scope(),
            replaced_values: self.drawing.find.replaced_values,
        };
        if let Some((was, hits)) = &self.drawing.find.found
            && *was == asked
        {
            return hits.clone();
        }
        let hits = if asked.replaced_values {
            replaced_values(doc, &asked.scope)
        } else {
            find_text(doc, &asked.find, &asked.scope)
        };
        self.drawing.find.found = Some((asked, hits.clone()));
        hits
    }

    /// Replace every hit, as one undo step, and say what happened.
    pub(crate) fn replace_all_found(&mut self, now: f64) {
        self.abort_operation();
        let scope = self.find_scope();
        let f = &self.drawing.find;
        let (find, with) = (f.find.clone(), f.with.clone());
        let done = self.drawing.editor.replace_text(&find, &with, &scope);
        self.set_status(done.summary(), done.count == 0, now);
    }

    /// Show where `spot` is (its sheet, or the model) and pick what holds it.
    pub(crate) fn show_found(&mut self, spot: TextSpot) {
        self.abort_operation();
        // (A pick made from the list isn't a target for Match properties.)
        self.drawing.matching = None;
        self.drawing.find.shown = Some(spot);
        if let TextSpot::SheetNote(sheet, id) | TextSpot::SheetDimension(sheet, id, _) = spot {
            self.show_sheet(Some(sheet));
            self.ensure_select_tool();
            self.pick_sheet_annotations([id].into());
            return;
        }
        self.show_sheet(None);
        self.ensure_select_tool();
        let ed = &mut self.drawing.editor;
        ed.selection.clear();
        ed.selected_instances.clear();
        ed.selected_midpoints.clear();
        ed.selected_texts.clear();
        ed.selected_fills.clear();
        ed.annotation_picks.clear();
        ed.selected_annotation = None;
        self.drawing.selected_constraint = None;
        match spot {
            TextSpot::Text(id) => {
                ed.selected_texts.insert(id);
            }
            TextSpot::Note(id) | TextSpot::HoleSuffix(id) => ed.selected_annotation = Some(id),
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
                    self.drawing.view.fit_target = Some(bounds);
                }
                return;
            }
            TextSpot::SheetNote(..) | TextSpot::SheetDimension(..) => {}
        }
        // (A hole callout or a note may sit by geometry far off the canvas.)
        let r = match spot {
            TextSpot::Note(id) | TextSpot::HoleSuffix(id) => Some(AnnotationRef::Annotation(id)),
            _ => None,
        };
        if r.is_none_or(|r| self.on_canvas(r)) {
            self.zoom_to_selection();
        }
    }

    pub(crate) fn find_replace_window(&mut self, ctx: &egui::Context) {
        if !self.drawing.find.open {
            return;
        }
        let title = "Find and replace";
        let dark = ctx.global_style().visuals.dark_mode;
        let on_sheet = self.sheet_shown().is_some();
        let hits = self.find_hits();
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
                        LookIn::Sheet if !on_sheet => LookIn::Drawing,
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
                                }
                            }
                        });
                });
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
                if !hits.is_empty() {
                    egui::ScrollArea::vertical().max_height(220.0).show_rows(
                        ui,
                        theme::LIST_ROW,
                        rows.len(),
                        |ui, range| {
                            for i in range {
                                let picked = shown == Some(hits[i].spot);
                                let row = theme::list_row(ui, picked, &rows[i]);
                                if row.clicked() {
                                    show = Some(hits[i].spot);
                                }
                            }
                        },
                    );
                }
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
        if let Some(spot) = show {
            self.show_found(spot);
        }
        if replace {
            let now = ctx.input(|i| i.time);
            self.replace_all_found(now);
        }
        if close {
            self.drawing.find.close();
        }
    }
}
