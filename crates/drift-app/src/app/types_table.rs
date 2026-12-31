//! The types table (#607 slice 2, #610): a parametric block's types as rows and its values
//! as columns, in a window over the canvas.
//!
//! A cell is typed over and applied with Enter (Esc leaves it): a name renames the type, a
//! value changes it, and every copy of the type follows. While a row is being edited the
//! window says how many copies that applies to, and the canvas outlines them. A row is
//! dragged by its grip to another place in the list (or stepped with its arrows). Rows copied
//! from a spreadsheet are pasted in (Ctrl+V, or the Paste rows button): a row named like a
//! type here updates it, any other is a new type, all in one undo step. The table copies out
//! the same way. A row's menu picks every copy of the type, makes them of another type, or
//! deletes the type.
//!
//! Over the types, Min, Max and Step rows say what each value may be (#607 slice 3): typed
//! like a value, emptied for none. Check types draws every type, the copies' own values and
//! each limited value at its least and most, and lists what breaks a limit or can't be drawn.

use drift_core::{BlockId, VariableId};
use drift_edit::parametric::{Limit, TableRow, TypeCheck, TypeTable};

use crate::icons::Glyph;
use crate::*;

/// The widths of a name's field and a value's.
const NAME: f32 = 170.0;
const VALUE: f32 = 104.0;
/// The widths of a row's move buttons and of its count of copies.
const MOVE: f32 = 64.0;
const COPIES: f32 = 96.0;
/// The most of the table that shows before it scrolls (its Min, Max and Step rows and
/// about ten types).
const SHOWN: egui::Vec2 = egui::vec2(820.0, 430.0);

/// A cell of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Cell {
    Name(u32),
    Value(u32, VariableId),
    Limit(Limit, VariableId),
}

/// What the window is asking, under the table.
pub(crate) enum Ask {
    /// A type in use, about to be deleted: what its copies become.
    Delete { ty: u32, replacement: Option<u32> },
    /// Every copy of a type, about to be made of another.
    Replace { from: u32, to: Option<u32> },
}

/// The types table, while open.
pub(crate) struct TypesTable {
    block: BlockId,
    /// The cell being typed in, and what is typed.
    typing: Option<(Cell, String)>,
    ask: Option<Ask>,
    /// Why the last thing asked was refused, or what it did.
    error: Option<String>,
    note: Option<String>,
    /// The type whose copies the canvas outlines: the row being edited or asked about.
    lit: Option<u32>,
    /// The type whose row is being dragged to another place in the list.
    dragging: Option<u32>,
    /// A cell had the keyboard last frame (rows pasted then go to the table, not into it).
    cell_focused: bool,
    /// The Paste rows button asked the system for the clipboard.
    awaiting_paste: bool,
    /// What Check types found, until the block next changes.
    check: Option<TypeCheck>,
}

/// What was asked for in the window this frame.
enum Act {
    Rename(u32, String),
    Value(u32, VariableId, String),
    Move(u32, usize),
    Add,
    Paste(String),
    Copy,
    Select(Option<u32>),
    Delete(u32, Option<u32>),
    Replace(u32, Option<u32>),
    Limit(VariableId, Limit, String),
    Check,
    Close,
}

/// "1 copy", "3 copies".
fn copies(n: usize) -> String {
    if n == 1 {
        "1 copy".to_owned()
    } else {
        format!("{n} copies")
    }
}

/// What is drawn with a type: "2 copies", "1 sweep", "2 copies and 1 sweep".
pub(super) fn uses(n: usize, sweeps: usize) -> String {
    let sweeps_said = match sweeps {
        1 => "1 sweep".to_owned(),
        s => format!("{s} sweeps"),
    };
    match (n, sweeps) {
        (_, 0) => copies(n),
        (0, _) => sweeps_said,
        _ => format!("{} and {sweeps_said}", copies(n)),
    }
}

