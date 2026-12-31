//! The drawing's categories (#1020): the window that lists them, and the menus that give
//! blocks one.
//!
//! A category says what a block is, beside the layer its copies are on, and how high its
//! things are. Each change here is one undo step.

use drift_core::{BlockId, CategoryId, Height};
use eframe::egui;

use crate::{DriftApp, theme};

const WIDTH: f32 = 520.0;
const NAME_WIDTH: f32 = 160.0;
const LENGTH_WIDTH: f32 = 70.0;

/// The Categories window, while it is open.
#[derive(Default)]
pub(crate) struct CategoriesWindow {
    /// The field being typed in, and its text.
    typing: Option<(egui::Id, String)>,
    /// The name of a category to add.
    new_name: String,
    /// One with blocks, asked about before it is deleted.
    confirm_delete: Option<CategoryId>,
}

/// What a row of the window asks for.
enum Ask {
    Rename(CategoryId, String),
    Height(CategoryId, String, String),
    Move(CategoryId, usize),
    Combine(CategoryId, CategoryId),
    Delete(CategoryId),
    Select(CategoryId),
}

/// A text field of the window: `current`, or what is being typed in it. What was typed, once
/// the field is left with something else in it (Esc leaves it as it was).
fn cell(
    ui: &mut egui::Ui,
    typing: &mut Option<(egui::Id, String)>,
    salt: (&str, CategoryId),
    current: &str,
    (width, hint): (f32, &str),
) -> Option<String> {
    let id = ui.make_persistent_id(salt);
    let mut text = match typing {
        Some((of, text)) if *of == id => text.clone(),
        _ => current.to_owned(),
    };
    // (In a grid a field is as narrow as its column lets it be: it is given its width.)
    let edit = egui::TextEdit::singleline(&mut text)
        .id(id)
        .desired_width(width)
        .min_size(egui::vec2(width, 0.0))
        .hint_text(hint);
    let r = theme::field(ui, edit);
    if r.changed() {
        *typing = Some((id, text.clone()));
    }
    let mine = matches!(typing, Some((of, _)) if *of == id);
    if !(r.lost_focus() && mine) {
        return None;
    }
    *typing = None;
    let kept = !ui.input(|i| i.key_pressed(egui::Key::Escape)) && text != current;
    kept.then_some(text)
}

/// "3 blocks, 12 copies".
fn uses_said(blocks: usize, copies: usize) -> String {
    let n = |n: usize, one: &str, many: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    };
    match blocks {
        0 => "No blocks".to_owned(),
        _ => format!(
            "{}, {}",
            n(blocks, "block", "blocks"),
            n(copies, "copy", "copies")
        ),
    }
}

impl DriftApp {
    pub(crate) fn open_categories(&mut self) {
        if self.drawing.categories_window.is_none() {
            self.drawing.categories_window = Some(CategoriesWindow::default());
        }
    }

    /// A height's two parts as its fields show them: nothing for no height.
    fn height_said(&self, height: Option<Height>) -> (String, String) {
        let units = self.drawing.editor.doc.units();
        height.map_or_else(Default::default, |h| {
            (units.format_length(h.bottom), units.format_length(h.height))
        })
    }

