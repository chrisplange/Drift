//! The title block template editor (#846), opened by Edit… in Sheet setup: the sheet's title
//! block as it is drawn, where a click picks an item and a drag moves or resizes it, over a
//! list of the items and the picked one's settings.
//!
//! It works on a copy. Apply puts it on the sheet as one undo step, Save as… writes it to a
//! `.drifttb` file, and Cancel lets it go; it has an undo of its own until then.

use std::sync::Arc;

use drift_core::sheets::TitleFields;
use drift_core::title_template::edit::{FARTHEST, Grip, ItemKind, near, snap_shift};
use drift_core::{
    Bounds, DVec2, PaperSize, Pin, Project, Revision, RevisionTable, Rgb, Sheet, SheetId,
    SheetMasterId, TemplateBorder, TemplateDraw, TemplateItem, TextAlign, TextLook, TitleBlock,
    TitleBlockTemplate,
};
use eframe::egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::sheet_setup::paper_label;
use crate::colour::{Follows, Unset, colour_button};
use crate::*;

/// The window's title and, by it, its id.
pub(crate) const EDITOR: &str = "Edit title block";
/// How near (points) the pointer takes a grip or a line, and an edge takes a dragged one.
const NEAR: f32 = 6.0;
/// Drags move in steps of this (mm) where no edge is near.
const STEP: f64 = 0.5;
/// How many steps back its own undo goes.
const UNDO_DEPTH: usize = 200;
/// Stands in for the logo of a drawing that has none.
const SAMPLE_LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 10"><rect x="0" y="0" width="30" height="10" fill="#c8ccd2"/></svg>"##;

/// What the preview shows, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Zoom {
    /// The whole sheet.
    Sheet,
    /// The title block, this many times as large as fits.
    Block(f32),
}

/// A drag under way in the preview.
#[derive(Clone, Debug)]
struct Drag {
    index: usize,
    /// The item as it was when the drag began.
    was: TemplateItem,
    /// The grip dragged, or none for the whole item.
    grip: Option<Grip>,
    /// Where it was taken (mm from the block's corner, as shown).
    from: DVec2,
}

/// The editor, while it is open.
pub(crate) struct TitleBlockEditor {
    /// The sheet it is shown on, which Apply changes.
    sheet: SheetId,
    /// The master it is for instead, if it is: Apply changes that.
    master: Option<SheetMasterId>,
    /// The template as it was opened, and the sheet's title block then.
    start: TitleBlockTemplate,
    was: (TitleBlock, Option<TitleBlockTemplate>),
    pub(crate) template: TitleBlockTemplate,
    /// The item picked, or none for the block's own settings.
    pub(crate) picked: Option<usize>,
    /// The paper it is shown on.
    paper: PaperSize,
    portrait: bool,
    /// Shown as in a drawing with a logo.
    logo: bool,
    /// Which items are drawn on the paper shown, by index.
    drawn: Vec<bool>,
    /// An item was picked in the list or added: the preview scrolls to it and takes the keys.
    reveal: bool,
    /// Come to the front of the other windows.
    raise: bool,
    /// Told apart from every other list of items there has been: a field's own undo, kept by
    /// egui under its id, never brings in what was typed for another item.
    round: u64,
    /// What had the keyboard last: a step of the undo ends as it moves on.
    focus: Option<egui::Id>,
    /// The item the list last showed as picked: another is scrolled to.
    listed: Option<usize>,
    zoom: Zoom,
    drag: Option<Drag>,
    /// Closing was asked for with changes made: waiting for a yes.
    asking: bool,
    /// Its own undo: the templates before each step, and those undone. `settled` is the one
    /// the last step ended with.
    undo: Vec<TitleBlockTemplate>,
    redo: Vec<TitleBlockTemplate>,
    settled: TitleBlockTemplate,
}

/// What a click in the window's foot asked for.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Cancel,
    Apply,
    Save,
}