/// "becomes", or for several "become".
pub(super) fn become_said(n: usize) -> &'static str {
    if n == 1 { "becomes" } else { "become" }
}

/// "1 type", "3 types".
fn types(n: usize) -> String {
    if n == 1 {
        "1 type".to_owned()
    } else {
        format!("{n} types")
    }
}

/// Whether pasted text is rows of a table (cells with tabs between, as a spreadsheet
/// copies them), not a value for one cell.
fn is_rows(text: &str) -> bool {
    text.trim_end().contains('\t')
}

/// One cell: a field showing `now`, typed over. Returns what was typed when it is applied
/// (Enter, or leaving the field; Esc leaves it as it was), and whether it has the keyboard.
fn cell(
    ui: &mut egui::Ui,
    typing: &mut Option<(Cell, String)>,
    at: Cell,
    now: &str,
    width: f32,
    label: String,
) -> (Option<String>, bool) {
    let mut text = match typing {
        Some((c, typed)) if *c == at => typed.clone(),
        _ => now.to_owned(),
    };
    let id = egui::Id::new(("types_table_cell", at));
    let field = theme::field(
        ui,
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(width),
    );
    field
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label.clone()));
    // What it says is selected when it takes the keyboard, to type over.
    if field.gained_focus()
        && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id)
    {
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(text.chars().count()),
        );
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), id);
    }
    if field.changed() {
        *typing = Some((at, text));
    }
    let mut applied = None;
    if field.lost_focus()
        && let Some((_, typed)) = typing.take_if(|(c, _)| *c == at)
        && !ui.input(|i| i.key_pressed(egui::Key::Escape))
        && typed.trim() != now
    {
        applied = Some(typed);
    }
    (applied, field.has_focus())
}

