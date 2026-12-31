//! The type picker (#607 slice 2, #610): the types of the picked copies' block in one
//! popover, opened from the Inspector's Type field or from the chip beside the copies on the
//! canvas.
//!
//! Each row is a type: its name, its outline (every row at one scale, so a king looks bigger
//! than a twin), and only what picking it would change on the copy. The search field has the
//! keyboard when it opens and matches names and values. Moving through the rows (arrow keys,
//! or the pointer) shows the picked copies as that type on the canvas; Enter or a click
//! makes them so in one undo step, Esc leaves them as they are. Under the rows: the copy's
//! values saved as a new type, its type updated from it, its own values dropped; and a
//! type's row renames or deletes it.

use drift_edit::parametric::TypeRow;

use crate::icons::Glyph;
use crate::*;

/// The popover's width, a row's height, and the side of a row's outline.
const WIDTH: f32 = 340.0;
const ROW: f32 = 48.0;
const THUMB: f32 = 40.0;
/// How many rows show before the list scrolls.
const ROWS_SHOWN: f32 = 6.5;
/// The room the popover takes around its rows: its heading and search field above, and
/// the most that is asked under them.
const CHROME: f32 = 200.0;
/// The chip's height on the canvas.
const CHIP: f32 = 26.0;

/// What the popover is asking, under its rows.
enum Mode {
    List,
    /// A name being typed: a new type's, or another for type `rename`.
    Naming {
        rename: Option<u32>,
        name: String,
        fresh: bool,
    },
    /// A type in use, about to be deleted: what its copies become.
    Deleting {
        ty: u32,
        replacement: Option<u32>,
    },
    /// The copy's type about to take the copy's values.
    Updating,
}

/// The type picker, while open.
pub(crate) struct TypePicker {
    /// Where its top left corner is.
    at: egui::Pos2,
    search: String,
    /// The row lit, among those the search leaves.
    cursor: usize,
    /// The first frame: the search field takes the keyboard, the current type is lit, and
    /// the click that opened it doesn't close it.
    fresh: bool,
    mode: Mode,
    /// Why the last thing asked was refused.
    error: Option<String>,
    /// The type the picked copies are shown as on the canvas while a row is lit.
    preview: Option<Option<u32>>,
}

/// What was asked for in the popover this frame.
enum Action {
    Pick(Option<u32>),
    Save(String),
    Rename(u32, String),
    Delete(u32, Option<u32>),
    Update,
    Reset,
    /// Pick every copy of a type.
    Select(u32),
    /// Open the types table, asking what every copy of a type becomes.
    Table(Option<u32>),
    Close,
}

/// What a row is called to the user ("No type" for the block as drawn).
fn row_name(row: &TypeRow) -> &str {
    if row.id.is_some() {
        &row.name
    } else {
        "No type"
    }
}

/// What picking `row` would change on the copy, in a line.
fn changes(row: &TypeRow) -> String {
    let differing: Vec<&drift_edit::parametric::TypeValue> =
        row.values.iter().filter(|v| v.differs).collect();
    match differing[..] {
        // One value: from what the copy has to what the type says.
        [v] => format!("{} {} → {}", v.name, v.now, v.text),
        // More: what the type says (the Inspector has what the copy has).
        _ => differing
            .iter()
            .map(|v| format!("{} {}", v.name, v.text))
            .collect::<Vec<_>>()
            .join(" · "),
    }
}

/// "1 copy", "3 copies".
fn copies(n: usize) -> String {
    if n == 1 {
        "1 copy".to_owned()
    } else {
        format!("{n} copies")
    }
}

impl DriftApp {
    /// Open the type picker with its top left corner at `at`.
    pub(crate) fn open_type_picker(&mut self, at: egui::Pos2) {
        self.drawing.type_picker = Some(TypePicker {
            at,
            search: String::new(),
            cursor: 0,
            fresh: true,
            mode: Mode::List,
            error: None,
            preview: None,
        });
    }

    pub(crate) fn type_picker_open(&self) -> bool {
        self.drawing.type_picker.is_some()
    }