/// A number not given out before.
fn next_round() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl TitleBlockEditor {
    /// The sheet it is for went to another id (`to` says which).
    pub(crate) fn follow_sheet(&mut self, to: impl Fn(SheetId) -> SheetId) {
        self.sheet = to(self.sheet);
    }

    fn new(id: SheetId, sheet: &Sheet, template: TitleBlockTemplate, logo: bool) -> Self {
        Self {
            sheet: id,
            master: None,
            start: template.clone(),
            was: (sheet.title_block, sheet.template().cloned()),
            settled: template.clone(),
            template,
            picked: None,
            paper: sheet.paper,
            portrait: sheet.portrait,
            logo,
            drawn: Vec::new(),
            reveal: false,
            raise: true,
            round: next_round(),
            focus: None,
            listed: None,
            zoom: Zoom::Block(1.0),
            drag: None,
            asking: false,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub(crate) fn changed(&self) -> bool {
        self.template != self.start
    }

    /// Close it, unless there are changes: then it asks first, and a second asking (Esc
    /// again) goes back to editing. Returns whether it may close.
    pub(crate) fn may_close(&mut self) -> bool {
        self.asking = self.changed() && !self.asking;
        !self.changed()
    }

    /// Come forward and ask what to do with the changes.
    pub(crate) fn ask(&mut self) {
        self.asking = self.changed();
        self.raise = true;
    }

    /// One step of its undo, or its redo. (A change still under way is a step first.)
    fn step(&mut self, back: bool) {
        self.settle();
        let picked = self
            .picked
            .and_then(|i| self.template.items.get(i).cloned());
        let count = self.template.items.len();
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some(t) = from.pop() {
            to.push(std::mem::replace(&mut self.template, t.clone()));
            self.settled = t;
        }
        // The same item stays picked: where it is now, or, changed itself, where it was.
        let items = &self.template.items;
        self.picked = picked.and_then(|item| {
            let there = self.picked.filter(|i| items.get(*i) == Some(&item));
            there
                .or_else(|| items.iter().position(|i| *i == item))
                .or(self.picked.filter(|_| items.len() == count))
        });
        self.drag = None;
        self.round = next_round();
    }

    /// Make what has changed since the last step a step.
    fn settle(&mut self) {
        if self.template != self.settled {
            let was = std::mem::replace(&mut self.settled, self.template.clone());
            self.undo.push(was);
            if self.undo.len() > UNDO_DEPTH {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn add(&mut self, kind: ItemKind) {
        let t = &mut self.template;
        if !t.has_block() {
            // A border alone, or blank paper: the ISO block's size to start from.
            t.size = DVec2::new(180.0, 36.0);
        }
        let mut item = kind.new_item(DVec2::ZERO);
        // In the middle of the block, on the half millimetre.
        let size = item.draw.corners().map_or(DVec2::new(40.0, 5.0), |c| c.1);
        let at = ((t.size - size) / 2.0).max(DVec2::ZERO);
        item.draw.move_by((at / STEP).round() * STEP);
        t.items.push(item);
        self.picked = Some(t.items.len() - 1);
        // (To be seen, a logo's box needs one.)
        self.logo |= kind == ItemKind::Logo;
        self.reveal = true;
        self.round = next_round();
    }

    fn delete_picked(&mut self) {
        if let Some(i) = self.picked.filter(|i| *i < self.template.items.len()) {
            self.template.items.remove(i);
            self.picked = None;
            self.drag = None;
            self.round = next_round();
        }
    }

    fn duplicate_picked(&mut self) {
        if let Some((i, mut item)) = self
            .picked
            .and_then(|i| Some((i, self.template.items.get(i)?.clone())))
        {
            item.draw.move_by(DVec2::new(2.0, -2.0));
            self.template.items.insert(i + 1, item);
            self.picked = Some(i + 1);
            self.reveal = true;
            self.round = next_round();
        }
    }

    /// Move the picked item `up` the list (drawn sooner, so under more) or down it.
    fn reorder_picked(&mut self, up: bool) {
        let Some(i) = self.picked else { return };
        let to = if up { i.checked_sub(1) } else { Some(i + 1) };
        if let Some(to) = to.filter(|to| *to < self.template.items.len()) {
            self.template.items.swap(i, to);
            self.picked = Some(to);
            self.round = next_round();
        }
    }
}

/// An item's row in the list: what it is, and what tells it from others of its kind, the
/// widths and drawings it is for among them (Modern has a title for each).
fn item_name(item: &TemplateItem) -> String {
    let mut name = item_text(item);
    let mm = |v: f64| (v * 10.0).round() / 10.0;
    let (from, to) = (mm(item.min_width), mm(item.max_width));
    let widths = match (from > 0.0, to > 0.0) {
        (true, true) => format!("{from}–{to} mm"),
        (true, false) => format!("from {from} mm"),
        (false, true) => format!("under {to} mm"),
        (false, false) => String::new(),
    };
    let logo = match item.logo {
        Some(true) => "logo",
        Some(false) => "no logo",
        None => "",
    };
    for part in [widths.as_str(), logo] {
        if !part.is_empty() {
            name.push_str(" · ");
            name.push_str(part);
        }
    }
    name
}

fn item_text(item: &TemplateItem) -> String {
    let kind = item.draw.kind().label();
    let what = match &item.draw {
        TemplateDraw::Text { text, .. } => text,
        TemplateDraw::Field { label, value, .. } | TemplateDraw::Cell { label, value, .. } => {
            if label.trim().is_empty() {
                value
            } else {
                label
            }
        }
        TemplateDraw::Spot { field, .. } => field,
        _ => return kind.to_owned(),
    };
    format!("{kind} · {}", theme::shortened(what.trim(), 18))
}

/// What the preview needs to know of the sheet to place, measure and pick the items.
struct Shown<'a> {
    /// The block on the paper.
    block: Bounds,
    has_logo: bool,
    fill: &'a dyn Fn(&str) -> String,
}

impl Shown<'_> {
    fn width(&self) -> f64 {
        self.block.size().x
    }

    /// `item` as placed here, if it is drawn on this paper (a logo's box only with a logo:
    /// it would otherwise lie unseen over a title that has its room).
    fn placed(&self, t: &TitleBlockTemplate, item: &TemplateItem) -> Option<TemplateDraw> {
        let drawn = item.shown(self.width(), self.has_logo)
            && (self.has_logo || item.draw.kind() != ItemKind::Logo);
        drawn.then(|| item.placed(t.size.x, self.width()))
    }

    fn bounds(&self, draw: &TemplateDraw) -> Bounds {
        drift_draft::sheet::template_item_bounds(draw, self.fill)
    }

    /// The item at `p`: a line within `near` of it, else the smallest thing it is in.
    fn hit(&self, t: &TitleBlockTemplate, p: DVec2, near: f64) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for (i, item) in t.items.iter().enumerate() {
            let Some(draw) = self.placed(t, item) else {
                continue;
            };
            if !self.is_on(&draw, p, near) {
                continue;
            }
            let area = match draw {
                TemplateDraw::Line { .. } => 0.0,
                _ => {
                    let s = self.bounds(&draw).size();
                    s.x * s.y
                }
            };
            // (Of two alike, the one drawn over the other.)
            if best.is_none_or(|(a, _)| area <= a) {
                best = Some((area, i));
            }
        }
        best.map(|(_, i)| i)
    }

    fn is_on(&self, draw: &TemplateDraw, p: DVec2, near: f64) -> bool {
        if let TemplateDraw::Line { a, b, .. } = draw {
            let d = *b - *a;
            let k = if d.length_squared() > 0.0 {
                ((p - *a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return p.distance(*a + d * k) <= near;
        }
        let b = self.bounds(draw);
        let slack = DVec2::splat(near / 3.0);
        p.cmpge(b.min - slack).all() && p.cmple(b.max + slack).all()
    }

    /// The item `drag` leaves with the pointer at `p`: its edges come to rest on the block's
    /// and the other items', within `near`, else it moves in half millimetres. Without
    /// `snap`, it follows the pointer.
    fn dragged(
        &self,
        t: &TitleBlockTemplate,
        drag: &Drag,
        p: DVec2,
        near: f64,
        snap: bool,
    ) -> TemplateItem {
        let mut by = p - drag.from;
        let design = t.size.x;
        let was = drag.was.placed(design, self.width());
        if snap {
            let (mut xs, mut ys) = (vec![0.0, self.width()], vec![0.0, self.block.size().y]);
            for (i, item) in t.items.iter().enumerate() {
                if let Some(other) = self.placed(t, item).filter(|_| i != drag.index) {
                    let b = self.bounds(&other);
                    xs.extend([b.min.x, b.max.x]);
                    ys.extend([b.min.y, b.max.y]);
                }
            }
            let (ex, ey) = match drag.grip {
                Some(grip) => {
                    // (A line's end comes level with its other end, too.)
                    if let TemplateDraw::Line { a, b, .. } = &was {
                        let other = if grip == Grip::Start { b } else { a };
                        xs.push(other.x);
                        ys.push(other.y);
                    }
                    let at = was.grips().into_iter().find(|(g, _)| *g == grip);
                    at.map_or((vec![], vec![]), |(_, at)| (vec![at.x], vec![at.y]))
                }
                None => {
                    let b = self.bounds(&was);
                    (vec![b.min.x, b.max.x], vec![b.min.y, b.max.y])
                }
            };
            // The way it is dragged least, a hand's wobble is no drag: half as far as an edge
            // takes it from, which on wide paper is millimetres.
            let still = |this: f64, other: f64| {
                let wobble = if this.abs() < other.abs() {
                    near / 2.0
                } else {
                    0.0
                };
                wobble.max(STEP / 2.0)
            };
            by = DVec2::new(
                snap_shift(&ex, by.x, &xs, near, STEP, still(by.x, by.y)),
                snap_shift(&ey, by.y, &ys, near, STEP, still(by.y, by.x)),
            );
        }
        let mut item = drag.was.clone();
        let by = item.design_delta(by, design, self.width());
        match drag.grip {
            Some(grip) => item.draw.drag_grip(grip, by),
            None => item.draw.move_by(by),
        }
        item
    }
}

impl DriftApp {
    /// Open the editor on sheet `id`'s title block: its template, or its built-in block as one.
    /// One that is open with changes stays, and comes forward: on another sheet, it asks what
    /// to do with them first.
    pub(crate) fn edit_title_block(&mut self, id: SheetId) {
        let doc = &self.drawing.editor.doc;
        let master = doc.sheet(id).and_then(|s| s.master);
        self.open_title_block_editor(id, master);
    }

    /// The same for master `id`'s, shown on a sheet: the one on the canvas if it follows it, else
    /// one that does.
    pub(crate) fn edit_master_title_block(&mut self, id: SheetMasterId) {
        if let Some(sheet) = self.sheet_for_master(id) {
            self.open_title_block_editor(sheet, Some(id));
        }
    }

    fn sheet_for_master(&self, id: SheetMasterId) -> Option<SheetId> {
        let on = self.drawing.editor.doc.sheets_on_master(id);
        let shown = self.current_sheet();
        let own = shown.filter(|s| on.contains(s)).or(on.first().copied());
        own.or(shown)
    }

    fn open_title_block_editor(&mut self, id: SheetId, master: Option<SheetMasterId>) {
        if let Some(e) = self.drawing.title_block_editor.as_mut() {
            let same = e.master == master && (master.is_some() || e.sheet == id);
            if same && e.changed() {
                e.raise = true;
                return;
            }
            if e.changed() {
                e.ask();
                return;
            }
        }
        let doc = &self.drawing.editor.doc;
        let Some(mut sheet) = doc.sheet(id).cloned() else {
            return;
        };
        if let Some(m) = master.and_then(|id| doc.sheet_master(id)) {
            m.give(&mut sheet);
        }
        let Some(mut t) = drift_draft::sheet::builtin_template(&sheet, doc.project()) else {
            return;
        };
        if sheet.template().is_none() {
            // (Not to be taken for the built-in one in the Style menu.)
            t.name = format!("{} copy", t.name);
        }
        let logo = !doc.logo().is_empty();
        let mut e = TitleBlockEditor::new(id, &sheet, t, logo);
        e.master = master;
        self.drawing.title_block_editor = Some(e);
    }

    pub(crate) fn title_block_editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.drawing.title_block_editor.take() else {
            return;
        };
        // The master went, or the sheet (undone, or deleted by the AI link): so does its editor.
        // (A master's goes on with another sheet to show it on.)
        if let Some(id) = e.master {
            let doc = &self.drawing.editor.doc;
            if doc.sheet_master(id).is_none() {
                return;
            }
            if doc.sheet(e.sheet).is_none() {
                match self.sheet_for_master(id) {
                    Some(sheet) => e.sheet = sheet,
                    None => return,
                }
            }
        }
        let Some(sheet) = self.drawing.editor.doc.sheet(e.sheet).cloned() else {
            return;
        };
        let custom = self.drawing.editor.doc.project().custom.clone();
        if std::mem::take(&mut e.raise) {
            crate::app::dialogs::bring_to_front(ctx, EDITOR);
        }
        // What was typed is a step of its own, before a click does the next thing.
        let focus = ctx.memory(|m| m.focused());
        if focus != e.focus || ctx.input(|i| i.pointer.any_pressed()) {
            // (A drag takes the keyboard as it starts, and is one step, when it ends.)
            if e.drag.is_none() {
                e.settle();
            }
            e.focus = focus;
        }
        if !ctx.text_edit_focused() {
            use egui::{Key, Modifiers};
            let redo = ctx.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                    || i.consume_key(Modifiers::COMMAND, Key::Y)
            });
            if redo {
                e.step(false);
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                e.step(true);
            }
        }
        let before = e.template.clone();
        let mut asked = None;
        let mut close = false;
        let screen = ctx.content_rect().size();
        theme::dialog(ctx, EDITOR).show(ctx, |ui| {
            ui.set_width((screen.x - 60.0).clamp(420.0, 940.0));
            close = theme::dialog_title(ui, EDITOR, true);
            let label = match e
                .master
                .and_then(|id| self.drawing.editor.doc.sheet_master(id))
            {
                Some(m) => {
                    let on = self
                        .drawing
                        .editor
                        .doc
                        .sheets_on_master(e.master.unwrap_or_default());
                    let sheets = if on.len() == 1 { "sheet" } else { "sheets" };
                    format!("Master {} · {} {sheets}", m.name, on.len())
                }
                None => crate::app::sheet_editor::sheet_label(&sheet),
            };
            ui.add(egui::Label::new(egui::RichText::new(label).small().weak()).truncate());
            self.preview_bar(ui, &mut e, &sheet);
            // What the preview doesn't need of the height goes to the settings.
            let room = (screen.y - 260.0).clamp(260.0, 550.0);
            let height = room - self.title_block_preview(ui, &mut e, &sheet, room);
            ui.add_space(8.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(270.0, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| item_list(ui, &mut e, height),
                );
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    theme::scroll(
                        ui,
                        egui::ScrollArea::vertical()
                            .id_salt("title_block_settings")
                            .max_height(height)
                            .min_scrolled_height(height)
                            .auto_shrink([false, false]),
                        |ui| {
                            // (By item, so a field's caret never carries to another.)
                            ui.push_id((e.round, e.picked), |ui| settings(ui, &mut e, &custom));
                        },
                    );
                });
            });
            asked = foot(ui, &mut e, &custom);
        });
        // A step ends when the button is up and no text is being typed (nor was as it came up:
        // a number dragged beside a text leaves the keyboard with the text).
        let (down, released) = ctx.input(|i| (i.pointer.any_down(), i.pointer.any_released()));
        if !down && (released || !ctx.text_edit_focused()) {
            e.settle();
        }
        if e.template != before || e.reveal {
            // (The preview is drawn before the settings under it.)
            ctx.request_repaint();
        }
        match asked {
            Some(Asked::Cancel) => return,
            Some(Asked::Apply) => {
                self.apply_title_block(e, ctx.input(|i| i.time));
                return;
            }
            Some(Asked::Save) => self.save_title_block_file(&e.template),
            None => {}
        }
        if close && e.may_close() {
            return;
        }
        self.drawing.title_block_editor = Some(e);
    }

    /// Put the edited template on its sheet, and show it: one undo step (none, if the sheet
    /// has that title block already, or nothing was changed here or there).
    fn apply_title_block(&mut self, e: TitleBlockEditor, time: f64) {
        if let Some(id) = e.master {
            let Some(mut m) = self.drawing.editor.doc.sheet_master(id).cloned() else {
                return;
            };
            let same = (m.title_block, m.template.as_deref()) == (e.was.0, e.was.1.as_ref());
            if m.template.as_deref() == Some(&e.template) || (same && !e.changed()) {
                return;
            }
            m.set_template(Arc::new(e.template));
            self.change_sheet_master(id, m, "Edit title block", time);
            return;
        }
        let view = &self.drawing.view;
        let in_sight = view.sheet_preview && view.entered_view.is_none();
        if !in_sight || self.current_sheet() != Some(e.sheet) {
            self.show_sheet(Some(e.sheet));
        }
        let doc = &mut self.drawing.editor.doc;
        let Some(mut sheet) = doc.sheet(e.sheet).cloned() else {
            return;
        };
        let now = (sheet.title_block, sheet.template());
        let same = now == (e.was.0, e.was.1.as_ref());
        if sheet.template() == Some(&e.template) || (same && !e.changed()) {
            return;
        }
        // (One given a master since the editor was opened leaves it.)
        let left = sheet
            .master
            .and_then(|id| Some(doc.sheet_master(id)?.name.clone()));
        let label = crate::app::sheet_editor::sheet_label(&sheet);
        sheet.set_template(Some(Arc::new(e.template)));
        doc.begin();
        doc.set_sheet(e.sheet, sheet);
        self.drawing.editor.commit("Edit title block");
        if let Some(name) = left {
            self.set_status(
                format!("{label} no longer follows master {name}"),
                false,
                time,
            );
        }
    }

    /// Over the preview: the paper it is shown on, whether with a logo, and how large.
    fn preview_bar(&self, ui: &mut egui::Ui, e: &mut TitleBlockEditor, sheet: &Sheet) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Shown on").color(ui.visuals().weak_text_color()));
            egui::ComboBox::from_id_salt("title_block_paper")
                .icon(theme::combo_icon)
                .selected_text(paper_label(e.paper))
                .width(170.0)
                .show_ui(ui, |ui| {
                    if !PaperSize::STANDARD.contains(&sheet.paper) {
                        ui.selectable_value(&mut e.paper, sheet.paper, paper_label(sheet.paper));
                    }
                    for p in PaperSize::STANDARD {
                        ui.selectable_value(&mut e.paper, p, paper_label(p));
                    }
                });
            theme::checkbox(ui, &mut e.portrait, "Portrait");
            theme::checkbox(ui, &mut e.logo, "With a logo")
                .on_hover_text("Show it as in a drawing that has a logo, or in one that hasn't");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.set_max_width(240.0);
                let zooms = [
                    (Zoom::Sheet, "Sheet"),
                    (Zoom::Block(1.0), "Block"),
                    (Zoom::Block(2.0), "2×"),
                    (Zoom::Block(4.0), "4×"),
                ];
                if let Some(z) = theme::segmented(ui, e.zoom, &zooms) {
                    e.zoom = z;
                }
            });
        });
        ui.add_space(4.0);
    }

    /// `sheet` as the preview draws it: with the edited template, on the paper chosen.
    pub(crate) fn previewed_sheet(&self, e: &TitleBlockEditor, sheet: &Sheet) -> Sheet {
        let doc = &self.drawing.editor.doc;
        // (As it is drawn: with the rows its clouds add to the revisions.)
        let mut shown = doc.with_shown_revisions(sheet).into_owned();
        (shown.paper, shown.portrait) = (e.paper, e.portrait);
        shown.set_template(Some(Arc::new(e.template.clone())));
        if e.zoom == Zoom::Sheet && shown.revisions.is_empty() {
            // One to show the table's style by.
            shown.revisions.push(Revision {
                rev: "A".into(),
                date: crate::app::sheets_ui::today(),
                description: "Issued".into(),
                ..Default::default()
            });
        }
        shown
    }

    /// The title block as it is drawn on the paper chosen, to pick and drag its items in. It
    /// takes as much of the window's `room` as it needs, up to a part of it: how much.
    fn title_block_preview(
        &self,
        ui: &mut egui::Ui,
        e: &mut TitleBlockEditor,
        sheet: &Sheet,
        room: f32,
    ) -> f32 {
        // (Asked for once, whether or not there is a block to show it in.)
        let reveal = std::mem::take(&mut e.reveal);
        let doc = &self.drawing.editor.doc;
        let project = doc.project();
        let shown = self.previewed_sheet(e, sheet);
        let count = doc.sheets().count();
        let place = doc.sheets().position(|(id, _)| id == e.sheet).unwrap_or(0);
        let number = (place + 1, count);
        let scale = doc.sheet_scale_text(sheet);
        let logo = e.logo.then(|| {
            let own = Some(doc.logo()).filter(|svg| !svg.is_empty());
            own.and_then(|svg| drift_draft::logo::parse(svg).ok())
                .or_else(|| drift_draft::logo::parse(SAMPLE_LOGO).ok())
        });
        let logo = logo.flatten();

        let mut d = drift_draft::page::Drawing::new(shown.size());
        d.font = self.drawing.editor.drawing_font();
        drift_draft::font::set_drawing_font(d.font.clone());
        drift_draft::sheet::draw_frame(&shown, project, &scale, number, logo.as_ref(), &mut d);
        d.set_colours(sheet.colours);

        let block = drift_draft::sheet::title_block_bounds(&shown);
        let paper = Bounds {
            min: DVec2::ZERO,
            max: shown.size(),
        };
        let (region, times) = match (e.zoom, block) {
            (Zoom::Block(k), Some(b)) => (
                Bounds {
                    min: b.min - DVec2::splat(4.0),
                    max: b.max + DVec2::splat(4.0),
                },
                k,
            ),
            _ => (paper, 1.0),
        };
        let size = region.size();
        let across = ui.available_width();
        let most = (room * 0.42).min(220.0);
        let tall = match e.zoom {
            // (With a little desk round it, and room for the scroll bar.)
            Zoom::Block(k) if block.is_some() && size.x > 0.0 => {
                (size.y as f32 * across / size.x as f32 * k + 20.0).clamp(80.0, most)
            }
            _ => most,
        };
        let pane = vec2(across, tall);
        let desk = theme::desk(ui.visuals().dark_mode);
        if !(size.is_finite() && size.min_element() > 0.0) {
            ui.allocate_ui(pane, |ui| {
                ui.set_min_size(pane);
                theme::hint(ui, "The border's margins leave no room on this paper.");
            });
            e.drawn.clear();
            return tall;
        }
        let clear = pane - egui::Vec2::splat(theme::SCROLL_GUTTER);
        let fit = (clear.x / size.x as f32).min(clear.y / size.y as f32);
        let px = fit * times;
        egui::Frame::new().fill(desk).show(ui, |ui| {
            theme::scroll_both(
                ui,
                egui::ScrollArea::both()
                    .id_salt("title_block_preview")
                    .max_height(pane.y)
                    .min_scrolled_height(pane.y)
                    .auto_shrink([false, false]),
                |ui| {
                    let page = vec2(size.x as f32, size.y as f32) * px;
                    let (all, response) = ui.allocate_exact_size(
                        page.max(ui.available_size()),
                        Sense::click_and_drag(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Other,
                            true,
                            "Title block preview",
                        )
                    });
                    let rect = Rect::from_center_size(all.center(), page);
                    let to_screen = |p: DVec2| {
                        pos2(
                            rect.left() + (p.x - region.min.x) as f32 * px,
                            rect.bottom() - (p.y - region.min.y) as f32 * px,
                        )
                    };
                    let sheet_rect = Rect::from_two_pos(to_screen(paper.min), to_screen(paper.max));
                    let on_page = ui
                        .painter()
                        .with_clip_rect(rect.intersect(sheet_rect).intersect(ui.clip_rect()));
                    on_page.rect_filled(rect, 0.0, Color32::WHITE);
                    crate::output::paint_drawing(&on_page, &d, to_screen, px);
                    e.drawn.clear();
                    let Some(block) = block else { return };
                    let f: TitleFields = shown.fields_with(project);
                    let fill = |text: &str| filled(text, &shown, &f, project, &scale, number);
                    let shown = Shown {
                        block,
                        has_logo: logo.is_some(),
                        fill: &fill,
                    };
                    let from_screen = |q: Pos2| {
                        region.min
                            + DVec2::new(
                                f64::from((q.x - rect.left()) / px),
                                f64::from((rect.bottom() - q.y) / px),
                            )
                            - block.min
                    };
                    e.point(ui, &response, &shown, from_screen, f64::from(px));
                    let t = &e.template;
                    let placed = t.items.iter().map(|item| shown.placed(t, item));
                    let placed: Vec<Option<TemplateDraw>> = placed.collect();
                    e.drawn = placed.iter().map(Option::is_some).collect();
                    e.paint_picks(ui, &response, &shown, |p| to_screen(block.min + p), px);
                    if reveal {
                        response.request_focus();
                        let picked = e.picked.and_then(|i| placed.get(i)?.as_ref());
                        if let Some(b) = picked.map(|draw| shown.bounds(draw)) {
                            let (a, b) =
                                (to_screen(block.min + b.min), to_screen(block.min + b.max));
                            ui.scroll_to_rect(Rect::from_two_pos(a, b).expand(8.0), None);
                        }
                    }
                },
            );
        });
        tall
    }
}