/// A column's heading, over a column `width` wide.
fn heading(ui: &mut egui::Ui, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 18.0), egui::Sense::hover());
    let color = theme::neutrals(ui.visuals().dark_mode).secondary;
    let galley = theme::one_line(
        ui.painter(),
        text,
        egui::FontId::proportional(theme::size::CAPTION),
        color,
        width,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

impl TypesTable {
    /// Whether a paste this frame is rows for the table: asked for with the button, or
    /// rows of cells pasted while a cell or nothing has the keyboard. (One value pasted
    /// into a cell is the cell's; anything else pasted is the canvas's.)
    fn takes_paste(&self, ctx: &egui::Context) -> bool {
        let nothing_focused = ctx.memory(|m| m.focused().is_none());
        ctx.input(|i| {
            i.events.iter().any(|e| match e {
                egui::Event::Paste(text) => {
                    self.awaiting_paste || ((self.cell_focused || nothing_focused) && is_rows(text))
                }
                _ => false,
            })
        })
    }
}

impl DriftApp {
    /// Open the types table of a parametric block, asking `ask` under it.
    pub(crate) fn open_types_table(&mut self, block: BlockId, ask: Option<Ask>) {
        self.drawing.types_table = Some(TypesTable {
            block,
            typing: None,
            ask,
            error: None,
            note: None,
            lit: None,
            dragging: None,
            cell_focused: false,
            awaiting_paste: false,
            check: None,
        });
    }

    pub(crate) fn types_table_open(&self) -> bool {
        self.drawing.types_table.is_some()
    }

    /// Whether a paste this frame is rows for the open types table (so not the canvas's).
    pub(crate) fn types_table_takes_paste(&self, ctx: &egui::Context) -> bool {
        self.drawing
            .types_table
            .as_ref()
            .is_some_and(|t| t.takes_paste(ctx))
    }

    /// The copies of the type being edited or asked about in the table, to draw over the
    /// canvas: what the change applies to.
    pub(crate) fn types_table_outline(&self) -> Vec<drift_core::SketchItem> {
        match &self.drawing.types_table {
            Some(t) => match t.lit {
                Some(ty) => self.drawing.editor.type_outline(t.block, Some(ty)),
                None => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    /// The types table, while it is open.
    pub(crate) fn types_table_window(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.drawing.types_table.take() else {
            return;
        };
        // (The block deleted, or drawn plainly again: the window closes.)
        let Some(table) = self.drawing.editor.type_table(t.block) else {
            return;
        };
        let mut act: Option<Act> = None;
        // Rows pasted from a spreadsheet go to the table: asked for with the button, or
        // pasted while a cell or nothing has the keyboard. (One value pasted into a cell is
        // the cell's.)
        let takes = t.takes_paste(ctx);
        let pasted = ctx.input_mut(|i| {
            let mut got = None;
            i.events.retain(|e| match e {
                egui::Event::Paste(text) if takes => {
                    got = Some(text.clone());
                    false
                }
                _ => true,
            });
            got
        });
        if let Some(text) = pasted {
            t.awaiting_paste = false;
            act = Some(Act::Paste(text));
        }
        let dark = ctx.theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        let title = format!("Types of {}", table.block);
        let named = |ty: Option<u32>| -> String {
            ty.and_then(|ty| table.rows.iter().find(|r| r.id == ty))
                .map_or("No type".to_owned(), |r| r.name.clone())
        };
        let mut open = true;
        let mut focused: Option<u32> = None;
        // (A menu of its own that Esc closes this frame was open when the key came.)
        let menu_open = egui::Popup::is_any_open(ctx);
        theme::dialog(ctx, &title)
            .id(egui::Id::new("types_table"))
            .open(&mut open)
            .show(ctx, |ui| {
                if theme::dialog_title(ui, &title, true) {
                    act = Some(Act::Close);
                }
                // (As wide as its columns, up to where it scrolls: a scroll area alone
                // wouldn't widen the window.)
                let columns = table.columns.len() as f32;
                let gap = ui.spacing().item_spacing.x;
                let wide = MOVE + NAME + columns * VALUE + COPIES + 22.0 + (columns + 4.0) * gap;
                let wide = wide + theme::SCROLL_GUTTER;
                ui.set_width(wide.min(SHOWN.x));
                theme::scroll_both(
                    ui,
                    egui::ScrollArea::both()
                        .max_width(SHOWN.x)
                        .max_height(SHOWN.y)
                        .auto_shrink([true, true]),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(MOVE + ui.spacing().item_spacing.x);
                            heading(ui, "Type", NAME);
                            for (_, name) in &table.columns {
                                heading(ui, name, VALUE);
                            }
                            heading(ui, "Copies", COPIES);
                        });
                        for (limit, name) in [
                            (Limit::Min, "Min"),
                            (Limit::Max, "Max"),
                            (Limit::Step, "Step"),
                        ] {
                            ui.horizontal(|ui| {
                                ui.add_space(MOVE + ui.spacing().item_spacing.x);
                                heading(ui, name, NAME);
                                for (v, column) in &table.columns {
                                    // (A yes/no value has no least, most or step.)
                                    if table.yes_no.contains(v) {
                                        ui.allocate_exact_size(
                                            egui::vec2(VALUE, theme::ROW_HEIGHT),
                                            egui::Sense::hover(),
                                        );
                                        continue;
                                    }
                                    let now = self.limit_text(t.block, *v, limit);
                                    let (typed, _) = cell(
                                        ui,
                                        &mut t.typing,
                                        Cell::Limit(limit, *v),
                                        &now,
                                        VALUE,
                                        format!("{name} of {column}"),
                                    );
                                    if let Some(text) = typed {
                                        act = Some(Act::Limit(*v, limit, text));
                                    }
                                }
                            });
                        }
                        ui.separator();
                        let mut rects: Vec<(u32, egui::Rect)> = Vec::new();
                        for (k, row) in table.rows.iter().enumerate() {
                            let line = ui.horizontal(|ui| {
                                if let Some(a) =
                                    self.types_table_row(ui, &mut t, &table, k, row, &mut focused)
                                {
                                    act = Some(a);
                                }
                            });
                            rects.push((row.id, line.response.rect));
                        }
                        // A row dragged by its grip: a line shows where it would go, and
                        // letting go puts it there.
                        if let Some(ty) = t.dragging {
                            let others: Vec<egui::Rect> = rects
                                .iter()
                                .filter(|(id, _)| *id != ty)
                                .map(|(_, r)| *r)
                                .collect();
                            let pointer = ui.input(|i| i.pointer.latest_pos());
                            let to = pointer.map_or(0, |at| {
                                others.iter().filter(|r| r.center().y < at.y).count()
                            });
                            let y = match (others.get(to), others.last()) {
                                (Some(r), _) => r.top() - 2.0,
                                (None, Some(r)) => r.bottom() + 2.0,
                                (None, None) => 0.0,
                            };
                            if let Some(first) = others.first() {
                                ui.painter().hline(
                                    first.x_range(),
                                    y,
                                    egui::Stroke::new(2.0, ui.visuals().selection.bg_fill),
                                );
                            }
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            if !ui.input(|i| i.pointer.primary_down()) {
                                t.dragging = None;
                                if pointer.is_some() {
                                    act = Some(Act::Move(ty, to));
                                }
                            }
                        }
                        if table.rows.is_empty() {
                            theme::hint(ui, "No types yet: add one, or paste rows.");
                        }
                    },
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Add type")
                        .on_hover_text("A new type with the block's values as drawn")
                        .clicked()
                    {
                        act = Some(Act::Add);
                    }
                    if ui
                        .button("Paste rows")
                        .on_hover_text(
                            "Rows copied from a spreadsheet (or Ctrl+V): a type's name, then \
                             its values in the table's order, or under a heading row that \
                             names them. A row named like a type here updates it; any other \
                             is a new type",
                        )
                        .clicked()
                    {
                        t.awaiting_paste = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                    }
                    if ui
                        .button("Copy table")
                        .on_hover_text("The table as rows a spreadsheet takes")
                        .clicked()
                    {
                        act = Some(Act::Copy);
                    }
                    if ui
                        .button("Check types")
                        .on_hover_text(
                            "Draw every type, the copies' own values and each value at its \
                             Min and Max (and every Step between), and list what breaks a \
                             limit or can't be drawn",
                        )
                        .clicked()
                    {
                        act = Some(Act::Check);
                    }
                    if table.untyped > 0
                        && ui
                            .button(format!("Select {} of no type", copies(table.untyped)))
                            .clicked()
                    {
                        act = Some(Act::Select(None));
                    }
                });
                ui.add_space(4.0);
                ui.separator();
                let mut back = false;
                match &mut t.ask {
                    Some(Ask::Delete { ty, replacement }) => {
                        let row = table.rows.iter().find(|r| r.id == *ty);
                        let (name, used, swept, kept) = row.map_or(("", 0, 0, 0), |r| {
                            (r.name.as_str(), r.copies, r.sweeps, r.own)
                        });
                        let mut line = format!(
                            "Delete {name}. Its {} {}",
                            uses(used, swept),
                            become_said(used + swept)
                        );
                        if kept > 0 {
                            line.push_str(&format!(" ({kept} keep the values of their own)"));
                        }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(line).color(n.secondary));
                            egui::ComboBox::from_id_salt("types_table_replacement")
                                .icon(crate::theme::combo_icon)
                                .selected_text(named(*replacement))
                                .show_ui(ui, |ui| {
                                    for r in table.rows.iter().filter(|r| r.id != *ty) {
                                        ui.selectable_value(replacement, Some(r.id), &r.name);
                                    }
                                    ui.selectable_value(replacement, None, "No type");
                                });
                            if ui.button("Cancel").clicked() {
                                back = true;
                            }
                            if theme::danger_button(ui, "Delete type").clicked() {
                                act = Some(Act::Delete(*ty, *replacement));
                            }
                        });
                    }
                    Some(Ask::Replace { from, to }) => {
                        let row = table.rows.iter().find(|r| r.id == *from);
                        let (name, used, swept, kept) = row.map_or(("", 0, 0, 0), |r| {
                            (r.name.as_str(), r.copies, r.sweeps, r.own)
                        });
                        let mut line = match used + swept {
                            1 if used == 1 => format!("The copy of {name} becomes"),
                            1 => format!("The sweep of {name} becomes"),
                            _ => format!("All {} of {name} become", uses(used, swept)),
                        };
                        if kept > 0 {
                            line.push_str(&format!(" ({kept} keep the values of their own)"));
                        }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(line).color(n.secondary));
                            egui::ComboBox::from_id_salt("types_table_replace_with")
                                .icon(crate::theme::combo_icon)
                                .selected_text(named(*to))
                                .show_ui(ui, |ui| {
                                    for r in table.rows.iter().filter(|r| r.id != *from) {
                                        ui.selectable_value(to, Some(r.id), &r.name);
                                    }
                                    ui.selectable_value(to, None, "No type");
                                });
                            if ui.button("Cancel").clicked() {
                                back = true;
                            }
                            if ui.add(theme::primary_button("Replace", dark)).clicked() {
                                act = Some(Act::Replace(*from, *to));
                            }
                        });
                    }
                    None => {
                        // What an edit of the row with the keyboard applies to.
                        let line =
                            match focused.and_then(|ty| table.rows.iter().find(|r| r.id == ty)) {
                                Some(r) if r.copies + r.sweeps == 0 => {
                                    format!("{}: no copy in the drawing is of it", r.name)
                                }
                                Some(r) if r.own == 0 => {
                                    format!("{}: applies to {}", r.name, uses(r.copies, r.sweeps))
                                }
                                Some(r) => format!(
                                    "{}: applies to {} · {} have their own values (kept)",
                                    r.name,
                                    uses(r.copies, r.sweeps),
                                    r.own
                                ),
                                None => "Type over a cell and press Enter. Every copy of the type \
                                     follows."
                                    .to_owned(),
                            };
                        theme::hint(ui, &line);
                    }
                }
                if back {
                    t.ask = None;
                    t.error = None;
                }
                if let Some(e) = &t.error {
                    ui.colored_label(theme::error_color(dark), e);
                } else if let Some(note) = &t.note {
                    theme::hint(ui, note);
                }
                if let Some(check) = &t.check {
                    check_results(ui, check, dark);
                }
            });
        // Esc steps back from a question, and from the table closes the window. (In a cell
        // it leaves the cell: egui has taken its keyboard by now.)
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if escape && act.is_none() && !menu_open && !t.cell_focused {
            if t.ask.is_some() {
                t.ask = None;
                t.error = None;
            } else {
                act = Some(Act::Close);
            }
        }
        if !open {
            act = Some(Act::Close);
        }
        t.cell_focused = focused.is_some();
        // The canvas outlines the copies of the row being edited or asked about.
        let lit = match &t.ask {
            Some(Ask::Delete { ty, .. }) => Some(*ty),
            Some(Ask::Replace { from, .. }) => Some(*from),
            None => focused,
        };
        if lit != t.lit {
            t.lit = lit;
            ctx.request_repaint();
        }
        let Some(act) = act else {
            self.drawing.types_table = Some(t);
            return;
        };
        let now = ctx.input(|i| i.time);
        let block = t.block;
        // (What was checked is the block before this change.)
        if !matches!(act, Act::Check | Act::Copy | Act::Select(_) | Act::Close) {
            t.check = None;
        }
        let ed = &mut self.drawing.editor;
        // What it did (said under the table), or why not.
        let done: Result<Option<String>, String> = match act {
            Act::Close => return,
            Act::Check => match ed.check_types(block) {
                Ok(check) => {
                    t.check = Some(check);
                    Ok(None)
                }
                Err(e) => Err(e.to_string()),
            },
            Act::Limit(v, limit, text) => ed
                .set_value_limit(block, v, limit, &text)
                .map(|outside| {
                    (outside > 0).then(|| {
                        format!(
                            "{} outside the limits now: they keep their values (Check types \
                             lists them)",
                            types(outside)
                        )
                    })
                })
                .map_err(|e| e.to_string()),
            Act::Rename(ty, name) => ed
                .rename_type(block, ty, &name)
                .map(|()| None)
                .map_err(|e| e.to_string()),
            Act::Value(ty, v, text) => ed
                .set_type_values(block, ty, &[(v, text)].into())
                .map(|failed| {
                    (failed > 0).then(|| {
                        format!(
                            "{} can't be drawn with their own values on top of it any more: \
                             they keep the shape they had",
                            copies(failed)
                        )
                    })
                })
                .map_err(|e| e.to_string()),
            Act::Move(ty, to) => ed
                .move_type(block, ty, to)
                .map(|()| None)
                .map_err(|e| e.to_string()),
            Act::Add => {
                let name = (1..)
                    .map(|k| format!("Type {k}"))
                    .find(|name| table.rows.iter().all(|r| r.name != *name))
                    .unwrap_or_default();
                ed.add_type(block, &name, &Default::default())
                    .map(|_| Some(format!("Added {name}: type over its name and values")))
                    .map_err(|e| e.to_string())
            }
            Act::Paste(text) => ed
                .paste_types(block, &text)
                .map(|p| {
                    let mut said = match (p.added, p.updated) {
                        (0, 0) => "The rows pasted are what the table has".to_owned(),
                        (a, 0) => format!("Added {}", types(a)),
                        (0, u) => format!("Updated {}", types(u)),
                        (a, u) => format!("Added {}, updated {}", types(a), types(u)),
                    };
                    if p.failed > 0 {
                        said.push_str(&format!(
                            " · {} can't be drawn with their own values on top any more",
                            copies(p.failed)
                        ));
                    }
                    Some(said)
                })
                .map_err(|e| e.to_string()),
            Act::Copy => {
                ctx.copy_text(ed.types_text(block));
                Ok(Some(format!("Copied {}", types(table.rows.len()))))
            }
            Act::Select(ty) => {
                let picked = ed.select_type(block, ty);
                Ok(Some(format!("Picked {}", copies(picked))))
            }
            Act::Delete(ty, replacement) => ed
                .delete_type(block, ty, replacement)
                .map(|()| {
                    t.ask = None;
                    None
                })
                .map_err(|e| e.to_string()),
            Act::Replace(from, to) => {
                let swept = ed.sweeps_of_type(block, from);
                ed.replace_type(block, Some(from), to)
                    .map(|changed| {
                        t.ask = None;
                        Some(format!("{} now {}", uses(changed, swept), named(to)))
                    })
                    .map_err(|e| e.to_string())
            }
        };
        match done {
            Ok(note) => {
                t.error = None;
                t.note = note;
            }
            Err(e) => {
                t.error = Some(e);
                t.note = None;
            }
        }
        // (What the editor has to say goes to the status bar as ever.)
        if let Some(notice) = self.drawing.editor.out.notice.take() {
            self.set_status(notice, true, now);
        }
        self.drawing.types_table = Some(t);
    }

    /// A limit of one of a block's values, as its cell shows it ("" for none).
    fn limit_text(&self, block: BlockId, v: VariableId, limit: Limit) -> String {
        let ed = &self.drawing.editor;
        let Some(l) = ed.value_limits(block).get(&v).copied() else {
            return String::new();
        };
        let value = match limit {
            Limit::Min => l.min,
            Limit::Max => l.max,
            Limit::Step => l.step,
        };
        let kind = ed
            .doc
            .block(block)
            .and_then(|b| b.sketch.as_ref()?.variable(v).map(|x| x.kind))
            .unwrap_or_default();
        value.map_or_else(String::new, |x| {
            drift_core::units::tidy_expression(&ed.doc.units().literal(kind, x))
        })
    }

    /// One row of the table: its place, its name, its values, its copies and its menu.
    fn types_table_row(
        &self,
        ui: &mut egui::Ui,
        t: &mut TypesTable,
        table: &TypeTable,
        k: usize,
        row: &TableRow,
        focused: &mut Option<u32>,
    ) -> Option<Act> {
        let dark = ui.visuals().dark_mode;
        let n = theme::neutrals(dark);
        let mut act = None;
        ui.allocate_ui_with_layout(
            egui::vec2(MOVE, theme::ROW_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(MOVE);
                ui.spacing_mut().item_spacing.x = 2.0;
                let held = t.dragging == Some(row.id);
                let drag = theme::drag_grip(ui, held, &format!("Drag {} to reorder", row.name))
                    .on_hover_text("Drag to another place in the list of types");
                if drag.drag_started() {
                    t.dragging = Some(row.id);
                }
                let up = ui
                    .add_enabled(k > 0, egui::Button::new("↑").small())
                    .on_hover_text("Move up in the list of types");
                up.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        k > 0,
                        format!("Move {} up", row.name),
                    )
                });
                if up.clicked() {
                    act = Some(Act::Move(row.id, k - 1));
                }
                let last = k + 1 == table.rows.len();
                let down = ui
                    .add_enabled(!last, egui::Button::new("↓").small())
                    .on_hover_text("Move down in the list of types");
                down.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        !last,
                        format!("Move {} down", row.name),
                    )
                });
                if down.clicked() {
                    act = Some(Act::Move(row.id, k + 1));
                }
            },
        );
        let (typed, has) = cell(
            ui,
            &mut t.typing,
            Cell::Name(row.id),
            &row.name,
            NAME,
            format!("Name of type {}", row.name),
        );
        if has {
            *focused = Some(row.id);
        }
        if let Some(name) = typed {
            act = Some(Act::Rename(row.id, name));
        }
        for ((v, column), now) in table.columns.iter().zip(&row.cells) {
            // A yes/no value is a box to tick (#820).
            if let (true, Some(was)) = (
                table.yes_no.contains(v),
                drift_core::units::yes_no_word(now),
            ) {
                ui.allocate_ui_with_layout(
                    egui::vec2(VALUE, theme::ROW_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(VALUE);
                        let mut on = was;
                        let tick = ui
                            .add(crate::theme::Checkbox::new(&mut on, ""))
                            .on_hover_text(format!(
                                "Whether {column} is ticked for {}: every copy of the type \
                                 follows",
                                row.name
                            ));
                        let label = format!("{column} of type {}", row.name);
                        tick.widget_info(move || {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Checkbox,
                                true,
                                was,
                                &label,
                            )
                        });
                        if tick.changed() {
                            let text = if on { "yes" } else { "no" };
                            act = Some(Act::Value(row.id, *v, text.to_owned()));
                        }
                    },
                );
                continue;
            }
            let (typed, has) = cell(
                ui,
                &mut t.typing,
                Cell::Value(row.id, *v),
                now,
                VALUE,
                format!("{column} of type {}", row.name),
            );
            if has {
                *focused = Some(row.id);
            }
            if let Some(text) = typed {
                act = Some(Act::Value(row.id, *v, text));
            }
        }
        ui.allocate_ui_with_layout(
            egui::vec2(COPIES, theme::ROW_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(COPIES);
                if let Some(why) = &row.failed {
                    ui.label(
                        egui::RichText::new("Can't be drawn").color(theme::warning_color(dark)),
                    )
                    .on_hover_text(why);
                } else {
                    let (text, hover) = match (row.copies, row.own) {
                        (0, _) => ("–".to_owned(), "No copy in the drawing is of it".to_owned()),
                        (c, 0) => (c.to_string(), format!("{} in the drawing", copies(c))),
                        (c, own) => (
                            format!("{c} · {own} changed"),
                            format!(
                                "{} in the drawing · {own} with values of their own",
                                copies(c)
                            ),
                        ),
                    };
                    ui.label(egui::RichText::new(text).color(n.secondary))
                        .on_hover_text(hover);
                }
            },
        );
        let (spot, more) = ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::click());
        let more = more.on_hover_text("Its copies, and the type itself");
        more.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("Type options: {}", row.name),
            )
        });
        if more.hovered() {
            ui.painter()
                .rect_filled(spot.shrink(1.0), theme::radius::CONTROL, n.faint);
        }
        crate::icons::glyph(
            ui.painter(),
            egui::Rect::from_center_size(spot.center(), egui::Vec2::splat(14.0)),
            Glyph::More,
            n.secondary,
        );
        // (Offered as what its copies become: the block's first other type.)
        let other = table.rows.iter().map(|r| r.id).find(|r| *r != row.id);
        egui::Popup::menu(&more).show(|ui| {
            if ui
                .add_enabled(
                    row.copies > 0,
                    egui::Button::new(format!("Select its {}", copies(row.copies))),
                )
                .clicked()
            {
                act = Some(Act::Select(Some(row.id)));
                ui.close();
            }
            if ui
                .add_enabled(
                    row.copies + row.sweeps > 0,
                    egui::Button::new("Replace with…"),
                )
                .on_hover_text("Every copy and sweep of this type becomes of another")
                .clicked()
            {
                t.ask = Some(Ask::Replace {
                    from: row.id,
                    to: other,
                });
                t.error = None;
                t.note = None;
                ui.close();
            }
            ui.separator();
            if ui.button("Delete…").clicked() {
                if row.copies + row.sweeps == 0 {
                    act = Some(Act::Delete(row.id, None));
                } else {
                    t.ask = Some(Ask::Delete {
                        ty: row.id,
                        replacement: other,
                    });
                    t.error = None;
                    t.note = None;
                }
                ui.close();
            }
        });
        act
    }
}

