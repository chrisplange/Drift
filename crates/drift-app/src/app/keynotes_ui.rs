//! Keynotes in the app: the window that edits the drawing's list of them, the picker that puts one
//! on a sheet or gives a note another, and their section in Drawing settings.

use std::collections::BTreeMap;

use drift_core::keynotes::{self, NoteShows, folded, next_key};
use drift_core::{Keynote, KeynoteId, SheetAnnotation, SheetAnnotationId, SheetId};
use drift_edit::keynotes::{Rows, decode, list_text, read_rows};
use eframe::egui;

use crate::*;

/// The window's columns: a key's field, a group's, and how many notes use it.
const WIDTH: f32 = 640.0;
const KEY: f32 = 100.0;
const GROUP: f32 = 140.0;
const USES: f32 = 40.0;
const DELETE: f32 = 26.0;
/// How many rows show before the list scrolls.
const ROWS: f32 = 12.0;
/// The picker's width, and how many of its rows show.
const PICKER: f32 = 340.0;
const PICKER_ROWS: f32 = 10.0;

/// The files a list is read from.
pub(crate) const KEYNOTES_FILE: FileType = FileType {
    name: "Keynotes",
    extensions: &["txt", "tsv"],
};

/// A field of a row of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Field {
    Key,
    Text,
    Group,
}

impl Field {
    const ALL: [Field; 3] = [Field::Key, Field::Text, Field::Group];

    fn label(self) -> &'static str {
        match self {
            Field::Key => "Key",
            Field::Text => "Text",
            Field::Group => "Group",
        }
    }

    fn of(self, k: &mut Keynote) -> &mut String {
        match self {
            Field::Key => &mut k.key,
            Field::Text => &mut k.text,
            Field::Group => &mut k.group,
        }
    }
}

/// The list as the window and the picker show it: worked out again when the drawing changes.
#[derive(Default)]
struct Listed {
    drawing: u64,
    order: Vec<KeynoteId>,
    /// How many notes use each, and on which sheets.
    uses: BTreeMap<KeynoteId, (usize, String)>,
}

impl Listed {
    fn refresh(&mut self, doc: &drift_core::Document) {
        if self.drawing == doc.structure() {
            return;
        }
        self.drawing = doc.structure();
        self.order = doc.keynotes_in_order().iter().map(|(id, _)| *id).collect();
        let on = |(id, (n, on)): (KeynoteId, (usize, Vec<&str>))| (id, (n, on.join(", ")));
        self.uses = doc.keynote_uses().into_iter().map(on).collect();
    }

    /// Those that `search` finds, in any case, in their key, text or group.
    fn found(&self, doc: &drift_core::Document, search: &str) -> Vec<KeynoteId> {
        let search = search.trim().to_lowercase();
        let has = |s: &String| s.to_lowercase().contains(&search);
        let ids = self.order.iter().copied();
        ids.filter(|id| {
            search.is_empty()
                || doc
                    .keynote(*id)
                    .is_some_and(|k| has(&k.key) || has(&k.text) || has(&k.group))
        })
        .collect()
    }
}

/// The Keynotes window, while open.
#[derive(Default)]
pub(crate) struct KeynotesWindow {
    listed: Listed,
    pub(crate) search: String,
    /// The field being typed in, and what is typed.
    typing: Option<((KeynoteId, Field), String)>,
    /// The one being made, in the first row.
    new: Keynote,
    /// The new one's key takes the keyboard.
    focus_new: bool,
    /// What was refused, or done (`false`).
    said: Option<(String, bool)>,
    /// A field of the window had the keyboard last frame (rows pasted then are the list's).
    focused: bool,
    /// The field being typed in was there to be typed in this frame.
    seen: bool,
    /// What was typed was refused this frame.
    refused: bool,
    /// The row to bring into sight: its key was changed, which put it elsewhere.
    show: Option<KeynoteId>,
}

/// What the picker is choosing for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickFor {
    /// To put on the sheet shown.
    Place,
    /// A note that is there.
    Note(SheetId, SheetAnnotationId),
}