/// `text` with the sheet's fields filled in, as the sheet draws it.
fn filled(
    text: &str,
    sheet: &Sheet,
    f: &TitleFields,
    project: &Project,
    scale: &str,
    number: (usize, usize),
) -> String {
    drift_core::title_template::fill_tokens(text, |k| {
        drift_draft::sheet::sheet_token(k, sheet, f, project, scale, number)
    })
}

impl TitleBlockEditor {
    /// The pointer and keys in the preview: a click picks, a drag moves an item or a grip of
    /// the picked one, and with the preview in focus the arrows nudge and Delete deletes.
    fn point(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        shown: &Shown<'_>,
        from_screen: impl Fn(Pos2) -> DVec2,
        px: f64,
    ) {
        let near = f64::from(NEAR) / px;
        if response.drag_started_by(egui::PointerButton::Primary) {
            response.request_focus();
            if let Some(p) = ui.input(|i| i.pointer.press_origin()).map(&from_screen) {
                self.take(shown, p, near);
            }
        }
        if let (true, Some(drag), Some(q)) = (
            response.dragged_by(egui::PointerButton::Primary),
            self.drag.clone(),
            response.interact_pointer_pos(),
        ) {
            let snap = !ui.input(|i| i.modifiers.alt);
            let item = shown.dragged(&self.template, &drag, from_screen(q), near, snap);
            if let Some(slot) = self.template.items.get_mut(drag.index) {
                *slot = item;
            }
        }
        if response.drag_stopped() {
            self.drag = None;
        }
        if response.clicked() {
            response.request_focus();
            if let Some(q) = response.interact_pointer_pos() {
                self.picked = shown.hit(&self.template, from_screen(q), near);
            }
        }
        if !response.has_focus() {
            return;
        }
        // (The arrows would otherwise move the focus to another control.)
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        use egui::{Key, Modifiers};
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.delete_picked();
        }
        for (key, x, y) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowDown, 0.0, -1.0),
            (Key::ArrowUp, 0.0, 1.0),
        ] {
            let design = self.template.size.x;
            if pressed(key)
                && let Some(item) = self.picked.and_then(|i| self.template.items.get_mut(i))
            {
                let by = item.design_delta(DVec2::new(x, y) * STEP, design, shown.width());
                item.draw.move_by(by);
            }
        }
    }

    /// Start a drag at `p`: of a grip of the picked item, of the picked item, or of the item
    /// there, which is picked.
    fn take(&mut self, shown: &Shown<'_>, p: DVec2, near: f64) {
        let t = &self.template;
        let picked = self
            .picked
            .and_then(|i| Some((i, shown.placed(t, t.items.get(i)?)?)));
        let mut grip = None;
        let mut index = None;
        if let Some((i, draw)) = &picked {
            // (The nearest; of two as near, the later: a corner before a side.)
            grip = draw
                .grips()
                .into_iter()
                .filter(|(_, at)| at.distance(p) <= near)
                .rev()
                .min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p)))
                .map(|(g, _)| g);
            if grip.is_some() || shown.is_on(draw, p, near) {
                index = Some(*i);
            }
        }
        let index = index.or_else(|| shown.hit(t, p, near));
        self.picked = index;
        self.drag = index.and_then(|index| {
            Some(Drag {
                index,
                was: t.items.get(index)?.clone(),
                grip,
                from: p,
            })
        });
    }

    /// Over the drawing: where the click spots and an absent logo are, the item under the
    /// pointer, and the picked one with its grips.
    fn paint_picks(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        shown: &Shown<'_>,
        to_screen: impl Fn(DVec2) -> Pos2,
        px: f32,
    ) {
        let t = &self.template;
        let p = ui.painter();
        // (On white paper in either theme.)
        let accent = theme::accent(false);
        let rect_of = |b: Bounds| Rect::from_two_pos(to_screen(b.min), to_screen(b.max));
        let outline = |draw: &TemplateDraw, width: f32| {
            if let TemplateDraw::Line { a, b, .. } = draw {
                p.line_segment([to_screen(*a), to_screen(*b)], Stroke::new(width, accent));
            } else {
                let r = rect_of(shown.bounds(draw)).expand(1.0);
                p.rect_stroke(r, 0.0, Stroke::new(width, accent), StrokeKind::Outside);
            }
        };
        for item in &t.items {
            if let Some(draw) = shown.placed(t, item)
                && matches!(draw.kind(), ItemKind::Spot | ItemKind::Logo)
            {
                let faint = Stroke::new(1.0, accent.gamma_multiply(0.35));
                p.rect_stroke(rect_of(shown.bounds(&draw)), 0.0, faint, StrokeKind::Inside);
            }
        }
        let placed = |i: usize| t.items.get(i).and_then(|item| shown.placed(t, item));
        if self.drag.is_none()
            && let Some(q) = response.hover_pos()
        {
            // (Found again from the screen: `to_screen` is an even scale.)
            let o = to_screen(DVec2::ZERO);
            let at = DVec2::new(f64::from((q.x - o.x) / px), f64::from((o.y - q.y) / px));
            let over = shown.hit(t, at, f64::from(NEAR / px));
            if let Some(draw) = over.filter(|i| Some(*i) != self.picked).and_then(placed) {
                outline(&draw, 1.0);
            }
        }
        if let Some(draw) = self.picked.and_then(placed) {
            outline(&draw, 1.5);
            for (_, at) in draw.grips() {
                let r = Rect::from_center_size(to_screen(at), vec2(6.0, 6.0));
                p.rect(
                    r,
                    1.0,
                    Color32::WHITE,
                    Stroke::new(1.2, accent),
                    StrokeKind::Middle,
                );
            }
        }
    }
}