    /// The picked copies as the type lit in the picker, to draw over the canvas.
    pub(crate) fn type_picker_preview(&self) -> Vec<drift_core::SketchItem> {
        let ed = &self.drawing.editor;
        match &self.drawing.type_picker {
            // The copies the type's update applies to, while it is asked.
            Some(p) if matches!(p.mode, Mode::Updating) => ed
                .picked_parametric_block()
                .zip(ed.copy_type().and_then(|t| t.id))
                .map_or_else(Vec::new, |(b, ty)| ed.type_outline(b, Some(ty))),
            Some(p) => p.preview.map_or_else(Vec::new, |ty| ed.type_preview(ty)),
            None => Vec::new(),
        }
    }

    /// What the Type field and the chip say: the copies' type, and whether they change it.
    pub(crate) fn type_caption(&self) -> Option<String> {
        let t = self.drawing.editor.copy_type()?;
        Some(if t.mixed {
            let ed = &self.drawing.editor;
            let block = ed.doc.block(ed.picked_parametric_block()?)?;
            let of: std::collections::BTreeSet<Option<u32>> = ed
                .selected_instances
                .iter()
                .filter_map(|c| ed.doc.instance(*c))
                .map(|i| block.type_of(i.set))
                .collect();
            format!("{} types", of.len())
        } else {
            let name = if t.id.is_some() { &t.name } else { "No type" };
            if t.own {
                format!("{name} · changed")
            } else {
                name.to_owned()
            }
        })
    }