/// The picker, while open.
pub(crate) struct KeynotePicker {
    at: egui::Pos2,
    what: PickFor,
    listed: Listed,
    search: String,
    /// The row lit, among those the search leaves.
    cursor: usize,
    fresh: bool,
    /// A new keynote being typed.
    adding: Option<Keynote>,
    error: Option<String>,
    /// Its search field, for Enter there.
    field: Option<egui::Id>,
}

/// "1 note", "3 notes".
fn notes(n: usize) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} note{s}")
}

fn count_text(n: usize) -> String {
    match n {
        0 => "No keynotes".to_owned(),
        1 => "1 keynote".to_owned(),
        n => format!("{n} keynotes"),
    }
}

/// What putting rows in the list did.
fn put_text(from: &str, (new, changed): (usize, usize), left_out: usize) -> String {
    let mut parts = Vec::new();
    if new > 0 {
        parts.push(format!("{new} new"));
    }
    if changed > 0 {
        parts.push(format!("{changed} changed"));
    }
    if parts.is_empty() {
        parts.push("nothing new".to_owned());
    }
    if left_out > 0 {
        let s = if left_out == 1 { "" } else { "s" };
        parts.push(format!("{left_out} row{s} without a usable key left out"));
    }
    format!("{from}: {}", parts.join(", "))
}

/// One line of a keynote: its key, then its text.
fn line(k: &Keynote) -> String {
    format!("{}  {}", k.key, k.text).trim_end().to_owned()
}

impl DriftApp {
    /// The keynote the Note tool puts on the sheet, while one is in hand.
    pub(crate) fn keynote_in_hand(&self) -> Option<KeynoteId> {
        let on = self.drawing.view.sheet_preview && self.tool.kind() == ToolKind::Note;
        let id = self.drawing.view.keynote_tool.filter(|_| on)?;
        self.drawing.editor.doc.keynote(id).map(|_| id)
    }

    /// What the status bar says with a keynote in hand.
    pub(crate) fn keynote_hint(&self, id: KeynoteId) -> String {
        if self.tool.is_busy() {
            return "Click where it goes \u{b7} Shift+click for another leader \u{b7} Esc cancels"
                .to_owned();
        }
        let doc = &self.drawing.editor.doc;
        let key = doc.keynote(id).map_or("", |k| k.key.as_str());
        format!(
            "Keynote {key}: click geometry for a leader (Alt+click: to that spot), or where it \
             goes \u{b7} Esc for Select"
        )
    }

    pub(crate) fn open_keynotes(&mut self) {
        self.drawing.keynote_picker = None;
        if self.drawing.keynotes_window.is_none() {
            self.drawing.keynotes_window = Some(KeynotesWindow::default());
        }
    }

    /// Open the picker with its top left corner at `at`.
    pub(crate) fn open_keynote_picker(&mut self, at: egui::Pos2, what: PickFor) {
        self.drawing.keynote_picker = Some(KeynotePicker {
            at,
            what,
            listed: Listed::default(),
            search: String::new(),
            cursor: 0,
            fresh: true,
            adding: None,
            error: None,
            field: None,
        });
    }

    pub(crate) fn keynote_picker_open(&self) -> bool {
        self.drawing.keynote_picker.is_some()
    }

    /// The drawing's keynotes in Drawing settings: how many, and the way to them.
    pub(crate) fn keynotes_section(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Keynotes");
        ui.horizontal(|ui| {
            ui.label(count_text(self.drawing.editor.doc.keynotes().len()));
            if ui.button("Edit keynotes\u{2026}").clicked() {
                self.open_keynotes();
            }
        });
    }