/// The items in drawing order under the block itself, and the buttons that change the list.
fn item_list(ui: &mut egui::Ui, e: &mut TitleBlockEditor, height: f32) {
    theme::scroll(
        ui,
        egui::ScrollArea::vertical()
            .id_salt("title_block_items")
            .max_height(height - 68.0)
            .min_scrolled_height(height - 68.0)
            .auto_shrink([false, false]),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if theme::list_row(ui, e.picked.is_none(), "Block and border").clicked() {
                e.picked = None;
            }
            for (i, item) in e.template.items.iter().enumerate() {
                let name = item_name(item);
                // (One not drawn on the paper shown is dimmed.)
                let drawn = e.drawn.get(i).copied().unwrap_or(true);
                let row = ui
                    .scope(|ui| {
                        ui.multiply_opacity(if drawn { 1.0 } else { 0.5 });
                        theme::list_row(ui, e.picked == Some(i), &name)
                    })
                    .inner
                    .on_hover_text(&name);
                if e.picked == Some(i) && e.listed != e.picked {
                    row.scroll_to_me(None);
                }
                if row.clicked() {
                    e.picked = Some(i);
                    e.reveal = true;
                }
            }
            e.listed = e.picked;
        },
    );
    ui.add_space(4.0);
    let last = e.template.items.len().saturating_sub(1);
    let picked = e.picked;
    ui.horizontal(|ui| {
        ui.menu_button("Add", |ui| {
            for kind in ItemKind::ALL {
                if ui
                    .button(kind.label())
                    .on_hover_text(kind.about())
                    .clicked()
                {
                    e.add(kind);
                    ui.close();
                }
            }
        });
        if ui
            .add_enabled(picked.is_some(), egui::Button::new("Duplicate"))
            .clicked()
        {
            e.duplicate_picked();
        }
        if ui
            .add_enabled(picked.is_some(), egui::Button::new("Delete"))
            .clicked()
        {
            e.delete_picked();
        }
    });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(picked.is_some_and(|i| i > 0), egui::Button::new("Move up"))
            .on_hover_text("Draw it sooner, under what comes after")
            .clicked()
        {
            e.reorder_picked(true);
        }
        if ui
            .add_enabled(
                picked.is_some_and(|i| i < last),
                egui::Button::new("Move down"),
            )
            .on_hover_text("Draw it later, over what comes before")
            .clicked()
        {
            e.reorder_picked(false);
        }
    });
}