/// What Check types found, under the table.
fn check_results(ui: &mut egui::Ui, check: &TypeCheck, dark: bool) {
    let n = theme::neutrals(dark);
    ui.add_space(4.0);
    let tried = if check.drawn == 1 {
        "Drew 1 set of values".to_owned()
    } else {
        format!("Drew {} sets of values", check.drawn)
    };
    let more = if check.cut_short {
        " (stopped there: more were to be tried)"
    } else {
        ""
    };
    if check.problems.is_empty() {
        theme::hint(
            ui,
            &format!("Check types: {tried}{more}. Every one is fine."),
        );
        return;
    }
    let found = if check.problems.len() == 1 {
        "1 problem".to_owned()
    } else {
        format!("{} problems", check.problems.len())
    };
    ui.label(
        egui::RichText::new(format!("Check types: {tried}{more}, {found}"))
            .color(theme::warning_color(dark)),
    );
    theme::scroll(
        ui,
        egui::ScrollArea::vertical()
            .id_salt("types_table_check")
            .max_height(140.0),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for p in &check.problems {
                let mut line = egui::text::LayoutJob::default();
                let font = egui::FontId::proportional(theme::size::BODY);
                line.append(&p.what, 0.0, egui::TextFormat::simple(font.clone(), n.text));
                line.append(
                    &format!("  {}", p.why),
                    0.0,
                    egui::TextFormat::simple(font, n.secondary),
                );
                ui.label(line);
            }
        },
    );
}

#[cfg(test)]
mod uses_tests {
    use super::*;

    #[test]
    fn what_a_type_is_used_by_is_said_in_words() {
        let said = [(1, 0), (2, 0), (0, 1), (0, 3), (1, 2)].map(|(c, s)| uses(c, s));
        let want = [
            "1 copy",
            "2 copies",
            "1 sweep",
            "3 sweeps",
            "1 copy and 2 sweeps",
        ];
        assert_eq!(said, want);
    }
}
