//! Blocks in the app: the Blocks tab (library), the inspector for picked copies, and the
//! block-editing banner.

use drift_core::{BlockId, InstanceId, Shape};

use crate::*;

/// What the Blender profile checkbox does.
const PROFILE_HINT: &str = "Saving writes the block's curves, from its base point, to a \
    profiles file beside the drawing, for the Drift Profiles add-on to sweep or lathe in \
    Blender. Blender updates each time you save";

/// A block's thumbnail: its curves fitted into `size`.
fn thumbnail(ui: &mut egui::Ui, items: &[drift_core::BlockItem], size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let visuals = ui.visuals();
    ui.painter()
        .rect_filled(rect, theme::radius::CONTROL, visuals.extreme_bg_color);
    paint_block(ui.painter(), rect.shrink(5.0), items, visuals.text_color());
    response
}

/// A block's curves fitted into `rect`.
fn paint_block(
    painter: &egui::Painter,
    rect: egui::Rect,
    items: &[drift_core::BlockItem],
    color: egui::Color32,
) {
    paint_block_fit(painter, rect, items, color, None);
}

/// A block's curves in `rect`, at the scale that fits something `extent` across (its own
/// extent, with none): outlines side by side at one scale show their sizes.
pub(crate) fn paint_block_fit(
    painter: &egui::Painter,
    rect: egui::Rect,
    items: &[drift_core::BlockItem],
    color: egui::Color32,
    extent: Option<f64>,
) {
    let mut b = drift_core::Bounds::EMPTY;
    for item in items {
        let s = item.shape.bounds();
        b.include(s.min);
        b.include(s.max);
    }
    if b.is_empty() {
        return;
    }
    let extent = extent
        .unwrap_or_else(|| (b.max - b.min).max_element())
        .max(1e-9);
    let scale = rect.width().min(rect.height()) as f64 / extent;
    let c = b.center();
    let to = |p: DVec2| {
        let d = (p - c) * scale;
        rect.center() + egui::vec2(d.x as f32, -d.y as f32)
    };
    let stroke = egui::Stroke::new(1.25, color);
    for item in items {
        match item.shape {
            Shape::Line { a, b } => {
                painter.line_segment([to(a), to(b)], stroke);
            }
            Shape::Circle { center, radius } => {
                painter.circle_stroke(to(center), (radius * scale) as f32, stroke);
            }
            Shape::Arc { .. } | Shape::Ellipse { .. } | Shape::Bezier { .. } => {
                let tol = drift_core::tolerance::FLATTEN_PX / scale;
                let pts = item.shape.flatten(tol).into_iter().map(to).collect();
                painter.add(egui::Shape::line(pts, stroke));
            }
            Shape::Point(_) => {}
        }
    }
}

/// A library type as a tile: its thumbnail over its type name. `added`: the drawing has it.
fn library_tile(
    ui: &mut egui::Ui,
    entry: &drift_edit::library::Entry,
    added: bool,
    width: f32,
) -> egui::Response {
    let size = egui::vec2(width, width + 14.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let name = entry.name.clone();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name.clone())
    });
    let visuals = ui.visuals();
    let dark = visuals.dark_mode;
    let thumb = egui::Rect::from_min_size(rect.min, egui::vec2(size.x, size.x));
    let fill = if response.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        visuals.extreme_bg_color
    };
    ui.painter()
        .rect_filled(thumb, theme::radius::CONTROL, fill);
    if added {
        ui.painter().rect_stroke(
            thumb,
            theme::radius::CONTROL,
            egui::Stroke::new(1.0, theme::accent(dark).gamma_multiply(0.8)),
            egui::StrokeKind::Inside,
        );
    }
    paint_block(
        ui.painter(),
        thumb.shrink(7.0),
        entry.drawn().0,
        visuals.text_color(),
    );
    let font = egui::FontId::proportional(theme::size::CAPTION);
    let ink = visuals.weak_text_color();
    let galley = ui
        .painter()
        .layout(entry.type_name.clone(), font, ink, size.x);
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            thumb.bottom() + 2.0,
        ),
        galley,
        ink,
    );
    response
}