/// The picked item's settings, or the block's.
fn settings(ui: &mut egui::Ui, e: &mut TitleBlockEditor, custom: &[drift_core::CustomField]) {
    let stretch = e.template.stretch;
    let absent = e.picked.and_then(|i| e.drawn.get(i)) == Some(&false);
    match e.picked.and_then(|i| e.template.items.get_mut(i)) {
        Some(item) => {
            if absent {
                theme::hint(
                    ui,
                    "Not drawn as shown above: it is for other paper, or for drawings with \
                     (or without) a logo.",
                );
            }
            item_settings(ui, item, stretch, custom);
        }
        None => block_settings(ui, &mut e.template),
    }
}

/// A number to drag or type. One a file holds outside `range` stays until it is changed.
fn number(v: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64) -> egui::DragValue<'_> {
    egui::DragValue::new(v)
        .range(range)
        .clamp_existing_to_range(false)
        .speed(speed)
        .max_decimals(3)
}

/// The field for number `v`, `width` wide, `dress`ed with what goes round it. Only a change that
/// shows is one: leaving a field that was clicked into doesn't round the number in it, or
/// bring one a file holds outside `range` into it.
fn number_field(
    ui: &mut egui::Ui,
    width: f32,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    speed: f64,
    dress: impl for<'a> FnOnce(egui::DragValue<'a>) -> egui::DragValue<'a>,
) -> egui::Response {
    let mut now = *v;
    let held = v.clamp(*range.start(), *range.end());
    let response = theme::drag_sized(ui, width, dress(number(&mut now, range, speed)));
    let only_held = held != *v && now == held && !response.dragged();
    if (now - *v).abs() > 0.000_501 && !only_held {
        *v = now;
    }
    response
}