    /// Read a file of keynotes into the list.
    pub(crate) fn import_keynotes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        let rows = read_rows(&decode(bytes), &self.drawing.editor.doc, false)?;
        self.put_keynote_rows(&rows, "Import keynotes", &format!("Imported {name}"))
    }

    fn put_keynote_rows(&mut self, rows: &Rows, label: &str, from: &str) -> Result<String, String> {
        let ed = &mut self.drawing.editor;
        let done = ed.put_keynotes(rows, label).map_err(|e| e.to_string())?;
        Ok(put_text(from, done, rows.left_out))
    }

    /// Whether a paste this frame is rows for the open window.
    pub(crate) fn keynotes_take_paste(&self, ctx: &egui::Context) -> bool {
        let Some(w) = &self.drawing.keynotes_window else {
            return false;
        };
        let free = w.focused || ctx.memory(|m| m.focused().is_none());
        free && ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(text) if text.trim_end().contains('\t')))
        })
    }

    /// Whether Esc is the picker's, or the window's: it is in front, or typed in.
    pub(crate) fn keynotes_take_escape(&self, ctx: &egui::Context) -> bool {
        let front = || {
            let top = ctx.memory(|m| m.areas().top_layer_id(egui::Order::Middle));
            top.is_some_and(|l| l.id == egui::Id::new("keynotes"))
        };
        let window = self.drawing.keynotes_window.as_ref();
        self.keynote_picker_open() || window.is_some_and(|w| w.focused || front())
    }

    pub(crate) fn keynotes_open(&self) -> bool {
        self.drawing.keynotes_window.is_some()
    }

    /// The Keynotes window, while it is open.
    pub(crate) fn keynotes_window(&mut self, ctx: &egui::Context) {
        if !self.keynotes_open() {
            return;
        }
        let takes = self.keynotes_take_paste(ctx);
        let Some(mut w) = self.drawing.keynotes_window.take() else {
            return;
        };
        if takes {
            let pasted = ctx.input_mut(|i| {
                let mut got = None;
                i.events.retain(|e| match e {
                    egui::Event::Paste(text) => {
                        got = Some(text.clone());
                        false
                    }
                    _ => true,
                });
                got
            });
            if let Some(text) = pasted {
                let done = read_rows(&text, &self.drawing.editor.doc, true)
                    .and_then(|rows| self.put_keynote_rows(&rows, "Paste keynotes", "Pasted"));
                w.said = Some(match done {
                    Ok(said) => (said, false),
                    Err(e) => (e, true),
                });
            }
        }
        w.listed.refresh(&self.drawing.editor.doc);
        w.focused = false;
        w.seen = false;
        w.refused = false;
        let (mut open, mut close) = (true, false);
        let popup_open = egui::Popup::is_any_open(ctx);
        theme::dialog(ctx, "Keynotes")
            .id(egui::Id::new("keynotes"))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                close = theme::dialog_title(ui, "Keynotes", true);
                ui.label(
                    egui::RichText::new(
                        "One list for the drawing. A change here changes every note and legend \
                         that uses it.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                let find = theme::search_field(ui, &mut w.search, "Find a keynote", WIDTH);
                w.focused |= find.has_focus();
                ui.add_space(4.0);
                self.new_keynote_row(ui, &mut w);
                ui.separator();
                self.keynote_rows(ui, &mut w);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Import\u{2026}")
                        .on_hover_text(
                            "A tab-separated text file: key, text, group. Revit's keynote file \
                             works too",
                        )
                        .clicked()
                    {
                        self.pick_file(crate::app::document::Picking::Keynotes);
                    }
                    let some = !w.listed.order.is_empty();
                    if ui
                        .add_enabled(some, egui::Button::new("Copy list"))
                        .on_hover_text("Copy the list as rows for a spreadsheet or another drawing")
                        .clicked()
                    {
                        ui.ctx().copy_text(list_text(&self.drawing.editor.doc));
                        w.said = Some(("Copied the list".into(), false));
                    }
                });
                let dark = ui.visuals().dark_mode;
                match &w.said {
                    Some((said, true)) => ui.colored_label(theme::error_color(dark), said),
                    Some((said, false)) => ui.weak(said),
                    None => ui.weak("Paste rows from a spreadsheet here: key, text, group."),
                };
            });
        // What is typed in a row that is no longer in sight, or as the window closes, is kept.
        if (!w.seen || close || !open)
            && let Some(((id, field), typed)) = w.typing.take()
            && let Some(mut now) = self.drawing.editor.doc.keynote(id).cloned()
        {
            *field.of(&mut now) = typed;
            self.apply_keynote(&mut w, id, &now, false);
        }
        // (The window that would say why it was refused is gone.)
        if (close || !open) && w.refused {
            let said = w.said.take().map(|(said, _)| said).unwrap_or_default();
            self.set_status(
                format!("Keynote not changed: {said}"),
                true,
                ctx.input(|i| i.time),
            );
        }
        // (Esc in a field only leaves it.)
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let idle = !popup_open && !ctx.text_edit_focused() && !self.text_was_focused;
        if open && !close && !(escape && idle && !self.keynote_picker_open()) {
            self.drawing.keynotes_window = Some(w);
        }
    }

    /// The window's first row, where a new keynote is typed.
    fn new_keynote_row(&mut self, ui: &mut egui::Ui, w: &mut KeynotesWindow) {
        let mut add = false;
        let text = text_width(ui);
        ui.horizontal(|ui| {
            let key = egui::TextEdit::singleline(&mut w.new.key).hint_text("Key");
            let key = theme::field(ui, key.desired_width(KEY));
            if std::mem::take(&mut w.focus_new) {
                key.request_focus();
            }
            let words = egui::TextEdit::singleline(&mut w.new.text).hint_text("Text");
            let words = theme::field(ui, words.desired_width(text));
            let group = egui::TextEdit::singleline(&mut w.new.group).hint_text("Group");
            let group = theme::field(ui, group.desired_width(GROUP));
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            for field in [&key, &words, &group] {
                add |= enter && field.lost_focus();
                w.focused |= field.has_focus();
            }
            add |= ui
                .button("Add")
                .on_hover_text("Add this keynote to the list (Enter)")
                .clicked();
        });
        if add {
            match self.drawing.editor.new_keynote(&w.new) {
                Ok(_) => {
                    w.said = None;
                    // (The next in its group follows it.)
                    w.new = Keynote {
                        key: next_key(&w.new.key)
                            .filter(|k| self.drawing.editor.doc.keynote_by_key(k).is_none())
                            .unwrap_or_default(),
                        text: String::new(),
                        group: std::mem::take(&mut w.new.group),
                    };
                    w.listed.refresh(&self.drawing.editor.doc);
                }
                Err(e) => w.said = Some((e.to_string(), true)),
            }
            w.focus_new = true;
        }
    }

    /// The window's rows, one for each keynote found.
    fn keynote_rows(&mut self, ui: &mut egui::Ui, w: &mut KeynotesWindow) {
        let found = w.listed.found(&self.drawing.editor.doc, &w.search);
        let tall = theme::ROW_HEIGHT.max(ui.spacing().interact_size.y);
        let step = tall + ui.spacing().item_spacing.y;
        // As tall as the whole list wants, whatever is searched for: the window, centered as it
        // is, would otherwise move at each letter typed. (The rest of it is some 260 points.)
        let most = ui.ctx().content_rect().height() - 260.0;
        let rows = (w.listed.order.len() as f32).min(ROWS);
        let room = (rows * step).min(most.max(3.0 * step));
        if found.is_empty() {
            let said = if w.listed.order.is_empty() {
                "No keynotes yet. Add one, import a file, or paste rows from a spreadsheet."
            } else {
                "No keynote matches"
            };
            ui.allocate_ui(egui::vec2(ui.available_width(), room), |ui| {
                ui.set_min_height(room);
                theme::hint(ui, said);
            });
            return;
        }
        let text = text_width(ui);
        let mut change: Option<(KeynoteId, Keynote)> = None;
        let mut delete = None;
        let list = egui::ScrollArea::vertical()
            .max_height(room)
            .min_scrolled_height(room)
            .auto_shrink([false, false]);
        let show = w.show.take();
        let list = match show.and_then(|id| found.iter().position(|f| *f == id)) {
            Some(k) => list.vertical_scroll_offset((k as f32 - room / step / 2.0).max(0.0) * step),
            None => list,
        };
        theme::scroll_rows(ui, list, tall, found.len(), |ui, rows| {
            for id in found.get(rows).unwrap_or_default() {
                let Some(was) = self.drawing.editor.doc.keynote(*id) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    ui.set_height(tall);
                    for field in Field::ALL {
                        let width = match field {
                            Field::Key => KEY,
                            Field::Text => text,
                            Field::Group => GROUP,
                        };
                        let mut now = was.clone();
                        if let Some(typed) = cell(ui, w, (*id, field), &now, width) {
                            *field.of(&mut now) = typed;
                            change = Some((*id, now));
                        }
                    }
                    let used = w.listed.uses.get(id);
                    let n = used.map_or(0, |u| u.0);
                    let size = egui::vec2(USES, tall);
                    let count = egui::RichText::new(n.to_string()).weak();
                    let count = ui.add_sized(size, egui::Label::new(count));
                    if let Some((_, on)) = used {
                        count.on_hover_text(format!("{} on {on}", notes(n)));
                    }
                    let tip = match n {
                        0 => "Delete".to_owned(),
                        n => format!("Delete. {} that use it will read ?", notes(n)),
                    };
                    if theme::delete_button(ui, "\u{d7}", &tip).clicked() {
                        delete = Some((*id, n));
                    }
                });
            }
        });
        if let Some((id, now)) = change {
            // (Clicked away from, the list stays as it is under the pointer.)
            let keys = [egui::Key::Enter, egui::Key::Tab];
            let follow = ui.input(|i| keys.iter().any(|k| i.key_pressed(*k)));
            self.apply_keynote(w, id, &now, follow);
        }
        if let Some((id, n)) = delete {
            let key = self.drawing.editor.doc.keynote(id).map(|k| k.key.clone());
            self.drawing.editor.delete_keynote(id);
            let key = key.unwrap_or_default();
            let said = match n {
                0 => format!("Deleted {key}"),
                1 => format!("Deleted {key}: 1 note reads ? now"),
                n => format!("Deleted {key}: {n} notes read ? now"),
            };
            w.said = Some((said, false));
        }
    }

    /// Change keynote `id` as typed in the window, or say why not. `follow`: bring its row into
    /// sight if that is elsewhere now.
    fn apply_keynote(
        &mut self,
        w: &mut KeynotesWindow,
        id: KeynoteId,
        now: &Keynote,
        follow: bool,
    ) {
        let was = self.drawing.editor.doc.keynote(id).map(|k| k.key.clone());
        let done = self.drawing.editor.change_keynote(id, now);
        // (With another key it may be elsewhere in the list.)
        if follow && done.is_ok() && was.as_deref() != Some(now.key.trim()) {
            w.show = Some(id);
        }
        w.refused = done.is_err();
        w.said = done.err().map(|e| (e.to_string(), true));
    }

    /// The picker, while it is open.
    pub(crate) fn keynote_picker(&mut self, ctx: &egui::Context) {
        // The one in hand is gone from the list (undone, deleted): the tool is put down.
        let doc = &self.drawing.editor.doc;
        let gone = |k: KeynoteId| doc.keynote(k).is_none();
        if self.drawing.view.keynote_tool.is_some_and(gone) {
            self.set_tool(ToolKind::Select);
        }
        let Some(mut p) = self.drawing.keynote_picker.take() else {
            return;
        };
        if !self.drawing.view.sheet_preview {
            return;
        }
        let doc = &self.drawing.editor.doc;
        let has = match p.what {
            PickFor::Place => None,
            PickFor::Note(sheet, id) => match doc.sheet_annotation(sheet, id) {
                Some(SheetAnnotation::Note { keynote, .. }) => Some(*keynote),
                _ => return,
            },
        };
        p.listed.refresh(doc);
        let found = p.listed.found(doc, &p.search);
        if p.fresh {
            let now = has.flatten().or(self.drawing.view.keynote_tool);
            p.cursor = found.iter().position(|id| Some(*id) == now).unwrap_or(0);
        }
        let menu_open = egui::Popup::is_any_open(ctx);
        let (mut chosen, mut close, mut edit): (Option<Option<KeynoteId>>, _, _) =
            (None, false, false);
        let mut stepped = false;
        if p.adding.is_none() && !found.is_empty() {
            let (down, up, enter) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            stepped = down || up;
            if down {
                p.cursor = (p.cursor + 1).min(found.len() - 1);
            }
            if up {
                p.cursor = p.cursor.saturating_sub(1);
            }
            // (On a button, Enter is the button's.)
            let on = ctx.memory(|m| m.focused());
            if enter && !p.fresh && (on.is_none() || on == p.field) {
                chosen = found.get(p.cursor).map(|id| Some(*id));
            }
        }
        p.cursor = p.cursor.min(found.len().saturating_sub(1));
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let dark = ctx.theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        let style = ctx.style_of(ctx.theme());
        let tall = theme::ROW_HEIGHT;
        let screen = ctx.content_rect().shrink(8.0);
        let mut at = p.at;
        at.x = at.x.min(screen.right() - PICKER - 18.0).max(screen.left());
        at.y =
            at.y.min(screen.bottom() - tall * (PICKER_ROWS + 4.0))
                .max(screen.top());
        let mut added = None;
        let area = egui::Area::new(egui::Id::new("keynote_picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(false)
            .show(ctx, |ui| {
                egui::Frame::popup(&style)
                    .fill(n.raised)
                    .stroke(egui::Stroke::new(1.0, n.control_border))
                    .corner_radius(theme::radius::MENU)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(PICKER);
                        let field =
                            theme::search_field(ui, &mut p.search, "Find a keynote", PICKER);
                        p.field = Some(field.id);
                        if p.fresh {
                            field.request_focus();
                        }
                        if field.changed() {
                            p.cursor = 0;
                        }
                        ui.add_space(4.0);
                        if p.listed.order.is_empty() {
                            theme::hint(ui, "No keynotes yet: add one");
                        } else if found.is_empty() {
                            theme::hint(ui, "No keynote matches");
                        }
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let list = egui::ScrollArea::vertical().max_height(tall * PICKER_ROWS);
                        let list = if stepped || p.fresh {
                            // (The one lit is kept in sight.)
                            let middle = p.cursor as f32 - PICKER_ROWS / 2.0;
                            list.vertical_scroll_offset((middle * tall).max(0.0))
                        } else {
                            list
                        };
                        theme::scroll_rows(ui, list, tall, found.len(), |ui, rows| {
                            for k in rows {
                                let Some(note) = found.get(k).and_then(|id| doc.keynote(*id))
                                else {
                                    continue;
                                };
                                let words = line(note);
                                let (rect, row) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), tall),
                                    egui::Sense::click(),
                                );
                                row.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        words.clone(),
                                    )
                                });
                                if moved && row.hovered() {
                                    p.cursor = k;
                                }
                                theme::paint_row(ui, rect, k == p.cursor, false);
                                let color = ui.visuals().text_color();
                                let set = theme::one_line(
                                    ui.painter(),
                                    &words,
                                    egui::FontId::proportional(theme::size::BODY),
                                    color,
                                    rect.width() - 12.0,
                                );
                                let y = rect.center().y - set.size().y / 2.0;
                                let at = egui::pos2(rect.left() + 6.0, y);
                                ui.painter().galley(at, set, color);
                                let group = &note.group;
                                let row = if group.is_empty() {
                                    row.on_hover_text(&words)
                                } else {
                                    row.on_hover_text(format!("{words}\n{group}"))
                                };
                                if row.clicked() {
                                    chosen = found.get(k).map(|id| Some(*id));
                                }
                            }
                        });
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.separator();
                        if let Some(new) = &mut p.adding {
                            let mut add = false;
                            ui.horizontal(|ui| {
                                let key = egui::TextEdit::singleline(&mut new.key);
                                let key =
                                    theme::field(ui, key.hint_text("Key").desired_width(60.0));
                                let text = egui::TextEdit::singleline(&mut new.text);
                                let room = (ui.available_width() - 60.0).max(60.0);
                                let text =
                                    theme::field(ui, text.hint_text("Text").desired_width(room));
                                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                add |= enter && (key.lost_focus() || text.lost_focus());
                                if ui.ctx().memory(|m| m.focused().is_none()) && !add {
                                    if new.key.is_empty() { &key } else { &text }.request_focus();
                                }
                                add |= ui.button("Add").clicked();
                            });
                            if add {
                                added = Some(new.clone());
                            }
                        } else {
                            ui.horizontal(|ui| {
                                if ui
                                    .button("New")
                                    .on_hover_text("Add a keynote to the list, and choose it")
                                    .clicked()
                                {
                                    // (After the last in the lit one's group.)
                                    let lit = found.get(p.cursor).and_then(|id| doc.keynote(*id));
                                    p.adding = Some(following(doc, &p.listed.order, lit));
                                    ui.ctx().memory_mut(|m| m.stop_text_input());
                                }
                                edit = ui.button("Edit keynotes\u{2026}").clicked();
                                if has.is_some_and(|k| k.is_some()) && ui.button("None").clicked() {
                                    chosen = Some(None);
                                }
                            });
                        }
                        if let Some(e) = &p.error {
                            ui.colored_label(theme::error_color(dark), e);
                        }
                    });
            });
        if let Some(new) = added {
            match self.drawing.editor.new_keynote(&new) {
                Ok(id) => chosen = Some(Some(id)),
                Err(e) => p.error = Some(e.to_string()),
            }
        }
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if escape && !menu_open {
            if p.adding.take().is_some() {
                p.error = None;
            } else {
                close = true;
            }
        }
        close |= !p.fresh && area.response.clicked_elsewhere() && !menu_open;
        p.fresh = false;
        if edit {
            self.open_keynotes();
        } else if let Some(id) = chosen {
            self.use_keynote(p.what, id);
        } else if !close {
            self.drawing.keynote_picker = Some(p);
        }
    }

    /// What was chosen in the picker: a keynote to put on the sheet, or a note's (`None`: none).
    fn use_keynote(&mut self, what: PickFor, id: Option<KeynoteId>) {
        match what {
            PickFor::Place => {
                if let Some(id) = id {
                    self.set_tool(ToolKind::Note);
                    self.drawing.view.keynote_tool = Some(id);
                }
            }
            PickFor::Note(sheet, note) => {
                let doc = &self.drawing.editor.doc;
                let Some(mut a) = doc.sheet_annotation(sheet, note).cloned() else {
                    return;
                };
                if let SheetAnnotation::Note {
                    text,
                    style,
                    keynote,
                    ..
                } = &mut a
                {
                    let was = text.clone();
                    match id.and_then(|id| doc.keynote(id)) {
                        Some(_) if keynotes::in_text(text) => {}
                        Some(_) => {
                            let gap = text.chars().last().is_some_and(|c| !c.is_whitespace());
                            let gap = if gap { " " } else { "" };
                            text.push_str(&format!("{gap}{}", NoteShows::Key.text()));
                        }
                        // Without one, it says what it said in words of its own.
                        None => {
                            let had = keynote.and_then(|k| doc.keynote(k));
                            *text = drift_core::title_template::fill_tokens(text, |t| match t {
                                "keynote" => had.map(|k| k.key.clone()),
                                "keynote_text" => had.map(|k| k.said().to_owned()),
                                _ => None,
                            });
                        }
                    }
                    *keynote = id;
                    let runs = &style.runs;
                    style.runs = drift_core::note_runs::followed_runs(runs, &was, text, None);
                }
                let ed = &mut self.drawing.editor;
                let _ = ed.set_sheet_annotation(sheet, note, a, "Change keynote");
            }
        }
    }

    /// A note's rows for its keynote, in the Inspector: which it is, and what of it the note
    /// shows. Left out while there is nothing to choose.
    pub(crate) fn note_keynote_rows(
        &mut self,
        ui: &mut egui::Ui,
        (sheet, id): (SheetId, SheetAnnotationId),
        (text, style, keynote): (&mut String, &mut drift_core::NoteStyle, Option<KeynoteId>),
    ) {
        let doc = &self.drawing.editor.doc;
        let writes = keynotes::in_text(text);
        if keynote.is_none() && !writes && doc.keynotes().len() == 0 {
            return;
        }
        let of = keynote.and_then(|k| doc.keynote(k));
        let shown = match of {
            Some(k) => line(k),
            None if writes => "Missing".to_owned(),
            None => "None".to_owned(),
        };
        let mut open = None;
        theme::row(ui, "Keynote", |ui| {
            let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
            let button = ui
                .add_sized(size, egui::Button::new(shown).truncate())
                .on_hover_text("The keynote this note's key and text come from");
            if button.clicked() {
                open = Some(button.rect.left_bottom() + egui::vec2(0.0, 4.0));
            }
        });
        if of.is_some() {
            let now = NoteShows::of(text);
            theme::row(ui, "Shows", |ui| {
                egui::ComboBox::from_id_salt("note-keynote-shows")
                    .icon(crate::theme::combo_icon)
                    .selected_text(now.map_or("Its own words", NoteShows::label))
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for s in NoteShows::ALL {
                            if ui.selectable_label(now == Some(s), s.label()).clicked()
                                && now != Some(s)
                            {
                                s.text().clone_into(text);
                                s.suit(style);
                            }
                        }
                    });
            });
        }
        if let Some(at) = open {
            self.open_keynote_picker(at, PickFor::Note(sheet, id));
        }
    }
}