impl DriftApp {
    /// Pick a block to place: the Place block tool, with that block, as the type it was
    /// last placed as (while the block still has it; else as drawn).
    pub(crate) fn start_placing(&mut self, block: BlockId) {
        let last = self.drawing.last_types.get(&block).copied();
        let set = last
            .filter(|set| {
                let b = self.drawing.editor.doc.block(block);
                b.is_some_and(|b| b.sets.get(set).is_some_and(drift_core::ValueSet::is_type))
            })
            .unwrap_or(drift_core::blocks::AS_DRAWN);
        self.start_placing_type(block, set);
    }

    /// Space in the Place block tool stepped to the block's next type: it is remembered,
    /// and said.
    pub(crate) fn placing_type_stepped(&mut self, now: f64) {
        let ed = &self.drawing.editor;
        let Some((id, block)) = ed.place_block.and_then(|b| Some((b, ed.doc.block(b)?))) else {
            return;
        };
        let set = ed.place_set;
        let name = block
            .sets
            .get(&set)
            .map_or("No type", |s| s.name.as_str())
            .to_owned();
        let said = format!("{} · {name} (Space: next type)", block.name);
        self.drawing.last_types.insert(id, set);
        self.set_status(said, false, now);
    }

    /// Pick a type of a block to place: the Place block tool, with copies that show it.
    pub(crate) fn start_placing_type(&mut self, block: BlockId, set: u32) {
        self.drawing.editor.place_block = Some(block);
        self.drawing.editor.place_set = set;
        self.drawing.last_types.insert(block, set);
        self.set_tool(ToolKind::Block);
    }

    /// Rename a block as its name is typed: one undo step for the typing, and only to a
    /// name no other block has.
    fn rename_block_typed(&mut self, block: BlockId, name: &str) {
        let name = name.trim();
        let ed = &mut self.drawing.editor;
        if name.is_empty() || ed.doc.block_named(name).is_some_and(|b| b != block) {
            return;
        }
        let Some(mut b) = ed.doc.block(block).cloned() else {
            return;
        };
        b.name = name.to_owned();
        ed.doc.begin();
        ed.doc.set_block(block, b);
        let tx = ed.doc.commit("Rename block");
        if ed.history.undo_label() == Some("Rename block") {
            ed.history.merge_into_last(tx);
        } else {
            ed.history.push(tx);
        }
    }

    /// Make a block from a group, saying why not if it can't be.
    pub(crate) fn block_from_group(&mut self, g: drift_core::GroupId, now: f64) {
        if let Err(e) = self.drawing.editor.block_from_group(g) {
            self.set_status(e, true, now);
        }
    }

    /// Make a block of the selection: first pick its base point (Enter keeps the centre).
    pub(crate) fn start_make_block(&mut self, name: &str) {
        match self.drawing.editor.check_make_block(name) {
            Ok(()) => {
                self.set_tool(ToolKind::BasePoint);
                self.drawing.editor.base_point_pick =
                    Some(drift_edit::blocks::BasePointPick::Make(name.to_owned()));
                self.status_next =
                    Some("Click the block's base point, or press Enter for the center".into());
            }
            Err(e) => self.status_next = Some(e),
        }
    }

    /// Set the base point of `copy`'s block: pick it on that copy (Enter: the centre).
    pub(crate) fn start_set_base_point(&mut self, copy: drift_core::InstanceId) {
        self.set_tool(ToolKind::BasePoint);
        self.drawing.editor.base_point_pick = Some(drift_edit::blocks::BasePointPick::Block(copy));
        self.status_next = Some(
            "Click the new base point: every copy stays where it is (Enter: the center)".into(),
        );
    }

    /// A copy of `block` to pick its base point on: a picked one, else the first.
    fn copy_of(&self, block: BlockId) -> Option<drift_core::InstanceId> {
        let copies = || {
            self.drawing
                .editor
                .doc
                .instances()
                .filter(move |(_, i)| i.block == block)
                .map(|(id, _)| id)
        };
        copies()
            .find(|id| self.drawing.editor.selected_instances.contains(id))
            .or_else(|| copies().next())
    }

    /// The Blocks tab.
    pub(crate) fn blocks_panel(&mut self, ui: &mut egui::Ui) {
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        let output = theme::pane_scroll(ui, area, |ui| self.blocks_contents(ui));
        self.panel_scrolled(ui, crate::dock::Panel::Blocks, &output);
    }