/// A row with one measure in mm.
fn mm_row(ui: &mut egui::Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>) {
    theme::row(ui, label, |ui| {
        let width = ui.available_width();
        number_field(ui, width, v, range, 0.1, |d| d.suffix(" mm"));
    });
}

/// A row with two measures in mm, named by `names`.
fn pair_row(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut DVec2,
    names: [&str; 2],
    range: std::ops::RangeInclusive<f64>,
) {
    theme::row(ui, label, |ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        for (v, name) in [&mut v.x, &mut v.y].into_iter().zip(names) {
            let name = format!("{name} ");
            number_field(ui, width, v, range.clone(), 0.1, |d| d.prefix(name));
        }
    });
}

fn place_row(ui: &mut egui::Ui, label: &str, v: &mut DVec2) {
    pair_row(ui, label, v, ["X", "Y"], -FARTHEST..=FARTHEST);
}

/// A colour that may be unset, when it is `unset` (named, and what it shows as).
fn colour_row(ui: &mut egui::Ui, label: &str, c: &mut Option<Rgb>, unset: (&str, Rgb)) {
    theme::row(ui, label, |ui| {
        let (dark, width) = (ui.visuals().dark_mode, ui.available_width());
        let follows = Some(Follows::Colour(unset.1));
        if let Some(new) = colour_button(ui, label, *c, Unset::Named(unset.0), follows, dark, width)
        {
            *c = new;
        }
    });
}

const BLACK: (&str, Rgb) = ("Black", Rgb([0, 0, 0]));
/// What a field's value and its label are set in with no colour of their own.
const FIELD_INK: (&str, Rgb) = ("Standard", Rgb([17, 17, 20]));
const LABEL_INK: (&str, Rgb) = ("Gray", Rgb([110, 110, 118]));

/// The drawing's own fields in a menu of fields, under a line. The one clicked, if one was.
pub(crate) fn own_fields(ui: &mut egui::Ui, custom: &[drift_core::CustomField]) -> Option<String> {
    let mut chosen = None;
    if !custom.is_empty() {
        ui.separator();
    }
    for f in custom {
        let button = egui::Button::new(&f.name).shortcut_text(format!("{{{}}}", f.name));
        if ui.add(button).clicked() {
            chosen = Some(f.name.clone());
            ui.close();
        }
    }
    chosen
}