/// How wide a row's text is: what its other fields and the list's scroll bar leave.
fn text_width(ui: &egui::Ui) -> f32 {
    let gaps = 5.0 * ui.spacing().item_spacing.x;
    WIDTH - KEY - GROUP - USES - DELETE - gaps - theme::SCROLL_GUTTER
}

/// The keynote a new one starts as: in `lit`'s group, its key after the last one there.
fn following(doc: &drift_core::Document, order: &[KeynoteId], lit: Option<&Keynote>) -> Keynote {
    let Some(lit) = lit else {
        return Keynote::default();
    };
    let mut mates = order.iter().rev().filter_map(|id| doc.keynote(*id));
    let last = mates.find(|k| folded(&k.group) == folded(&lit.group));
    let key = last.and_then(|k| next_key(&k.key));
    Keynote {
        key: key
            .filter(|k| doc.keynote_by_key(k).is_none())
            .unwrap_or_default(),
        text: String::new(),
        group: lit.group.clone(),
    }
}

/// One field of a row, `wide`. What was typed in it, when it is left or Enter is pressed (Esc
/// leaves it as it was).
fn cell(
    ui: &mut egui::Ui,
    w: &mut KeynotesWindow,
    at: (KeynoteId, Field),
    keynote: &Keynote,
    wide: f32,
) -> Option<String> {
    let mut keynote = keynote.clone();
    let key = keynote.key.clone();
    let now = std::mem::take(at.1.of(&mut keynote));
    let mut text = match &w.typing {
        Some((c, typed)) if *c == at => typed.clone(),
        _ => now.clone(),
    };
    let edit = egui::TextEdit::singleline(&mut text)
        .id(egui::Id::new(("keynote_cell", at)))
        .desired_width(wide);
    let field = theme::field(ui, edit);
    let label = format!("{} of {key}", at.1.label());
    field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &label));
    if field.changed() {
        w.typing = Some((at, text));
    }
    w.focused |= field.has_focus();
    w.seen |= field.has_focus() && w.typing.as_ref().is_some_and(|(c, _)| *c == at);
    let left = field.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape));
    if field.lost_focus()
        && let Some((_, typed)) = w.typing.take_if(|(c, _)| *c == at)
        && left
        && typed.trim() != now
    {
        return Some(typed);
    }
    if !field.has_focus() && !now.is_empty() {
        field.on_hover_text(now);
    }
    None
}