    /// The Categories window: the drawing's list, in its order.
    pub(crate) fn categories_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.drawing.categories_window.take() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let doc = &self.drawing.editor.doc;
        let list: Vec<(CategoryId, String, Option<Height>, usize, usize)> = (doc.categories())
            .map(|(id, c)| {
                let copies = self.drawing.editor.category_copies(id);
                (id, c.name.clone(), c.height, doc.category_uses(id), copies)
            })
            .collect();
        let unused = list.iter().filter(|c| c.3 == 0).count();
        let mut asks: Vec<Ask> = Vec::new();
        let mut add = None;
        let mut purge = false;
        let (mut open, mut close) = (true, false);
        let popup_open = egui::Popup::is_any_open(ctx);
        theme::dialog(ctx, "Categories")
            .id(egui::Id::new("categories"))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                close = theme::dialog_title(ui, "Categories", true);
                theme::hint(
                    ui,
                    "What blocks are, whatever layer their copies are on. A category's bottom \
                     and height say how high its blocks are, for those that don't say \
                     themselves; leave them empty for symbols and anything height means \
                     nothing for.",
                );
                ui.add_space(6.0);
                if list.is_empty() {
                    ui.weak(
                        "The drawing has no categories yet. Blocks placed from the library \
                             bring theirs.",
                    );
                } else {
                    egui::Grid::new("categories_grid")
                        .num_columns(5)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            for head in ["Name", "Bottom", "Height", "", ""] {
                                ui.weak(head);
                            }
                            ui.end_row();
                            for (at, (id, name, height, blocks, copies)) in list.iter().enumerate()
                            {
                                self.category_row(
                                    ui,
                                    &mut w,
                                    (at, list.len()),
                                    (*id, name, *height, *blocks, *copies),
                                    &list,
                                    &mut asks,
                                );
                                ui.end_row();
                            }
                        });
                }
                if let Some(id) = w.confirm_delete {
                    let named = list.iter().find(|c| c.0 == id);
                    match named {
                        Some((_, name, _, blocks, _)) => {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let blocks = match blocks {
                                    1 => "its block is".to_owned(),
                                    n => format!("its {n} blocks are"),
                                };
                                ui.label(format!(
                                    "Delete \u{201c}{name}\u{201d}? Then {blocks} of no category."
                                ));
                                if theme::danger_button(ui, "Delete").clicked() {
                                    asks.push(Ask::Delete(id));
                                    w.confirm_delete = None;
                                }
                                if ui.button("Cancel").clicked() {
                                    w.confirm_delete = None;
                                }
                            });
                        }
                        None => w.confirm_delete = None,
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let edit = egui::TextEdit::singleline(&mut w.new_name)
                        .desired_width(NAME_WIDTH)
                        .hint_text("New category");
                    let typed = theme::field(ui, edit);
                    let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let named = !w.new_name.trim().is_empty();
                    let clicked = ui.add_enabled(named, egui::Button::new("Add")).clicked();
                    if named && (enter || clicked) {
                        add = Some(std::mem::take(&mut w.new_name));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let said = match unused {
                            1 => "Delete the 1 category no block is of".to_owned(),
                            n => format!("Delete the {n} categories no block is of"),
                        };
                        purge = ui
                            .add_enabled(unused > 0, egui::Button::new("Delete unused"))
                            .on_hover_text(said)
                            .on_disabled_hover_text("Every category has a block")
                            .clicked();
                    });
                });
            });
        let ed = &mut self.drawing.editor;
        if let Some(name) = add {
            ed.add_category(&name);
        }
        if purge {
            let n = ed.purge_unused_categories();
            let said = match n {
                1 => "Deleted 1 category".to_owned(),
                n => format!("Deleted {n} categories"),
            };
            self.set_status(said, false, now);
        }
        for ask in asks {
            self.category_asked(ask, now);
        }
        // (Esc in a field only leaves it.)
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let idle = !popup_open && !ctx.text_edit_focused() && !self.text_was_focused;
        if open && !close && !(escape && idle) {
            self.drawing.categories_window = Some(w);
        }
    }

    /// One category's row: its name, its height, what is of it, and its menu.
    fn category_row(
        &self,
        ui: &mut egui::Ui,
        w: &mut CategoriesWindow,
        (at, of): (usize, usize),
        (id, name, height, blocks, copies): (CategoryId, &str, Option<Height>, usize, usize),
        list: &[(CategoryId, String, Option<Height>, usize, usize)],
        asks: &mut Vec<Ask>,
    ) {
        if let Some(to) = cell(ui, &mut w.typing, ("name", id), name, (NAME_WIDTH, "")) {
            asks.push(Ask::Rename(id, to));
        }
        let (bottom, high) = self.height_said(height);
        let floor = if height.is_some() { "" } else { "floor" };
        let typed_bottom = cell(
            ui,
            &mut w.typing,
            ("bottom", id),
            &bottom,
            (LENGTH_WIDTH, floor),
        );
        let typed_high = cell(
            ui,
            &mut w.typing,
            ("height", id),
            &high,
            (LENGTH_WIDTH, "none"),
        );
        if typed_bottom.is_some() || typed_high.is_some() {
            asks.push(Ask::Height(
                id,
                typed_bottom.unwrap_or(bottom),
                typed_high.unwrap_or(high),
            ));
        }
        ui.weak(uses_said(blocks, copies));
        ui.horizontal(|ui| {
            let up = ui.add_enabled(at > 0, egui::Button::new("\u{2191}").small());
            if up.on_hover_text("Earlier in the list").clicked() {
                asks.push(Ask::Move(id, at - 1));
            }
            let down = ui.add_enabled(at + 1 < of, egui::Button::new("\u{2193}").small());
            if down.on_hover_text("Later in the list").clicked() {
                asks.push(Ask::Move(id, at + 1));
            }
            ui.menu_button("\u{22ef}", |ui| {
                let select = ui.add_enabled(copies > 0, egui::Button::new("Select all copies"));
                if select.clicked() {
                    asks.push(Ask::Select(id));
                }
                ui.add_enabled_ui(of > 1, |ui| {
                    ui.menu_button("Combine into", |ui| {
                        for (other, other_name, ..) in list.iter().filter(|c| c.0 != id) {
                            if ui.button(other_name).clicked() {
                                asks.push(Ask::Combine(id, *other));
                            }
                        }
                    });
                });
                ui.separator();
                let what = if blocks == 0 {
                    "Delete"
                } else {
                    "Delete\u{2026}"
                };
                if ui.button(what).clicked() {
                    if blocks == 0 {
                        asks.push(Ask::Delete(id));
                    } else {
                        w.confirm_delete = Some(id);
                    }
                }
            });
        });
    }

    fn category_asked(&mut self, ask: Ask, now: f64) {
        let ed = &mut self.drawing.editor;
        match ask {
            Ask::Rename(id, name) => {
                ed.rename_category(id, &name);
                // (A name another has was made one of its own: say what it is now.)
                let now_named = ed.doc.category(id).map(|c| c.name.clone());
                if let Some(is) = now_named.filter(|is| *is != name.trim()) {
                    let said =
                        format!("Another category has that name: this one is \u{201c}{is}\u{201d}");
                    self.set_status(said, false, now);
                }
            }
            Ask::Height(id, bottom, height) => match ed.stands_typed(&bottom, &height) {
                Ok(h) => {
                    ed.set_category_height(id, h);
                }
                Err(e) => self.set_status(e.to_string(), true, now),
            },
            Ask::Move(id, to) => {
                ed.move_category(id, to);
            }
            Ask::Combine(from, into) => {
                ed.merge_category(from, into);
            }
            Ask::Delete(id) => {
                ed.delete_category(id);
            }
            Ask::Select(id) => {
                let n = ed.select_category(id);
                let said = match n {
                    1 => "Picked 1 copy".to_owned(),
                    n => format!("Picked {n} copies"),
                };
                self.set_status(said, false, now);
            }
        }
    }

    /// The menu items that give `blocks` a category: none, each of the drawing's, and the
    /// way to the list. The one they all have is ticked.
    pub(crate) fn category_items(&mut self, ui: &mut egui::Ui, blocks: &[BlockId]) {
        let ed = &self.drawing.editor;
        let common = ed.common_category(blocks);
        let list: Vec<(CategoryId, String)> = (ed.doc.categories())
            .map(|(id, c)| (id, c.name.clone()))
            .collect();
        let mut to = None;
        if theme::menu_check(ui, common == Some(None), "None", "").clicked() {
            to = Some(None);
        }
        for (id, name) in &list {
            if theme::menu_check(ui, common == Some(Some(*id)), name, "").clicked() {
                to = Some(Some(*id));
            }
        }
        ui.separator();
        if ui.button("Categories\u{2026}").clicked() {
            self.open_categories();
        }
        if let Some(to) = to {
            self.drawing.editor.set_blocks_category(blocks, to);
        }
    }

    /// The Category row of the picked copies in the Inspector: what their blocks are, and a
    /// menu to say otherwise (for every block picked, at once).
    pub(crate) fn copies_category_row(&mut self, ui: &mut egui::Ui) {
        let ed = &self.drawing.editor;
        let mut blocks: Vec<BlockId> = (ed.picked_instances().iter())
            .map(|(_, i)| i.block)
            .collect();
        blocks.sort();
        blocks.dedup();
        if blocks.is_empty() {
            return;
        }
        let said = match ed.common_category(&blocks) {
            None => "Mixed".to_owned(),
            Some(None) => "None".to_owned(),
            Some(Some(id)) => (ed.doc.category(id)).map_or_else(String::new, |c| c.name.clone()),
        };
        let tip = if blocks.len() == 1 {
            "What this block is, whatever layer its copies are on. It is the block's: every \
             copy of it is the same"
        } else {
            "What these blocks are, whatever layer their copies are on. Each is its block's: \
             every copy of it is the same"
        };
        let list: Vec<(CategoryId, String)> = (ed.doc.categories())
            .map(|(id, c)| (id, c.name.clone()))
            .collect();
        let common = ed.common_category(&blocks);
        let (mut to, mut open) = (None, false);
        theme::row(ui, "Category", |ui| {
            egui::ComboBox::from_id_salt("copies_category")
                .icon(theme::combo_icon)
                .selected_text(said)
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| {
                    if ui.selectable_label(common == Some(None), "None").clicked() {
                        to = Some(None);
                    }
                    for (id, name) in &list {
                        if ui
                            .selectable_label(common == Some(Some(*id)), name)
                            .clicked()
                        {
                            to = Some(Some(*id));
                        }
                    }
                    ui.separator();
                    open = ui.selectable_label(false, "Categories\u{2026}").clicked();
                })
                .response
                .on_hover_text(tip);
        });
        if let Some(to) = to {
            self.drawing.editor.set_blocks_category(&blocks, to);
        }
        if open {
            self.open_categories();
        }
    }
}