/// A text with a menu of the sheet's fields, which writes one at the caret.
/// (`custom`: the drawing's own.)
pub(crate) fn tokens_row(
    ui: &mut egui::Ui,
    label: &str,
    text: &mut String,
    custom: &[drift_core::CustomField],
) {
    theme::row(ui, label, |ui| {
        let id = ui.make_persistent_id(("title_block_text", label));
        let menu = theme::ROW_HEIGHT + ui.spacing().item_spacing.x;
        let width = ui.available_width() - menu;
        theme::field(
            ui,
            egui::TextEdit::singleline(text).id(id).desired_width(width),
        );
        let mut chosen = None;
        theme::menu_chevron(
            ui,
            &format!("Insert field in {}", label.to_lowercase()),
            |ui| {
                theme::scroll(ui, egui::ScrollArea::vertical().max_height(320.0), |ui| {
                    for (token, what) in drift_core::title_template::TOKENS {
                        let button = egui::Button::new(what).shortcut_text(format!("{{{token}}}"));
                        if ui.add(button).clicked() {
                            chosen = Some(token.to_owned());
                            ui.close();
                        }
                    }
                    if let Some(own) = own_fields(ui, custom) {
                        chosen = Some(own);
                    }
                });
            },
        )
        .on_hover_text("Insert one of the sheet's fields");
        if let Some(token) = chosen {
            let caret = egui::TextEdit::load_state(ui.ctx(), id)
                .and_then(|s| s.cursor.char_range())
                .map(|r| ((r.primary.index.0, r.secondary.index.0), String::new()));
            DriftApp::insert_field(ui.ctx(), id, text, &token, caret);
        }
    });
}

fn look_rows(ui: &mut egui::Ui, look: &mut TextLook, unset: (&str, Rgb)) {
    theme::row(ui, "Style", |ui| {
        theme::checkbox(ui, &mut look.bold, "Bold");
        theme::checkbox(ui, &mut look.caps, "Capitals");
    });
    theme::row(ui, "Tracking", |ui| {
        let width = ui.available_width();
        number_field(ui, width, &mut look.tracking, -1.0..=2.0, 0.005, |d| d)
            .on_hover_text("Space added after each letter, as a part of the letters' height");
    });
    colour_row(ui, "Color", &mut look.color, unset);
}

/// A box's corner and size. (Its size has a floor, so it can't turn inside out, and the two
/// together keep its far corner where a file may hold it: past that, the drawing wouldn't open.)
fn box_rows(ui: &mut egui::Ui, min: &mut DVec2, max: &mut DVec2) {
    let mut size = *max - *min;
    let (at, was) = (*min, size);
    place_row(ui, "Position", min);
    pair_row(ui, "Size", &mut size, ["W", "H"], 0.0..=FARTHEST);
    let most = DVec2::splat(FARTHEST);
    if *min != at {
        *min = min.min(most - size);
    }
    if *min != at || size != was {
        // (One from a file may lie the other way round, and go past the near limit.)
        *max = near(*min + size.min(most - *min));
    }
}

fn pen_row(ui: &mut egui::Ui, pen: &mut f64) {
    theme::row(ui, "Pen", |ui| {
        let width = ui.available_width();
        number_field(ui, width, pen, 0.0..=10.0, 0.01, |d| d.suffix(" mm"));
    });
}

/// The least text height that can be typed (mm).
const LEAST_TEXT: f64 = 0.1;

fn item_settings(
    ui: &mut egui::Ui,
    item: &mut TemplateItem,
    stretch: bool,
    custom: &[drift_core::CustomField],
) {
    theme::section(ui, item.draw.kind().label());
    match &mut item.draw {
        TemplateDraw::Line { a, b, pen, color } => {
            place_row(ui, "From", a);
            place_row(ui, "To", b);
            pen_row(ui, pen);
            colour_row(ui, "Color", color, BLACK);
        }
        TemplateDraw::Rect {
            min,
            max,
            pen,
            color,
        } => {
            box_rows(ui, min, max);
            pen_row(ui, pen);
            colour_row(ui, "Color", color, BLACK);
        }
        TemplateDraw::Fill { min, max, color } => {
            box_rows(ui, min, max);
            let mut c = Some(*color);
            colour_row(ui, "Color", &mut c, BLACK);
            *color = c.unwrap_or(BLACK.1);
        }
        TemplateDraw::Text {
            at,
            height,
            align,
            look,
            width,
            text,
        } => {
            tokens_row(ui, "Text", text, custom);
            place_row(ui, "Position", at);
            mm_row(ui, "Height", height, LEAST_TEXT..=FARTHEST);
            theme::row(ui, "Align", |ui| {
                let options = TextAlign::ALL.map(|a| {
                    let name = match a {
                        TextAlign::Left => "Left",
                        TextAlign::Center => "Center",
                        TextAlign::Right => "Right",
                    };
                    (a, name)
                });
                if let Some(a) = theme::segmented(ui, *align, &options) {
                    *align = a;
                }
            });
            theme::row(ui, "Fit", |ui| {
                let mut fit = width.is_some();
                let tip = "Set it smaller, then cut it short, to keep within a width";
                if theme::checkbox(ui, &mut fit, "To a width")
                    .on_hover_text(tip)
                    .changed()
                {
                    *width = fit.then_some(40.0);
                }
                if let Some(w) = width {
                    let width = ui.available_width();
                    number_field(ui, width, w, 0.0..=FARTHEST, 0.1, |d| d.suffix(" mm"));
                }
            });
            look_rows(ui, look, BLACK);
        }
        TemplateDraw::Field {
            at,
            label,
            value,
            size,
            width,
            look,
            label_color,
        } => {
            tokens_row(ui, "Label", label, custom);
            tokens_row(ui, "Value", value, custom);
            place_row(ui, "Position", at);
            mm_row(ui, "Height", size, LEAST_TEXT..=FARTHEST);
            mm_row(ui, "Width", width, 0.0..=FARTHEST);
            look_rows(ui, look, FIELD_INK);
            colour_row(ui, "Label color", label_color, LABEL_INK);
        }
        TemplateDraw::Cell {
            min,
            max,
            label,
            value,
            size,
        } => {
            tokens_row(ui, "Label", label, custom);
            tokens_row(ui, "Value", value, custom);
            box_rows(ui, min, max);
            mm_row(ui, "Text height", size, LEAST_TEXT..=FARTHEST);
        }
        TemplateDraw::Spot {
            field,
            min,
            max,
            at,
            height,
        } => {
            theme::hint(
                ui,
                "Clicking here on the sheet types this field. It draws nothing itself.",
            );
            theme::row(ui, "Field", |ui| {
                egui::ComboBox::from_id_salt("title_block_spot")
                    .icon(theme::combo_icon)
                    .selected_text(
                        drift_core::title_template::TOKENS
                            .iter()
                            .find(|(token, _)| token == field)
                            .map_or(field.as_str(), |(_, what)| what),
                    )
                    .width(ui.available_width())
                    .truncate()
                    .show_ui(ui, |ui| {
                        for (token, what) in drift_core::title_template::TOKENS {
                            // (The rest read from elsewhere: there is nothing to type.)
                            if drift_draft::sheet::can_type_token(token)
                                && ui.selectable_label(field == token, what).clicked()
                            {
                                *field = token.to_owned();
                            }
                        }
                    });
            });
            let was = *min;
            box_rows(ui, min, max);
            // (Where its text starts goes with it, as in a drag.)
            *at = near(*at + (*min - was));
            place_row(ui, "Text at", at);
            mm_row(ui, "Height", height, LEAST_TEXT..=FARTHEST);
        }
        TemplateDraw::Logo { min, max, left } => {
            theme::hint(
                ui,
                "The logo is the drawing's, set in Drawing settings: as large as fits here.",
            );
            box_rows(ui, min, max);
            theme::row(ui, "Against", |ui| {
                if let Some(l) =
                    theme::segmented(ui, *left, &[(true, "Left side"), (false, "Right side")])
                {
                    *left = l;
                }
            });
        }
    }
    theme::section(ui, "On other paper");
    if stretch {
        theme::row(ui, "Keeps to", |ui| {
            let pins = [
                (Pin::Left, "Left"),
                (Pin::Right, "Right"),
                (Pin::Stretch, "Stretch"),
                (Pin::Scale, "Scale"),
            ];
            if let Some(p) = theme::segmented(ui, item.pin, &pins) {
                item.pin = p;
            }
        });
    }
    // (0 is no limit, and says so.)
    let limit = |ui: &mut egui::Ui, label: &str, v: &mut f64, none: &'static str| {
        theme::row(ui, label, |ui| {
            let width = ui.available_width();
            number_field(ui, width, v, 0.0..=FARTHEST, 1.0, |d| {
                d.custom_formatter(move |v, _| {
                    if v <= 0.0 {
                        none.to_owned()
                    } else {
                        format!("{} mm", (v * 1000.0).round() / 1000.0)
                    }
                })
                // (Read back as it is shown.)
                .custom_parser(move |s| match s.trim() {
                    s if s == none => Some(0.0),
                    s => s.trim_end_matches("mm").trim().parse::<f64>().ok(),
                })
            })
            .on_hover_text("The width of the title block; 0 for any");
        });
    };
    limit(ui, "Shown from", &mut item.min_width, "Any width");
    limit(ui, "Shown below", &mut item.max_width, "Any width");
    theme::row(ui, "In drawings", |ui| {
        let when = [
            (None, "All"),
            (Some(true), "With a logo"),
            (Some(false), "Without one"),
        ];
        if let Some(l) = theme::segmented(ui, item.logo, &when) {
            item.logo = l;
        }
    });
}