    /// The type picker, while it is open.
    pub(crate) fn type_picker(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.drawing.type_picker.take() else {
            return;
        };
        let ed = &self.drawing.editor;
        let rows = ed.type_rows();
        let Some(block) = ed.picked_parametric_block().and_then(|b| ed.doc.block(b)) else {
            return;
        };
        let block_id = ed.picked_parametric_block();
        let copy = ed.copy_type();
        let own = copy.as_ref().is_some_and(|t| t.own);
        let of = copy.as_ref().filter(|t| !t.mixed).and_then(|t| t.id);
        let matches = ed.copy_matches_type();
        // One scale for every outline.
        let extent = rows
            .iter()
            .map(|r| {
                let b = block.bounds_of(r.id.unwrap_or(drift_core::blocks::AS_DRAWN));
                (b.max - b.min).max_element()
            })
            .fold(0.0_f64, f64::max);
        let query = p.search.trim().to_lowercase();
        let shown: Vec<&TypeRow> = rows
            .iter()
            .filter(|r| {
                query.is_empty()
                    || row_name(r).to_lowercase().contains(&query)
                    || r.values.iter().any(|v| {
                        v.text.to_lowercase().contains(&query)
                            || v.name.to_lowercase().contains(&query)
                    })
            })
            .collect();
        if p.fresh {
            p.cursor = shown.iter().position(|r| r.current).unwrap_or(0);
        }
        let listing = matches!(p.mode, Mode::List);
        // (A menu of its own that a click closes this frame was open when the click came.)
        let menu_open = egui::Popup::is_any_open(ctx);
        let mut act: Option<Action> = None;
        // An arrow key moved the lit row this frame: the list scrolls to it.
        let mut stepped = false;
        // The keys, while the rows are what is asked.
        if listing && !shown.is_empty() {
            let (down, up, enter) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            stepped = down || up;
            if down {
                p.cursor = (p.cursor + 1).min(shown.len() - 1);
            }
            if up {
                p.cursor = p.cursor.saturating_sub(1);
            }
            if enter && let Some(row) = shown.get(p.cursor) {
                act = Some(Action::Pick(row.id));
            }
        }
        p.cursor = p.cursor.min(shown.len().saturating_sub(1));
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let dark = ctx.theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        let style = ctx.style_of(ctx.theme());
        // Where it goes and how much of the list shows, worked out here (egui would only
        // know its size a frame late): under where it was opened when at least three rows
        // fit there, else moved up; never off the window's right edge.
        let screen = ctx.content_rect().shrink(8.0);
        let wanted = ROW * ROWS_SHOWN.min(rows.len() as f32);
        let mut at = p.at;
        at.x = at.x.min(screen.right() - WIDTH - 18.0).max(screen.left());
        let room = screen.bottom() - at.y - CHROME;
        let list_height = if room >= wanted.min(ROW * 3.0) {
            wanted.min(room)
        } else {
            at.y = (screen.bottom() - CHROME - wanted).max(screen.top());
            wanted.min(screen.bottom() - at.y - CHROME)
        };
        let area = egui::Area::new(egui::Id::new("type_picker"))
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
                        ui.set_width(WIDTH);
                        ui.label(
                            egui::RichText::new(&block.name)
                                .size(theme::size::CAPTION)
                                .color(n.secondary),
                        );
                        let field = theme::search_field(
                            ui,
                            &mut p.search,
                            "Search types by name or value",
                            WIDTH,
                        );
                        if p.fresh {
                            field.request_focus();
                        }
                        if field.changed() {
                            p.cursor = 0;
                        }
                        ui.add_space(4.0);
                        theme::scroll(
                            ui,
                            egui::ScrollArea::vertical().max_height(list_height),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                if shown.is_empty() {
                                    theme::hint(ui, "No type matches");
                                }
                                for (k, row) in shown.iter().enumerate() {
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), ROW),
                                        egui::Sense::click(),
                                    );
                                    let name = row_name(row).to_owned();
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            format!("Type: {name}"),
                                        )
                                    });
                                    if listing && moved && response.hovered() {
                                        p.cursor = k;
                                    }
                                    let lit = listing && k == p.cursor;
                                    theme::paint_row(ui, rect, lit, false);
                                    if lit && (stepped || p.fresh) {
                                        ui.scroll_to_rect_animation(
                                            rect,
                                            None,
                                            egui::style::ScrollAnimation::none(),
                                        );
                                    }
                                    let painter = ui.painter().with_clip_rect(rect);
                                    let thumb = egui::Rect::from_center_size(
                                        egui::pos2(
                                            rect.left() + 4.0 + THUMB / 2.0,
                                            rect.center().y,
                                        ),
                                        egui::Vec2::splat(THUMB),
                                    );
                                    painter.rect_filled(
                                        thumb,
                                        theme::radius::CONTROL,
                                        ui.visuals().extreme_bg_color,
                                    );
                                    let set = row.id.unwrap_or(drift_core::blocks::AS_DRAWN);
                                    super::blocks_ui::paint_block_fit(
                                        &painter,
                                        thumb.shrink(4.0),
                                        block.drawn(set).0,
                                        ui.visuals().text_color(),
                                        Some(extent),
                                    );
                                    let text_left = thumb.right() + 10.0;
                                    let room = rect.right() - 34.0 - text_left;
                                    let family = if row.current {
                                        theme::bold()
                                    } else {
                                        egui::FontFamily::Proportional
                                    };
                                    let title = theme::one_line(
                                        &painter,
                                        &name,
                                        egui::FontId::new(theme::size::BODY, family),
                                        ui.visuals().text_color(),
                                        room,
                                    );
                                    painter.galley(
                                        egui::pos2(text_left, rect.top() + 7.0),
                                        title,
                                        ui.visuals().text_color(),
                                    );
                                    let (line, color) = if let Some(why) = &row.failed {
                                        (
                                            format!("Can't be drawn: {why}"),
                                            theme::warning_color(dark),
                                        )
                                    } else if row.current && own {
                                        ("Current · changed on this copy".to_owned(), n.secondary)
                                    } else if row.current {
                                        ("Current".to_owned(), n.secondary)
                                    } else {
                                        let c = changes(row);
                                        if c.is_empty() {
                                            ("Same values".to_owned(), n.secondary)
                                        } else {
                                            (c, n.secondary)
                                        }
                                    };
                                    let sub = theme::one_line(
                                        &painter,
                                        &line,
                                        egui::FontId::proportional(theme::size::CAPTION),
                                        color,
                                        room,
                                    );
                                    painter.galley(
                                        egui::pos2(text_left, rect.top() + 26.0),
                                        sub,
                                        color,
                                    );
                                    // A type's own menu: rename, delete.
                                    if let Some(ty) = row.id
                                        && listing
                                    {
                                        let spot = egui::Rect::from_center_size(
                                            egui::pos2(rect.right() - 16.0, rect.center().y),
                                            egui::Vec2::splat(24.0),
                                        );
                                        let more = ui
                                            .interact(
                                                spot,
                                                ui.id().with(("type_more", ty)),
                                                egui::Sense::click(),
                                            )
                                            .on_hover_text("Rename or delete this type");
                                        more.widget_info(|| {
                                            egui::WidgetInfo::labeled(
                                                egui::WidgetType::Button,
                                                true,
                                                format!("Type options: {name}"),
                                            )
                                        });
                                        if lit || more.hovered() {
                                            if more.hovered() {
                                                painter.rect_filled(
                                                    spot.shrink(1.0),
                                                    theme::radius::CONTROL,
                                                    n.faint,
                                                );
                                            }
                                            crate::icons::glyph(
                                                &painter,
                                                egui::Rect::from_center_size(
                                                    spot.center(),
                                                    egui::Vec2::splat(14.0),
                                                ),
                                                Glyph::More,
                                                n.secondary,
                                            );
                                        }
                                        egui::Popup::menu(&more).show(|ui| {
                                            if ui.button("Rename…").clicked() {
                                                p.mode = Mode::Naming {
                                                    rename: Some(ty),
                                                    name: name.clone(),
                                                    fresh: true,
                                                };
                                                p.error = None;
                                                ui.close();
                                            }
                                            if ui
                                                .add_enabled(
                                                    row.copies > 0,
                                                    egui::Button::new(format!(
                                                        "Select its {}",
                                                        copies(row.copies)
                                                    )),
                                                )
                                                .clicked()
                                            {
                                                act = Some(Action::Select(ty));
                                                ui.close();
                                            }
                                            if ui
                                                .add_enabled(
                                                    row.copies + row.sweeps > 0,
                                                    egui::Button::new("Replace with…"),
                                                )
                                                .on_hover_text(
                                                    "Every copy of this type becomes of another",
                                                )
                                                .clicked()
                                            {
                                                act = Some(Action::Table(Some(ty)));
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui.button("Delete…").clicked() {
                                                if row.copies + row.sweeps == 0 {
                                                    act = Some(Action::Delete(ty, None));
                                                } else {
                                                    // (Offered: the block's first other
                                                    // type, to change in the list.)
                                                    p.mode = Mode::Deleting {
                                                        ty,
                                                        replacement: rows
                                                            .iter()
                                                            .filter_map(|r| r.id)
                                                            .find(|r| *r != ty),
                                                    };
                                                    p.error = None;
                                                }
                                                ui.close();
                                            }
                                        });
                                    }
                                    let used = if row.copies == 0 {
                                        "No copy in the drawing is of it".to_owned()
                                    } else if row.own == 0 {
                                        format!("{} in the drawing", copies(row.copies))
                                    } else {
                                        format!(
                                            "{} in the drawing · {} with values of their own",
                                            copies(row.copies),
                                            row.own
                                        )
                                    };
                                    // (Only where the row shows: not where it is
                                    // scrolled under what is below the list.)
                                    let on_row =
                                        ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| {
                                            rect.intersect(ui.clip_rect()).contains(at)
                                        });
                                    if response.on_hover_text(used).clicked() && listing && on_row {
                                        act = Some(Action::Pick(row.id));
                                    }
                                }
                            },
                        );
                        ui.add_space(4.0);
                        ui.separator();
                        match &mut p.mode {
                            Mode::List => {
                                if let Some(m) = matches
                                    && let Some(row) = rows.iter().find(|r| r.id == Some(m))
                                {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "This copy's values are {}'s",
                                                row.name
                                            ))
                                            .color(n.secondary),
                                        );
                                        if ui.button(format!("Use {}", row.name)).clicked() {
                                            act = Some(Action::Pick(Some(m)));
                                        }
                                    });
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .button("Save as type…")
                                        .on_hover_text(
                                            "The copy's values as a new type of the block",
                                        )
                                        .clicked()
                                    {
                                        p.mode = Mode::Naming {
                                            rename: None,
                                            name: String::new(),
                                            fresh: true,
                                        };
                                        p.error = None;
                                    }
                                    if let Some(ty) = of.filter(|_| own)
                                        && let Some(row) = rows.iter().find(|r| r.id == Some(ty))
                                        && ui
                                            .button(format!("Update {}", row.name))
                                            .on_hover_text(
                                                "The type takes this copy's values, and every \
                                                 copy of the type follows",
                                            )
                                            .clicked()
                                    {
                                        p.mode = Mode::Updating;
                                        p.error = None;
                                    }
                                    if own
                                        && ui
                                            .button("Reset values")
                                            .on_hover_text("Drop the copy's own values")
                                            .clicked()
                                    {
                                        act = Some(Action::Reset);
                                    }
                                    if ui
                                        .button("Edit types…")
                                        .on_hover_text(
                                            "The block's types as a table: reorder them, type \
                                             over their values, paste rows from a spreadsheet",
                                        )
                                        .clicked()
                                    {
                                        act = Some(Action::Table(None));
                                    }
                                });
                            }
                            Mode::Naming {
                                rename,
                                name,
                                fresh,
                            } => {
                                let title = match rename {
                                    Some(ty) => format!(
                                        "Rename {}",
                                        rows.iter()
                                            .find(|r| r.id == Some(*ty))
                                            .map_or("", |r| r.name.as_str())
                                    ),
                                    None => "Save the copy's values as a type".to_owned(),
                                };
                                ui.label(egui::RichText::new(title).color(n.secondary));
                                let field_id = egui::Id::new("type_name_field");
                                let field = theme::field(
                                    ui,
                                    egui::TextEdit::singleline(name)
                                        .id(field_id)
                                        .hint_text("Type name")
                                        .desired_width(f32::INFINITY),
                                );
                                // (Until it has the keyboard: a menu that is closing
                                // takes the focus back for a frame.) The old name is
                                // selected, to type over.
                                if *fresh {
                                    field.request_focus();
                                    if field.has_focus() {
                                        *fresh = false;
                                        if let Some(mut state) =
                                            egui::TextEdit::load_state(ui.ctx(), field_id)
                                        {
                                            let all = egui::text::CCursorRange::two(
                                                egui::text::CCursor::new(0),
                                                egui::text::CCursor::new(name.chars().count()),
                                            );
                                            state.cursor.set_char_range(Some(all));
                                            state.store(ui.ctx(), field_id);
                                        }
                                    }
                                }
                                if field.changed() {
                                    p.error = None;
                                }
                                let enter = field.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let mut done = enter;
                                let mut back = false;
                                ui.horizontal(|ui| {
                                    if ui.button("Cancel").clicked() {
                                        back = true;
                                    }
                                    let label = if rename.is_some() { "Rename" } else { "Save" };
                                    if ui.add(theme::primary_button(label, dark)).clicked() {
                                        done = true;
                                    }
                                });
                                if done && !name.trim().is_empty() {
                                    act = Some(match rename {
                                        Some(ty) => Action::Rename(*ty, name.clone()),
                                        None => Action::Save(name.clone()),
                                    });
                                } else if back {
                                    p.mode = Mode::List;
                                    p.error = None;
                                }
                            }
                            Mode::Deleting { ty, replacement } => {
                                let row = rows.iter().find(|r| r.id == Some(*ty));
                                let (name, used, swept, kept) = row.map_or(("", 0, 0, 0), |r| {
                                    (r.name.as_str(), r.copies, r.sweeps, r.own)
                                });
                                let mut line = format!(
                                    "Delete {name}. Its {} {}",
                                    super::types_table::uses(used, swept),
                                    super::types_table::become_said(used + swept)
                                );
                                if kept > 0 {
                                    line.push_str(&format!(
                                        " ({kept} keep the values of their own)"
                                    ));
                                }
                                ui.label(egui::RichText::new(line).color(n.secondary));
                                let named = |r: Option<u32>| -> String {
                                    r.and_then(|r| rows.iter().find(|x| x.id == Some(r)))
                                        .map_or("No type".to_owned(), |x| x.name.clone())
                                };
                                egui::ComboBox::from_id_salt("type_replacement")
                                    .icon(crate::theme::combo_icon)
                                    .selected_text(named(*replacement))
                                    .width(WIDTH)
                                    .show_ui(ui, |ui| {
                                        for r in rows.iter().filter(|r| r.id != Some(*ty)) {
                                            ui.selectable_value(
                                                replacement,
                                                r.id,
                                                row_name(r).to_owned(),
                                            );
                                        }
                                    });
                                let mut back = false;
                                ui.horizontal(|ui| {
                                    if ui.button("Cancel").clicked() {
                                        back = true;
                                    }
                                    if theme::danger_button(ui, "Delete type").clicked() {
                                        act = Some(Action::Delete(*ty, *replacement));
                                    }
                                });
                                if back {
                                    p.mode = Mode::List;
                                    p.error = None;
                                }
                            }
                            Mode::Updating => {
                                let row = of.and_then(|t| rows.iter().find(|r| r.id == Some(t)));
                                let (name, used, swept, kept) = row.map_or(("", 0, 0, 0), |r| {
                                    (r.name.as_str(), r.copies, r.sweeps, r.own)
                                });
                                // (The picked copies' own values are what the type takes:
                                // the others' are kept.)
                                let picked = self.drawing.editor.selected_instances.len();
                                let others = kept.saturating_sub(picked);
                                let mut line = format!(
                                    "Update {name} to this copy's values. Applies to {}",
                                    super::types_table::uses(used, swept)
                                );
                                if others > 0 {
                                    line.push_str(&format!(
                                        " · {others} have their own values (kept)"
                                    ));
                                }
                                ui.label(egui::RichText::new(line).color(n.secondary));
                                let mut back = false;
                                ui.horizontal(|ui| {
                                    if ui.button("Cancel").clicked() {
                                        back = true;
                                    }
                                    let label = format!("Update {name}");
                                    if ui.add(theme::primary_button(&label, dark)).clicked() {
                                        act = Some(Action::Update);
                                    }
                                });
                                if back {
                                    p.mode = Mode::List;
                                    p.error = None;
                                }
                            }
                        }
                        if let Some(e) = &p.error {
                            ui.colored_label(theme::error_color(dark), e);
                        }
                    });
            });
        // What the canvas shows meanwhile: the copies as the row lit.
        let preview = shown
            .get(p.cursor)
            .filter(|_| matches!(p.mode, Mode::List))
            .map(|r| r.id);
        if preview != p.preview {
            p.preview = preview;
            ctx.request_repaint();
        }
        // Esc steps back from a question to the rows, and from the rows closes; a click
        // outside closes (but for the one that opened it, and one in a menu of its own).
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if escape && act.is_none() && !menu_open {
            if matches!(p.mode, Mode::List) {
                act = Some(Action::Close);
            } else {
                p.mode = Mode::List;
                p.error = None;
            }
        }
        if act.is_none()
            && !p.fresh
            && area.response.clicked_elsewhere()
            && !menu_open
            && !egui::Popup::is_any_open(ctx)
        {
            act = Some(Action::Close);
        }
        p.fresh = false;
        let now = ctx.input(|i| i.time);
        // The types table takes over: the picker closes.
        if let (Some(Action::Table(from)), Some(b)) = (&act, block_id) {
            let other = rows.iter().filter_map(|r| r.id).find(|r| Some(*r) != *from);
            let ask = from.map(|from| super::types_table::Ask::Replace { from, to: other });
            self.open_types_table(b, ask);
            return;
        }
        let ed = &mut self.drawing.editor;
        // (A rename or a delete that goes through: the rows are what is asked again.)
        let answered = matches!(act, Some(Action::Rename(..) | Action::Delete(..)));
        let done: Result<bool, String> = match act {
            None => Ok(false),
            Some(Action::Close) => Ok(true),
            Some(Action::Pick(ty)) => ed
                .set_copy_type(ty)
                .map(|()| true)
                .map_err(|e| e.to_string()),
            Some(Action::Reset) => {
                ed.reset_copy_values();
                Ok(true)
            }
            Some(Action::Select(ty)) => {
                if let Some(b) = block_id {
                    ed.select_type(b, Some(ty));
                }
                Ok(true)
            }
            Some(Action::Table(_)) => Ok(true),
            Some(Action::Save(name)) => ed
                .save_copy_as_type(&name)
                .map(|_| true)
                .map_err(|e| e.to_string()),
            Some(Action::Update) => match ed.update_type_from_copy() {
                Ok(failed) => {
                    if failed > 0 {
                        self.set_status(
                            format!(
                                "{} can't be drawn with their own values on top of it any \
                                 more: they keep the shape they had",
                                copies(failed)
                            ),
                            true,
                            now,
                        );
                    }
                    Ok(true)
                }
                Err(e) => Err(e.to_string()),
            },
            Some(Action::Rename(ty, name)) => match block_id {
                Some(b) => ed
                    .rename_type(b, ty, &name)
                    .map(|()| false)
                    .map_err(|e| e.to_string()),
                None => Ok(true),
            },
            Some(Action::Delete(ty, replacement)) => match block_id {
                Some(b) => ed
                    .delete_type(b, ty, replacement)
                    .map(|()| false)
                    .map_err(|e| e.to_string()),
                None => Ok(true),
            },
        };
        match done {
            Ok(true) => {}
            Ok(false) => {
                if answered {
                    p.mode = Mode::List;
                    p.error = None;
                }
                self.drawing.type_picker = Some(p);
            }
            Err(e) => {
                p.error = Some(e);
                self.drawing.type_picker = Some(p);
            }
        }
    }

    /// The chip beside the picked copies of a parametric block on the canvas: their type,
    /// and the way into the picker. Shown while the Select tool is idle.
    pub(crate) fn type_chip(
        &mut self,
        ctx: &egui::Context,
        canvas: &egui::Response,
        map: &crate::overlay::ScreenMap,
    ) {
        let ed = &self.drawing.editor;
        if self.show_start
            || self.tool.kind() != ToolKind::Select
            || self.tool.is_busy()
            || self.drawing.view.sheet_preview
            || canvas.is_pointer_button_down_on()
            || canvas.dragged()
            || !ed.selection.is_empty()
            || self.any_dialog_open()
        {
            return;
        }
        let Some(block) = ed.picked_parametric_block().and_then(|b| ed.doc.block(b)) else {
            return;
        };
        let Some(caption) = self.type_caption() else {
            return;
        };
        let text = format!("{} · {caption}", block.name);
        let picks: Vec<egui::Rect> = ed
            .selected_instances
            .iter()
            .take(500)
            .map(|c| ed.instance_bounds(*c))
            .filter(|b| !b.is_empty())
            .map(|b| egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max)))
            .collect();
        let dark = ctx.theme() == egui::Theme::Dark;
        let n = theme::neutrals(dark);
        let font = egui::FontId::proportional(theme::size::LABEL);
        let galley = ctx.fonts_mut(|f| f.layout_no_wrap(text.clone(), font, n.text));
        let size = egui::vec2((galley.size().x + 38.0).min(360.0), CHIP);
        let rect = super::quick_bar::place(map.rect, size, &picks, &[], &self.floating_windows());
        let mut open = false;
        egui::Area::new(egui::Id::new("type_chip"))
            .order(egui::Order::Middle)
            .fixed_pos(rect.min)
            .constrain_to(map.rect)
            .constrain(false)
            .default_size(rect.size())
            .show(ctx, |ui| {
                let (r, response) = ui.allocate_exact_size(size, egui::Sense::click());
                let response = response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("The copy's type: pick another");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        format!("Type of the picked copy: {text}"),
                    )
                });
                let fill = if response.hovered() {
                    n.faint
                } else {
                    n.raised
                };
                ui.painter().rect(
                    r,
                    theme::radius::MENU,
                    fill,
                    egui::Stroke::new(1.0, n.control_border),
                    egui::StrokeKind::Inside,
                );
                let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                    r.min,
                    egui::pos2(r.right() - 24.0, r.bottom()),
                ));
                clip.galley(
                    egui::pos2(r.left() + 12.0, r.center().y - galley.size().y / 2.0),
                    galley.clone(),
                    n.text,
                );
                crate::icons::glyph(
                    ui.painter(),
                    egui::Rect::from_center_size(
                        egui::pos2(r.right() - 14.0, r.center().y),
                        egui::Vec2::splat(12.0),
                    ),
                    Glyph::ChevronDown,
                    n.secondary,
                );
                open = response.clicked();
            });
        if open {
            if self.type_picker_open() {
                self.drawing.type_picker = None;
            } else {
                self.open_type_picker(rect.left_bottom() + egui::vec2(0.0, 4.0));
            }
        }
    }
}