    fn blocks_contents(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        let blocks: Vec<(BlockId, drift_core::Block)> = self
            .drawing
            .editor
            .doc
            .blocks()
            .map(|(id, b)| (id, b.clone()))
            .collect();
        let counts = self.drawing.editor.copy_counts();
        if !self.drawing.editor.selection.is_empty() {
            theme::section(ui, "New block");
            ui.horizontal(|ui| {
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut self.new_block_name)
                        .hint_text(format!("Block {}", blocks.len() + 1))
                        .desired_width(ui.available_width() - 56.0 - ui.spacing().item_spacing.x),
                );
                if ui
                    .add(egui::Button::new("Make").min_size(egui::vec2(56.0, 0.0)))
                    .on_hover_text(
                        "Make a block from the selection; a copy takes its place. Then click \
                         its base point, or press Enter for the center",
                    )
                    .clicked()
                {
                    let name = std::mem::take(&mut self.new_block_name);
                    self.start_make_block(&name);
                }
            });
        }
        ui.add_space(4.0);
        let width = ui.available_width();
        theme::search_field(
            ui,
            &mut self.block_search,
            "Search blocks and the library",
            width,
        );
        let search = self.block_search.trim().to_owned();
        let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
        let shown: Vec<&(BlockId, drift_core::Block)> = blocks
            .iter()
            .filter(|(_, b)| {
                let name = b.name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .collect();
        let unused = blocks
            .iter()
            .filter(|(id, _)| counts.get(id).copied().unwrap_or(0) == 0)
            .count();
        theme::section(
            ui,
            &if shown.len() == blocks.len() {
                format!("In the drawing · {}", blocks.len())
            } else {
                format!("In the drawing · {} of {}", shown.len(), blocks.len())
            },
        );
        if blocks.is_empty() {
            ui.label(
                egui::RichText::new(
                    "A block is drawn once and placed many times: edit it and every copy \
                     updates. Select geometry and make one, or pick one from the library \
                     below.",
                )
                .weak(),
            );
        }
        let mut place = None;
        let mut place_type = None;
        let mut types = None;
        let mut delete = None;
        let mut rename = None;
        let mut base_point = None;
        let mut profile = None;
        for (id, block) in shown {
            let placed =
                self.tool.kind() == ToolKind::Block && self.drawing.editor.place_block == Some(*id);
            // (One of its types being placed is marked on that type's row, under it.)
            let placing = placed
                .then(|| block.type_of(self.drawing.editor.place_set))
                .flatten();
            let picked = placed && placing.is_none();
            // (Filled in once it is known whether the pointer is on the row.)
            let backdrop = ui.painter().add(egui::Shape::Noop);
            let row = egui::Frame::new()
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let thumb = thumbnail(ui, &block.items, 40.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add_space(3.0);
                            let mut name = egui::RichText::new(&block.name);
                            if picked {
                                name = name.family(theme::bold());
                            }
                            if ui
                                .add(
                                    egui::Label::new(name)
                                        .sense(egui::Sense::click())
                                        .truncate(),
                                )
                                .clicked()
                            {
                                place = Some(*id);
                            }
                            let n = counts.get(id).copied().unwrap_or(0);
                            let copies = match n {
                                0 => "Not placed".to_owned(),
                                1 => "1 copy".to_owned(),
                                n => format!("{n} copies"),
                            };
                            let copies = match block.types().len() {
                                0 => copies,
                                1 => format!("{copies} · 1 type"),
                                t => format!("{copies} · {t} types"),
                            };
                            ui.label(
                                egui::RichText::new(if block.profile {
                                    format!("{copies} · Blender profile")
                                } else {
                                    copies
                                })
                                .size(theme::size::CAPTION)
                                .color(ui.visuals().weak_text_color()),
                            );
                        });
                        if thumb.clicked() {
                            place = Some(*id);
                        }
                    });
                });
            let response = row.response.interact(egui::Sense::click());
            if let Some(fill) = theme::row_fill(ui.visuals().dark_mode, picked, response.hovered())
            {
                ui.painter().set(
                    backdrop,
                    egui::epaint::RectShape::filled(response.rect, theme::radius::CONTROL, fill),
                );
            }
            let response = response.on_hover_text("Click to place copies (I)");
            if response.clicked() {
                place = Some(*id);
            }
            // Stays open while the name is typed: closes on a click outside, or an action.
            egui::Popup::context_menu(&response)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    if ui.button("Place copies").clicked() {
                        place = Some(*id);
                        ui.close();
                    }
                    if ui.button("Select all copies").clicked() {
                        self.drawing.editor.select_copies(*id);
                        ui.close();
                    }
                    if block.is_parametric() && ui.button("Edit types…").clicked() {
                        types = Some(*id);
                        ui.close();
                    }
                    let copy = self.copy_of(*id);
                    if ui
                        .add_enabled(copy.is_some(), egui::Button::new("Set base point"))
                        .on_hover_text("Click a new base point on a copy; every copy stays put")
                        .on_disabled_hover_text("Place a copy first, to pick the point on")
                        .clicked()
                        && let Some(copy) = copy
                    {
                        base_point = Some(copy);
                        ui.close();
                    }
                    let mut is_profile = block.profile;
                    if crate::theme::checkbox(ui, &mut is_profile, "Blender profile")
                        .on_hover_text(PROFILE_HINT)
                        .changed()
                    {
                        profile = Some((*id, is_profile));
                    }
                    // What's typed is kept between frames until the field loses focus.
                    let typed = egui::Id::new(("block_name_typed", *id));
                    let mut name = ui
                        .data(|d| d.get_temp::<String>(typed))
                        .unwrap_or_else(|| block.name.clone());
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        let field = theme::field(ui, egui::TextEdit::singleline(&mut name));
                        if field.changed() {
                            ui.data_mut(|d| d.insert_temp(typed, name.clone()));
                        }
                        if field.lost_focus() {
                            ui.data_mut(|d| d.remove::<String>(typed));
                            if name.trim() != block.name {
                                rename = Some((*id, name.trim().to_owned()));
                            }
                        }
                    });
                    ui.separator();
                    if ui
                        .button(
                            egui::RichText::new("Delete block and copies")
                                .color(crate::theme::error_color(ui.visuals().dark_mode)),
                        )
                        .clicked()
                    {
                        delete = Some(*id);
                        ui.close();
                    }
                });
            // The block's types, under it: click one to place copies that show it.
            for (set, t) in block.types() {
                let on = placing == Some(set);
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 20.0),
                    egui::Sense::click(),
                );
                let label = format!("{} – {}", block.name, t.name);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone())
                });
                theme::paint_row(ui, rect, on, response.hovered());
                let font = if on {
                    egui::FontId::new(theme::size::CAPTION, theme::bold())
                } else {
                    egui::FontId::proportional(theme::size::CAPTION)
                };
                let ink = if on || response.hovered() {
                    ui.visuals().text_color()
                } else {
                    ui.visuals().weak_text_color()
                };
                // (Under the block's name: past its thumbnail.)
                ui.painter().text(
                    egui::pos2(rect.left() + 52.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &t.name,
                    font,
                    ink,
                );
                if response
                    .on_hover_text("Click to place copies of this type")
                    .clicked()
                {
                    place_type = Some((*id, set));
                }
            }
        }
        if unused > 0
            && ui
                .button("Purge unused")
                .on_hover_text(format!(
                    "Delete the {unused} block{} with no copies in the drawing",
                    if unused == 1 { "" } else { "s" }
                ))
                .clicked()
        {
            let n = self.drawing.editor.purge_unused_blocks();
            self.set_status(
                format!("Purged {n} unused block{}", if n == 1 { "" } else { "s" }),
                false,
                now,
            );
        }
        if let Some(id) = place {
            self.start_placing(id);
        }
        if let Some(id) = types {
            self.open_types_table(id, None);
        }
        if let Some((id, set)) = place_type {
            self.start_placing_type(id, set);
        }
        if let Some(copy) = base_point {
            self.start_set_base_point(copy);
        }
        if let Some((id, on)) = profile {
            self.drawing.editor.set_block_profile(id, on);
        }
        if let Some((id, name)) = rename
            && let Err(e) = self
                .drawing
                .editor
                .rename(drift_edit::blocks::RenameTarget::Block(id), &name)
        {
            self.drawing.editor.out.notice = Some(e);
        }
        if let Some(id) = delete {
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.remove_block(id);
            self.drawing.editor.commit("Delete block");
            self.drawing.editor.selected_instances.clear();
            if self.drawing.editor.place_block == Some(id) {
                self.drawing.editor.place_block = None;
            }
        }
        self.library_section(ui, &search, now);
    }

    /// The library: a category (or a search across all of them), its families and their
    /// types. Clicking a type adds it to the drawing, once, and starts placing it.
    fn library_section(&mut self, ui: &mut egui::Ui, search: &str, now: f64) {
        use drift_edit::library::{self, Category};
        theme::section(ui, "Library");
        let label = |c: Option<Category>| c.map_or("All categories", Category::label);
        egui::ComboBox::from_id_salt("library_category")
            .icon(crate::theme::combo_icon)
            .selected_text(label(self.library_category))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.library_category, None, label(None));
                for c in Category::ALL {
                    ui.selectable_value(&mut self.library_category, Some(c), label(Some(c)));
                }
            });
        let metric = self.drawing.editor.doc.units().length.is_metric();
        let entries: Vec<&library::Entry> = library::all()
            .iter()
            .filter(|e| {
                if search.is_empty() {
                    // A family that comes in metric and US sizes shows the drawing's.
                    self.library_category.is_none_or(|c| e.category == c)
                        && e.metric.is_none_or(|m| m == metric)
                } else {
                    e.matches(search)
                }
            })
            .collect();
        // (The types of a parametric family share one block.)
        let missing = entries
            .iter()
            .filter(|e| self.drawing.editor.doc.block_named(&e.block.name).is_none())
            .map(|e| e.block.name.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        ui.horizontal(|ui| {
            ui.set_min_height(theme::ROW_HEIGHT);
            theme::hint(
                ui,
                &if search.is_empty() {
                    format!(
                        "{} blocks · {} sizes",
                        entries.len(),
                        if metric { "metric" } else { "imperial" }
                    )
                } else {
                    format!("{} found in all categories", entries.len())
                },
            );
            // (At the row's end, under the menu's arrow.)
            let add_all = missing > 0
                && ui
                    .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.small_button("Add all")
                            .on_hover_text(format!(
                                "Add the {missing} shown that the drawing doesn't have yet, \
                                 without placing them"
                            ))
                            .clicked()
                    })
                    .inner;
            if add_all {
                let n = self
                    .drawing
                    .editor
                    .add_library_blocks(entries.iter().copied());
                self.set_status(
                    format!("Added {n} block{}", if n == 1 { "" } else { "s" }),
                    false,
                    now,
                );
            }
        });
        let mut chosen = None;
        for family in entries.chunk_by(|a, b| a.family == b.family) {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(family[0].family)
                    .size(theme::size::CAPTION)
                    .family(theme::bold())
                    .color(ui.visuals().weak_text_color()),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                // As many tiles across as fit at about 62 points, stretched to fill the row.
                let room = ui.available_width();
                let across = ((room + 6.0) / 68.0).floor().max(1.0);
                let width = ((room - 6.0 * (across - 1.0)) / across).floor();
                for e in family {
                    let added = self.drawing.editor.doc.block_named(&e.block.name).is_some();
                    let what = if e.block.is_parametric() {
                        format!(
                            "{}\nA size of the block {}: a copy takes any other in the \
                             Inspector",
                            e.name, e.block.name
                        )
                    } else {
                        e.name.clone()
                    };
                    let tile = library_tile(ui, e, added, width).on_hover_text(format!(
                        "{what}\n{}",
                        if added {
                            "In the drawing: click to place copies"
                        } else {
                            "Click to add it and place copies"
                        }
                    ));
                    if tile.clicked() {
                        chosen = Some(*e);
                    }
                }
            });
        }
        if entries.is_empty() {
            ui.label(egui::RichText::new("Nothing in the library matches.").weak());
        }
        if let Some(e) = chosen {
            let (id, set) = self.drawing.editor.library_type(e);
            self.start_placing_type(id, set);
        }
    }

    /// The inspector for picked copies of blocks. Returns true if any are picked.
    pub(crate) fn instance_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.drawing.editor.selection.is_empty()
            || self.drawing.editor.selected_instances.is_empty()
        {
            return false;
        }
        let picked: Vec<(InstanceId, drift_core::Instance)> =
            self.drawing.editor.picked_instances();
        let Some(&(first_id, first)) = picked.first() else {
            return false;
        };
        let doc = &self.drawing.editor.doc;
        let name = doc
            .block(first.block)
            .map_or("?".to_owned(), |b| b.name.clone());
        let heading = if picked.len() == 1 {
            name.clone()
        } else {
            format!("{} copies", picked.len())
        };
        crate::app::panels::title(ui, Some(ToolKind::Block), &heading, "Block copy");
        self.inspector_layer_row(ui);
        let doc = &self.drawing.editor.doc;
        let blocks: Vec<(BlockId, String)> =
            doc.blocks().map(|(id, b)| (id, b.name.clone())).collect();
        let units = doc.units();
        let copies = self
            .drawing
            .editor
            .copy_counts()
            .get(&first.block)
            .copied()
            .unwrap_or(0);
        theme::section(ui, "Block copy");
        // What is typed stays as typed while the field has the keyboard: the block takes it
        // trimmed (and not at all while it is empty or another block's name), so the field
        // rebuilt from the block's name dropped a space typed at the end (#336).
        let kept = egui::Id::new(("block_copy_name_typed", first.block));
        let mut typed = ui
            .data(|d| d.get_temp::<String>(kept))
            .unwrap_or_else(|| name.clone());
        theme::row(ui, "Name", |ui| {
            let field = crate::theme::field(
                ui,
                egui::TextEdit::singleline(&mut typed).desired_width(ui.available_width()),
            )
            .on_hover_text("The block's name: every copy shares it");
            if field.has_focus() {
                ui.data_mut(|d| d.insert_temp(kept, typed.clone()));
            } else {
                ui.data_mut(|d| d.remove::<String>(kept));
            }
            if field.changed() {
                self.rename_block_typed(first.block, &typed);
            }
        });
        let mut replace = None;
        theme::row(ui, "Definition", |ui| {
            egui::ComboBox::from_id_salt("instance_block")
                .icon(crate::theme::combo_icon)
                .selected_text(format!(
                    "{name} · {copies} {}",
                    if copies == 1 { "copy" } else { "copies" }
                ))
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| {
                    for (id, n) in &blocks {
                        if ui.selectable_label(*id == first.block, n).clicked() {
                            replace = Some(*id);
                        }
                    }
                })
                .response
                .on_hover_text("A block is a thing you reuse: pick another to put in its place");
        });
        if let Some(b) = replace {
            self.drawing.editor.replace_block(b);
        }
        ui.horizontal_wrapped(|ui| {
            if picked.len() == 1
                && ui
                    .button("Edit in place")
                    .on_hover_text(
                        "Change the block in place: every copy updates (or double-click it)",
                    )
                    .clicked()
            {
                self.drawing.editor.edit_block(first_id);
            }
            if ui
                .button("Explode")
                .on_hover_text("Turn the copy back into ordinary geometry")
                .clicked()
            {
                self.drawing.editor.explode_selected();
            }
            if ui
                .button("Explode to group")
                .on_hover_text("Turn the copy into a group named after the block, with its fills")
                .clicked()
            {
                self.drawing.editor.explode_to_groups();
            }
            if copies > picked.len()
                && ui
                    .button("Make unique")
                    .on_hover_text(
                        "Give what is picked a block of its own, so editing it leaves the \
                         other copies alone",
                    )
                    .clicked()
            {
                self.drawing.editor.make_unique();
            }
        });
        if self.drawing.editor.selected_instances.is_empty() {
            return true;
        }
        self.copy_values_section(ui);
        let parametric = self
            .drawing
            .editor
            .doc
            .block(first.block)
            .is_some_and(|b| b.is_parametric());
        let mut is_profile = self
            .drawing
            .editor
            .doc
            .block(first.block)
            .is_some_and(|b| b.profile);
        if crate::theme::checkbox(ui, &mut is_profile, "Blender profile")
            .on_hover_text(PROFILE_HINT)
            .changed()
        {
            self.drawing
                .editor
                .set_block_profile(first.block, is_profile);
        }
        let mut edited = first;
        if picked.len() == 1 {
            theme::section(ui, "Placement");
            let unit = units.length.mm_per_unit();
            let length_row = |ui: &mut egui::Ui, label: &str, v: &mut f64| {
                theme::row(ui, label, |ui| {
                    let mut shown = *v / unit;
                    if crate::theme::drag(
                        ui,
                        egui::DragValue::new(&mut shown)
                            .speed(1.0)
                            .max_decimals(4)
                            .suffix(format!(" {}", units.length.symbol())),
                    )
                    .changed()
                    {
                        *v = shown * unit;
                    }
                });
            };
            length_row(ui, "X", &mut edited.at.x);
            length_row(ui, "Y", &mut edited.at.y);
            theme::row(ui, "Angle", |ui| {
                crate::theme::drag(
                    ui,
                    egui::DragValue::new(&mut edited.angle)
                        .speed(1.0)
                        .max_decimals(4)
                        .suffix("°"),
                );
            });
            if let Some(k) = theme::preset_row(ui, &["0", "90", "180", "270"]) {
                edited.angle = 90.0 * k as f64;
            }
            // (A block with values is sized by them: scaled, a copy would measure other
            // than its values say.)
            if !parametric || edited.scale != 1.0 {
                theme::row(ui, "Scale", |ui| {
                    crate::theme::drag(
                        ui,
                        egui::DragValue::new(&mut edited.scale)
                            .speed(0.01)
                            .range(0.001..=1000.0)
                            .prefix("× "),
                    );
                });
            }
            theme::row(ui, "", |ui| {
                crate::theme::checkbox(ui, &mut edited.mirror, "Mirror");
            });
        }
        // (Only a lone copy's placement is edited here; the layer row is at the top.)
        if edited != first {
            self.drawing.editor.doc.begin();
            let _ = self.drawing.editor.doc.set_instance(first_id, edited);
            self.drawing.editor.commit("Edit block copy");
        }
        let now = ui.input(|i| i.time);
        self.array_panel(ui, now);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if picked.len() == 1
                && ui
                    .button("Set base point")
                    .on_hover_text(
                        "Click a new base point for the block: every copy stays where it is",
                    )
                    .clicked()
            {
                self.start_set_base_point(first_id);
            }
            if ui.button("Select all copies").clicked() {
                self.drawing.editor.select_copies(first.block);
            }
        });
        ui.add_space(12.0);
        if theme::danger_button(ui, "Delete").clicked() {
            self.drawing.editor.delete_selection();
        }
        true
    }

    /// The values of the picked copies of a parametric block (#607): each of the block's
    /// variables, with what these copies have for it. Typing another gives the copies a
    /// value of their own (Enter); typing the block's goes back to it.
    fn copy_values_section(&mut self, ui: &mut egui::Ui) {
        let values = self.drawing.editor.copy_values();
        if values.is_empty() {
            return;
        }
        let own = values.iter().any(|v| v.own || v.mixed);
        // The type the copies are of, when they are all of one, and whether they change it.
        let ty = self
            .drawing
            .editor
            .copy_type()
            .filter(|t| !t.mixed && t.id.is_some());
        let heading = match (&ty, own) {
            (Some(_), _) => "Values".to_owned(),
            (None, true) => "Values · custom".to_owned(),
            (None, false) => "Values".to_owned(),
        };
        theme::section(ui, &heading);
        let now = ui.input(|i| i.time);
        // The Type row: the copies' type, and the way into the type picker.
        if let Some(caption) = self.type_caption() {
            let mut open = None;
            theme::row(ui, "Type", |ui| {
                let button = ui
                    .add_sized(
                        [ui.available_width(), ui.spacing().interact_size.y],
                        egui::Button::new(caption).truncate(),
                    )
                    .on_hover_text(
                        "The copy's type. Pick another of the block's types, or save these \
                         values as one",
                    );
                if button.clicked() {
                    open = Some(button.rect.left_bottom() + egui::vec2(0.0, 4.0));
                }
            });
            if let Some(at) = open {
                if self.type_picker_open() {
                    self.drawing.type_picker = None;
                } else {
                    self.open_type_picker(at);
                }
            }
        }
        let mut revert = None;
        let mut set = None;
        for v in &values {
            let kept = egui::Id::new(("copy_value_typed", v.variable.0));
            let mut typed = ui.data(|d| d.get_temp::<String>(kept)).unwrap_or_else(|| {
                if v.mixed {
                    String::new()
                } else {
                    v.expr.clone()
                }
            });
            theme::row(ui, &v.name, |ui| {
                let field = crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut typed)
                        .desired_width(ui.available_width())
                        .hint_text(if v.mixed { "Varies" } else { "" }),
                )
                .on_hover_text(if v.own {
                    "This copy's own value. Reset, or type its type's value (the block's, \
                     with no type), to follow that again"
                } else {
                    "The block's value. Type another and press Enter to give this copy its own"
                });
                if field.has_focus() {
                    ui.data_mut(|d| d.insert_temp(kept, typed.clone()));
                } else {
                    ui.data_mut(|d| d.remove::<String>(kept));
                }
                if field.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !typed.trim().is_empty()
                    && (v.mixed || typed.trim() != v.expr)
                {
                    set = Some((v.variable, typed.clone(), v.name.clone()));
                }
                // The copy's own value: back to its type's.
                if v.own {
                    let spot = egui::Rect::from_center_size(
                        egui::pos2(field.rect.right() - 12.0, field.rect.center().y),
                        egui::Vec2::splat(18.0),
                    );
                    let back = ui
                        .interact(
                            spot,
                            ui.id().with(("revert_value", v.variable.0)),
                            egui::Sense::click(),
                        )
                        .on_hover_text("The copy's own value: back to its type's");
                    let name = v.name.clone();
                    back.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            format!("Revert {name}"),
                        )
                    });
                    let n = theme::neutrals(ui.visuals().dark_mode);
                    crate::icons::glyph(
                        ui.painter(),
                        spot.shrink(3.0),
                        crate::icons::Glyph::Reset,
                        if back.hovered() { n.text } else { n.secondary },
                    );
                    if back.clicked() {
                        revert = Some((v.variable, v.name.clone()));
                    }
                }
            });
        }
        if self.drawing.editor.copy_values_failed() {
            theme::hint(
                ui,
                "The block can't be drawn with these values since it was edited: the copy \
                 keeps the shape it had.",
            );
        }
        if own
            && ui
                .button("Reset values")
                .on_hover_text("Show the block as it was drawn")
                .clicked()
        {
            self.drawing.editor.reset_copy_values();
        }
        if let Some((variable, text, name)) = set
            && let Err(e) = self.drawing.editor.set_copy_value(variable, &text)
        {
            self.set_status(format!("Can't set {name}: {e}"), true, now);
        }
        if let Some((variable, name)) = revert
            && let Err(e) = self.drawing.editor.revert_copy_value(variable)
        {
            self.set_status(format!("Can't revert {name}: {e}"), true, now);
        }
    }

    /// While a block is edited in place: what it is and how to finish. Returns true if so.
    pub(crate) fn block_edit_banner(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(edit) = self.drawing.editor.block_edit else {
            return false;
        };
        let name = self
            .drawing
            .editor
            .doc
            .block(edit.block)
            .map_or_else(String::new, |b| b.name.clone());
        theme::section(ui, "Editing block");
        ui.label(
            egui::RichText::new(&name)
                .family(theme::bold())
                .size(theme::size::TITLE),
        );
        let copies = self
            .drawing
            .editor
            .copy_counts()
            .get(&edit.block)
            .copied()
            .unwrap_or(0);
        let updates = match copies {
            0 | 1 => "Its copy updates when you finish.".to_owned(),
            n => format!("All {n} copies update when you finish."),
        };
        ui.label(
            egui::RichText::new(format!(
                "Change it with any tool; what you draw becomes part of it, with its \
                 relations and dimensions. {updates}"
            ))
            .small()
            .weak(),
        );
        if ui
            .add_sized(
                [ui.available_width(), 26.0],
                egui::Button::new("Finish editing"),
            )
            .on_hover_text("Esc")
            .clicked()
        {
            self.drawing.editor.finish_block_edit();
        }
        if ui
            .add_sized(
                [ui.available_width(), 26.0],
                egui::Button::new("Set base point"),
            )
            .on_hover_text("Click a new base point (shown as a cross); every copy stays put")
            .clicked()
        {
            self.start_set_base_point(edit.instance);
        }
        ui.separator();
        false
    }
}