fn block_settings(ui: &mut egui::Ui, t: &mut TitleBlockTemplate) {
    theme::section(ui, "Title block");
    theme::row(ui, "Name", |ui| {
        let width = ui.available_width();
        theme::field(
            ui,
            egui::TextEdit::singleline(&mut t.name).desired_width(width),
        );
    });
    theme::row(ui, "Place", |ui| {
        let places = [(false, "In the corner"), (true, "Across the sheet")];
        if let Some(s) = theme::segmented(ui, t.stretch, &places) {
            t.stretch = s;
        }
    });
    let width = if t.stretch { "Laid out at" } else { "Width" };
    mm_row(ui, width, &mut t.size.x, 0.0..=FARTHEST);
    if t.stretch {
        theme::hint(
            ui,
            "The width its items are placed for. On other paper each keeps to its side.",
        );
    }
    mm_row(ui, "Height", &mut t.size.y, 0.0..=FARTHEST);
    theme::row(ui, "Revisions", |ui| {
        let styles = [
            (RevisionTable::Boxed, "Boxed"),
            (RevisionTable::BoxedCaps, "Capitals"),
            (RevisionTable::Hairline, "Hairline"),
        ];
        // (Without a border there is no table.)
        ui.add_enabled_ui(t.border.is_some(), |ui| {
            if let Some(r) = theme::segmented(ui, t.revisions, &styles) {
                t.revisions = r;
            }
        });
    });
    theme::hint(
        ui,
        "The revision table is at the border's top right: Sheet, over the preview, shows it.",
    );
    theme::section(ui, "Border");
    let mut on = t.border.is_some();
    if theme::checkbox(ui, &mut on, "Draw a border").changed() {
        t.border = on.then_some(TemplateBorder {
            left: 10.0,
            margin: 10.0,
            marks: false,
            pen: 0.7,
            color: None,
        });
    }
    if let Some(b) = &mut t.border {
        mm_row(ui, "Left margin", &mut b.left, 0.0..=200.0);
        mm_row(ui, "Other sides", &mut b.margin, 0.0..=200.0);
        pen_row(ui, &mut b.pen);
        colour_row(ui, "Color", &mut b.color, BLACK);
        theme::checkbox(ui, &mut b.marks, "Centering marks");
    }
}

/// What is wrong with the texts, if anything, and the window's buttons.
fn foot(
    ui: &mut egui::Ui,
    e: &mut TitleBlockEditor,
    custom: &[drift_core::CustomField],
) -> Option<Asked> {
    let mut asked = None;
    let unknown = e.template.unknown_tokens(custom);
    if let Some(line) = crate::app::title_block_ui::unknown_line(&unknown) {
        ui.colored_label(theme::warning_color(ui.visuals().dark_mode), line);
    }
    let dark = ui.visuals().dark_mode;
    if e.asking {
        theme::dialog_buttons(ui, |ui| {
            if ui.button("Keep editing").clicked() {
                e.asking = false;
            }
            if ui.button("Discard").clicked() {
                asked = Some(Asked::Cancel);
            }
            if ui.add(theme::primary_button("Apply", dark)).clicked() {
                asked = Some(Asked::Apply);
            }
            ui.label("Discard the changes to this title block?");
        });
        return asked;
    }
    let (undo, redo) = (
        !e.undo.is_empty() || e.template != e.settled,
        !e.redo.is_empty(),
    );
    theme::dialog_buttons(ui, |ui| {
        if ui.button("Cancel").clicked() {
            asked = Some(Asked::Cancel);
        }
        if ui
            .button("Save as…")
            .on_hover_text("Save it as a template file (.drifttb), with the drawing's logo")
            .clicked()
        {
            asked = Some(Asked::Save);
        }
        if ui
            .add(theme::primary_button("Apply", dark))
            .on_hover_text(if e.master.is_some() {
                "Draw the title block of every sheet on this master with it"
            } else {
                "Draw this sheet's title block with it"
            })
            .clicked()
        {
            asked = Some(Asked::Apply);
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if ui.add_enabled(undo, egui::Button::new("Undo")).clicked() {
                e.step(true);
            }
            if ui.add_enabled(redo, egui::Button::new("Redo")).clicked() {
                e.step(false);
            }
        });
    });
    asked
}
