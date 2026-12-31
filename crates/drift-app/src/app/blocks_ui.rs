//! Blocks in the app: the Blocks tab (library), the inspector for picked copies, and the
//! block-editing banner.

use crate::app::inspector::{Foot, Skeleton};
use drift_core::{BlockId, InstanceId, Shape};

use crate::*;

/// What the Blender profile checkbox does.
const PROFILE_HINT: &str = "Saving writes the block's curves, from its base point, to a \
    profiles file beside the drawing, for the Drift add-on to sweep or lathe in \
    Blender. After that Blender follows each change. The Sweep tool lists it too";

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
    // (Less what the block's values hide.)
    let shown = || items.iter().filter(|i| !i.hidden);
    let mut b = drift_core::Bounds::EMPTY;
    for item in shown() {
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
    for item in shown() {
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

/// The most curves of a thumbnail: the largest ones say what it is.
const MOST_CURVES: usize = 1200;

/// `items` for a thumbnail: no more than [`MOST_CURVES`], the largest.
pub(super) fn thumbnail(items: &[drift_core::BlockItem]) -> Vec<drift_core::BlockItem> {
    let mut items: Vec<drift_core::BlockItem> = items
        .iter()
        .filter(|i| !i.hidden && !matches!(i.shape, Shape::Point(_)))
        .cloned()
        .collect();
    if items.len() > MOST_CURVES {
        let size = |i: &drift_core::BlockItem| {
            let b = i.shape.bounds();
            (b.max - b.min).length()
        };
        items.sort_by(|a, b| size(b).total_cmp(&size(a)));
        items.truncate(MOST_CURVES);
    }
    items
}

/// A tile's caption laid out: its words wrapped to `width`, each line centred.
fn tile_caption(ui: &egui::Ui, text: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(theme::size::CAPTION);
    let ink = ui.visuals().weak_text_color();
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, ink, width);
    job.halign = egui::Align::Center;
    ui.painter().layout_job(job)
}

/// The width of the widest single word in the captions: a tile no narrower than this never
/// breaks a word or lets it run onto the tile beside it.
fn widest_word(ui: &egui::Ui, tiles: &[Tile<'_>]) -> f32 {
    tiles
        .iter()
        .flat_map(|t| t.caption.split_whitespace())
        .map(|word| tile_caption(ui, word, f32::INFINITY).size().x)
        .fold(0.0, f32::max)
}

/// How large the Blocks tab's thumbnails are (its ⋯ menu, and Preferences → Interface).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BlockTiles {
    /// A list: a small thumbnail and the name beside it.
    #[default]
    Small,
    /// A grid of tiles, four or so across.
    Medium,
    /// A grid of larger tiles.
    Large,
}

impl BlockTiles {
    pub(crate) const ALL: [(Self, &'static str); 3] = [
        (Self::Small, "Small"),
        (Self::Medium, "Medium"),
        (Self::Large, "Large"),
    ];

    /// How it is saved with the app's settings.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Small => "s",
            Self::Medium => "m",
            Self::Large => "l",
        }
    }

    /// The one saved as `key`, if there is one.
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .map(|(t, _)| t)
            .find(|t| t.key() == key)
    }
}

/// What a tile shows: `name` for screen readers, the `items` drawn, the `caption` with
/// them, and an `outlined` thumbnail (a library block the drawing has). `ty`: the type a
/// click places, on a button for the block's other types.
pub(crate) struct Tile<'a> {
    pub name: &'a str,
    pub items: &'a [drift_core::BlockItem],
    pub caption: &'a str,
    pub outlined: bool,
    pub ty: Option<&'a str>,
}

/// The height of a row of the list of small thumbnails, and of a tile's type button.
const SMALL_ROW: f32 = 34.0;
const TYPE_BUTTON: f32 = 20.0;

/// `tiles` as the Blocks tab shows them: a list, or a grid. `each` is given every tile's
/// response, and its type button's.
pub(super) fn tile_list(
    ui: &mut egui::Ui,
    tiles: &[Tile<'_>],
    size: BlockTiles,
    mut each: impl FnMut(usize, egui::Response, Option<egui::Response>),
) {
    match size {
        BlockTiles::Small => {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, look) in tiles.iter().enumerate() {
                    let (tile, types) = small_tile(ui, look);
                    each(i, tile, types);
                }
            });
        }
        BlockTiles::Medium => tile_rows(ui, tiles, 62.0, each),
        BlockTiles::Large => tile_rows(ui, tiles, 88.0, each),
    }
}

/// `tiles` in rows, as many across as fit at about `least` points (wider if a word in a
/// caption needs it, up to half as wide again), stretched to fill the row; each row is as
/// tall as its longest caption. `each` is given every tile's response, and its type button's.
pub(super) fn tile_rows(
    ui: &mut egui::Ui,
    tiles: &[Tile<'_>],
    least: f32,
    mut each: impl FnMut(usize, egui::Response, Option<egui::Response>),
) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        let room = ui.available_width();
        let least = widest_word(ui, tiles).ceil().clamp(least, least * 1.5);
        let across = ((room + 6.0) / (least + 6.0)).floor().max(1.0);
        let width = ((room - 6.0 * (across - 1.0)) / across).floor();
        let across = across as usize;
        for (r, row) in tiles.chunks(across).enumerate() {
            let caption_height = row
                .iter()
                .map(|t| tile_caption(ui, t.caption, width).size().y)
                .fold(0.0, f32::max);
            let with_types = row.iter().any(|t| t.ty.is_some());
            ui.horizontal_top(|ui| {
                for (i, look) in row.iter().enumerate() {
                    let (tile, types) = tile(ui, look, width, caption_height, with_types);
                    each(r * across + i, tile, types);
                }
            });
        }
    });
}

/// The part of a tile that is clicked to place it, named for screen readers.
fn tile_response(ui: &egui::Ui, look: &Tile<'_>, id: egui::Id, rect: egui::Rect) -> egui::Response {
    let response = ui.interact(rect, id, egui::Sense::click());
    let name = look.name.to_owned();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name.clone())
    });
    response
}

/// `text` on one line of at most `width`, cut short with "…".
fn one_line(
    ui: &egui::Ui,
    text: &str,
    size: f32,
    color: egui::Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(size);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

/// The button on a tile that says which type a click places, and opens the menu of the
/// others.
fn type_button(
    ui: &egui::Ui,
    look: &Tile<'_>,
    ty: &str,
    id: egui::Id,
    rect: egui::Rect,
) -> egui::Response {
    let response = ui.interact(rect, id, egui::Sense::click());
    let said = format!("Type of {}: {ty}", look.name);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), said.clone())
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let n = theme::neutrals(ui.visuals().dark_mode);
    let (fill, ink) = if response.is_pointer_button_down_on() {
        (n.pressed, n.text)
    } else if response.hovered() {
        (n.hover, n.text)
    } else {
        (egui::Color32::TRANSPARENT, n.secondary)
    };
    ui.painter().rect(
        rect,
        theme::radius::CONTROL,
        fill,
        egui::Stroke::new(1.0, n.border),
        egui::StrokeKind::Inside,
    );
    let text = one_line(
        ui,
        ty,
        theme::size::CAPTION,
        ink,
        rect.width() - TYPE_MARGINS,
    );
    let at = egui::pos2(rect.left() + 7.0, rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, ink);
    let chevron = egui::pos2(rect.right() - 10.0, rect.center().y);
    theme::chevron(ui.painter(), chevron, true, ink);
    response.on_hover_text(format!("{ty}: place another type"))
}

/// What a type button holds beside its text: its margins and the chevron.
const TYPE_MARGINS: f32 = 25.0;

/// A block as a row of the Blocks tab's list: a small thumbnail, its name, and its type at
/// the row's end.
fn small_tile(ui: &mut egui::Ui, look: &Tile<'_>) -> (egui::Response, Option<egui::Response>) {
    let size = egui::vec2(ui.available_width(), SMALL_ROW);
    let (id, rect) = ui.allocate_space(size);
    // (The name keeps at least half of the row.)
    let mut tile_rect = rect;
    let types = look.ty.map(|ty| {
        let ink = ui.visuals().text_color();
        let wide = one_line(ui, ty, theme::size::CAPTION, ink, f32::INFINITY)
            .size()
            .x;
        let wide = (wide + TYPE_MARGINS).ceil().min(rect.width() * 0.45);
        let button = egui::Rect::from_min_max(
            egui::pos2(rect.right() - wide, rect.center().y - TYPE_BUTTON / 2.0),
            egui::pos2(rect.right(), rect.center().y + TYPE_BUTTON / 2.0),
        );
        tile_rect.max.x = button.left() - 4.0;
        type_button(ui, look, ty, id.with("type"), button)
    });
    let response = tile_response(ui, look, id, tile_rect);
    // (Scrolled out of sight: a library folder may have hundreds.)
    if !ui.is_rect_visible(rect) {
        return (response, types);
    }
    let visuals = ui.visuals();
    if response.hovered() {
        let fill = visuals.widgets.hovered.weak_bg_fill;
        ui.painter()
            .rect_filled(tile_rect, theme::radius::CONTROL, fill);
    }
    let thumb = egui::Rect::from_center_size(
        egui::pos2(rect.left() + SMALL_ROW / 2.0, rect.center().y),
        egui::Vec2::splat(SMALL_ROW - 4.0),
    );
    paint_thumbnail(ui, thumb, look, visuals.extreme_bg_color, 3.0);
    let left = thumb.right() + 8.0;
    let ink = visuals.text_color();
    let text = one_line(
        ui,
        look.caption,
        theme::size::LABEL,
        ink,
        tile_rect.right() - left - 2.0,
    );
    let at = egui::pos2(left, rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, ink);
    (response, types)
}

/// A tile's thumbnail in `rect`, on `fill`.
fn paint_thumbnail(
    ui: &egui::Ui,
    rect: egui::Rect,
    look: &Tile<'_>,
    fill: egui::Color32,
    margin: f32,
) {
    let visuals = ui.visuals();
    ui.painter().rect_filled(rect, theme::radius::CONTROL, fill);
    if look.outlined {
        ui.painter().rect_stroke(
            rect,
            theme::radius::CONTROL,
            egui::Stroke::new(1.0, theme::accent(visuals.dark_mode).gamma_multiply(0.8)),
            egui::StrokeKind::Inside,
        );
    }
    paint_block(
        ui.painter(),
        rect.shrink(margin),
        look.items,
        visuals.text_color(),
    );
}

/// A block as a tile of the Blocks tab's grid: its thumbnail over its caption, and its type
/// under that. `caption_height`, and room for a type (`with_types`), are the same for every
/// tile of a row, so the row lines up and no caption reaches the one below.
fn tile(
    ui: &mut egui::Ui,
    look: &Tile<'_>,
    width: f32,
    caption_height: f32,
    with_types: bool,
) -> (egui::Response, Option<egui::Response>) {
    let place = egui::vec2(width, width + 2.0 + caption_height);
    let below = if with_types { TYPE_BUTTON + 4.0 } else { 0.0 };
    let (id, whole) = ui.allocate_space(place + egui::vec2(0.0, below));
    let rect = egui::Rect::from_min_size(whole.min, place);
    let response = tile_response(ui, look, id, rect);
    let types = look.ty.map(|ty| {
        let button = egui::Rect::from_min_size(
            rect.left_bottom() + egui::vec2(0.0, 3.0),
            egui::vec2(width, TYPE_BUTTON),
        );
        type_button(ui, look, ty, id.with("type"), button)
    });
    // (Scrolled out of sight: a library folder may have hundreds.)
    if !ui.is_rect_visible(whole) {
        return (response, types);
    }
    let visuals = ui.visuals();
    let thumb = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(width));
    let fill = if response.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        visuals.extreme_bg_color
    };
    paint_thumbnail(ui, thumb, look, fill, 7.0);
    let galley = tile_caption(ui, look.caption, width);
    // (Centred lines are laid out about their middle.)
    ui.painter().galley(
        egui::pos2(rect.center().x, thumb.bottom() + 2.0),
        galley,
        visuals.weak_text_color(),
    );
    (response, types)
}

/// The types of a tile's block as menu items, the one a click places ticked. Returns the one
/// picked, by its place in `types`.
pub(super) fn type_items(ui: &mut egui::Ui, types: &[&str], current: usize) -> Option<usize> {
    let mut picked = None;
    let mut list = |ui: &mut egui::Ui| {
        for (i, ty) in types.iter().enumerate() {
            if theme::name_item_with(ui, ty, Some(i == current), None).clicked() {
                picked = Some(i);
            }
        }
    };
    if types.len() > 14 {
        theme::scroll(ui, egui::ScrollArea::vertical().max_height(320.0), list);
    } else {
        list(ui);
    }
    picked
}

/// The menu of a tile's type button. Returns the type picked.
pub(super) fn type_menu(
    button: Option<&egui::Response>,
    types: &[&str],
    current: usize,
) -> Option<usize> {
    egui::Popup::menu(button?)
        .show(|ui| type_items(ui, types, current))
        .and_then(|shown| shown.inner)
}

/// Which of a block's `types` its tile shows and a click places: the one last picked there
/// (kept in `picks` under `key`), else the first.
pub(super) fn picked_type<'a, I: Iterator<Item = &'a str>>(
    picks: &std::collections::HashMap<String, String>,
    key: &str,
    types: impl Fn() -> I,
) -> usize {
    picks
        .get(key)
        .and_then(|last| types().position(|t| t == last))
        .unwrap_or(0)
}

/// The key a block of the drawing has in `block_picks` (the library's have their name).
fn drawing_pick(name: &str) -> String {
    format!("drawing/{name}")
}

/// A category of the built-in library as the Blocks tab's picker names it, or all of them.
fn category_label(c: Option<library::Category>) -> &'static str {
    c.map_or("All categories", library::Category::label)
}

impl DriftApp {
    /// Space in the Place block tool stepped to the block's next type: it is said.
    pub(crate) fn placing_type_stepped(&mut self, now: f64) {
        let ed = &self.drawing.editor;
        let Some(block) = ed.place_block.and_then(|b| ed.doc.block(b)) else {
            return;
        };
        let set = ed.place_set;
        let name = block
            .sets
            .get(&set)
            .map_or("No type", |s| s.name.as_str())
            .to_owned();
        let said = format!("{} · {name} (Space: next type)", block.name);
        self.set_status(said, false, now);
    }

    /// Pick a type of a block to place: the Place block tool, with copies that show it.
    /// On a sheet with no view entered it goes on the paper instead, as a symbol: the block as
    /// it is drawn, whatever its type.
    pub(crate) fn start_placing_type(&mut self, block: BlockId, set: u32) {
        if self.drawing.view.sheet_preview {
            if self.drawing.editor.doc.block(block).is_some() {
                self.start_symbol(crate::sheet_symbols::SymbolPick::Block(block));
            }
            return;
        }
        self.drawing.editor.place_block = Some(block);
        self.drawing.editor.place_set = set;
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
        let key = format!("block {}", block.0);
        self.commit_typing("Rename block", Some(&key));
    }

    /// Make a block from a group, saying why not if it can't be.
    pub(crate) fn block_from_group(&mut self, g: drift_core::GroupId, now: f64) {
        if let Err(e) = self.drawing.editor.block_from_group(g) {
            self.set_status(e, true, now);
        }
    }

    /// Make a block of the selection: first pick its base point (Enter keeps the centre).
    pub(crate) fn start_make_block(&mut self, name: &str) {
        if self.model_tool_refused_on_sheet(ToolKind::BasePoint) {
            return;
        }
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
        if self.model_tool_refused_on_sheet(ToolKind::BasePoint) {
            return;
        }
        self.set_tool(ToolKind::BasePoint);
        self.drawing.editor.base_point_pick = Some(drift_edit::blocks::BasePointPick::Block(copy));
        self.status_next = Some(
            "Click the new base point: every copy stays where it is (Enter: the center)".into(),
        );
    }

    /// Delete a block with its copies, in the model and on sheets, asking first if it has any
    /// (#615).
    pub(crate) fn request_delete_block(&mut self, block: BlockId, now: f64) {
        let copies = self
            .drawing
            .editor
            .copy_counts()
            .get(&block)
            .copied()
            .unwrap_or(0);
        let doc = &self.drawing.editor.doc;
        if copies == 0 && doc.block_symbols(block) == 0 && doc.sets_swept(block).is_empty() {
            self.delete_block(block, now);
        } else {
            self.drawing.confirm_delete_block = Some(block);
        }
    }

    /// Delete a block and its copies (one undo step), saying so.
    pub(crate) fn delete_block(&mut self, block: BlockId, now: f64) {
        let name = self
            .drawing
            .editor
            .doc
            .block(block)
            .map(|b| b.name.clone())
            .unwrap_or_default();
        match self.drawing.editor.delete_block(block) {
            Ok(()) => self.set_status(
                format!("Removed the block \u{201c}{name}\u{201d}"),
                false,
                now,
            ),
            Err(e) => self.set_status(e, true, now),
        }
    }

    /// Delete the blocks with no copies, saying how many.
    pub(crate) fn purge_blocks(&mut self, now: f64) {
        let n = self.drawing.editor.purge_unused_blocks();
        let said = match n {
            0 => "Every block in the drawing is in use".to_owned(),
            1 => "Purged 1 unused block".to_owned(),
            n => format!("Purged {n} unused blocks"),
        };
        self.set_status(said, false, now);
    }

    /// The Blocks tab: the search and the library's picker stay put over the blocks, however
    /// many those are.
    pub(crate) fn blocks_panel(&mut self, ui: &mut egui::Ui) {
        let top = ui.cursor().top();
        self.blocks_header(ui);
        let pinned = ui.cursor().top() - top;
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        // Another search or category is read from its first block.
        let shown = (self.block_search.trim().to_owned(), self.library_said());
        let key = egui::Id::new("blocks_panel_shown");
        let before = ui.data_mut(|d| {
            let before = d.get_temp::<(String, String)>(key);
            d.insert_temp(key, shown.clone());
            before
        });
        if before.is_some_and(|b| b != shown) {
            area = area.vertical_scroll_offset(0.0);
        }
        let output = theme::pane_scroll(ui, area, |ui| self.blocks_contents(ui, &shown.0));
        self.panel_scrolled(ui, crate::dock::Panel::Blocks, &output);
        self.panel_holds_more(crate::dock::Panel::Blocks, pinned);
    }

    /// Whether the Blocks tab lists Drift's own library.
    fn built_in_shown(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let shown = self.block_folders.built_in;
        #[cfg(target_arch = "wasm32")]
        let shown = true;
        shown
    }

    /// Whether the Blocks tab shows one of the library folders, or a category of one, and
    /// nothing else (until something is searched for).
    fn one_folder_shown(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let one = self.block_folders.only().is_some();
        #[cfg(target_arch = "wasm32")]
        let one = false;
        one
    }

    /// What the Blocks tab's picker says is shown.
    fn library_said(&self) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(pick) = self.block_folders.only() {
            return pick.label();
        }
        let category = self.library_category.filter(|_| self.built_in_shown());
        category_label(category).to_owned()
    }

    /// The Blocks tab's picker of what is shown: the built-in library's categories, and the
    /// library folders with theirs.
    fn library_picker(&mut self, ui: &mut egui::Ui) {
        let one = self.one_folder_shown();
        let built_in = self.built_in_shown();
        let mut pick = |ui: &mut egui::Ui, c: Option<library::Category>| {
            // (With the built-in library hidden, there is all or a folder.)
            let on = !one && (self.library_category == c || !built_in);
            if ui.selectable_label(on, category_label(c)).clicked() {
                self.library_category = c;
                #[cfg(not(target_arch = "wasm32"))]
                self.block_folders.show_only(None);
            }
        };
        pick(ui, None);
        if built_in {
            for c in library::Category::ALL {
                pick(ui, Some(c));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let picks = self.block_folders.picks();
            if !picks.is_empty() {
                ui.separator();
            }
            for p in picks {
                let on = self.block_folders.only() == Some(&p);
                if ui.selectable_label(on, p.label()).clicked() {
                    self.block_folders.show_only(Some(p));
                }
            }
        }
    }

    /// The pinned top of the Blocks tab: the search, with the tab's options beside it, and
    /// the picker of what is shown.
    fn blocks_header(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{self, Glyph};
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let more = theme::ROW_HEIGHT;
            let width = ui.available_width() - more - ui.spacing().item_spacing.x;
            theme::search_field(ui, &mut self.block_search, "Search blocks", width);
            let button = icons::button(ui, more, false, "Blocks options", |p, r, c| {
                icons::glyph(p, r, Glyph::More, c);
            })
            .on_hover_text("Blocks from files, and the size of the thumbnails");
            egui::Popup::menu(&button).show(|ui| self.blocks_menu(ui));
        });
        #[cfg(not(target_arch = "wasm32"))]
        let folders = !self.block_folders.folders.is_empty();
        #[cfg(target_arch = "wasm32")]
        let folders = false;
        if self.built_in_shown() || folders {
            let searching = !self.block_search.trim().is_empty();
            // (A search is of every category.)
            let said = if searching {
                category_label(None).to_owned()
            } else {
                self.library_said()
            };
            ui.add_enabled_ui(!searching, |ui| {
                egui::ComboBox::from_id_salt("library_category")
                    .icon(crate::theme::combo_icon)
                    .selected_text(said)
                    .width(ui.available_width())
                    .truncate()
                    // (Every category and a few folders without scrolling.)
                    .height(420.0)
                    .show_ui(ui, |ui| self.library_picker(ui))
                    .response
                    .on_hover_text("What the library shows")
                    .on_disabled_hover_text("A search looks in every category");
            });
        }
        ui.add_space(2.0);
    }

    /// The Blocks tab's ⋯ menu: the ways to blocks that are neither the drawing's nor built
    /// in, and how the tab shows them.
    fn blocks_menu(&mut self, ui: &mut egui::Ui) {
        if ui
            .button("Insert from file…")
            .on_hover_text(
                "Place a Drift, DWG or DXF drawing as a block, or a block it holds; a 3D \
                 model (OBJ, STL, or faces in a DWG or DXF) as its plan, front or side",
            )
            .clicked()
        {
            self.pick_file(crate::app::document::Picking::Block);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if ui
            .button("Library folders…")
            .on_hover_text("Folders of your own blocks, listed here")
            .clicked()
        {
            self.show_preferences(ui.ctx(), crate::app::start_ui::PrefsPage::Blocks);
        }
        let search = self.block_search.trim();
        if self.built_in_shown() && !(search.is_empty() && self.one_folder_shown()) {
            let entries = self.library_shown(search);
            // (The types of a parametric family share one block.)
            let missing = entries
                .iter()
                .filter(|e| self.drawing.editor.doc.block_named(&e.block.name).is_none())
                .map(|e| e.block.name.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            let add_all = ui
                .add_enabled(missing > 0, egui::Button::new("Add all"))
                .on_hover_text(format!(
                    "Add the {missing} library blocks shown that the drawing doesn't have yet, \
                     every size, without placing them"
                ))
                .on_disabled_hover_text("The drawing has every library block shown")
                .clicked();
            if add_all {
                let n = self.drawing.editor.add_library_blocks(entries);
                let now = ui.input(|i| i.time);
                self.set_status(
                    format!("Added {n} block{}", if n == 1 { "" } else { "s" }),
                    false,
                    now,
                );
            }
        }
        if ui
            .button("Categories…")
            .on_hover_text("What the drawing's blocks are, and how high")
            .clicked()
        {
            self.open_categories();
        }
        ui.separator();
        ui.label(egui::RichText::new("Thumbnails").small().weak());
        for (size, label) in BlockTiles::ALL {
            if theme::menu_check(ui, self.block_tiles == size, label, "").clicked() {
                self.block_tiles = size;
            }
        }
    }

    fn blocks_contents(&mut self, ui: &mut egui::Ui, search: &str) {
        let now = ui.input(|i| i.time);
        let blocks = self.drawing.editor.doc.blocks().count();
        let picked = !self.drawing.editor.selection.is_empty();
        if picked {
            theme::section(ui, "New block");
            ui.horizontal(|ui| {
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut self.new_block_name)
                        .hint_text(format!("Block {}", blocks + 1))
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
        let found = !search.is_empty() && self.drawing_blocks_section(ui, search, now);
        if self.built_in_shown() && !(search.is_empty() && self.one_folder_shown()) {
            // (Straight under its picker it needs no heading.)
            if picked || found {
                theme::section(ui, "Library");
            }
            self.library_section(ui, search);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.block_folders_sections(ui, search, now);
    }

    /// The drawing's own blocks that match a search (#615), as tiles: click one to place
    /// copies, right-click for its types, its copies and deleting it. With no search the
    /// list stays hidden; blocks with no copies are found here, and purged from Modify.
    /// Returns whether there are any.
    fn drawing_blocks_section(&mut self, ui: &mut egui::Ui, search: &str, now: f64) -> bool {
        let needle = search.to_lowercase();
        let ed = &self.drawing.editor;
        let counts = ed.copy_counts();
        let found: Vec<(BlockId, drift_core::Block, usize)> = ed
            .doc
            .blocks()
            .filter(|(_, b)| {
                b.name.to_lowercase().contains(&needle)
                    || b.types()
                        .iter()
                        .any(|(_, t)| t.name.to_lowercase().contains(&needle))
            })
            .map(|(id, b)| (id, b.clone(), counts.get(&id).copied().unwrap_or(0)))
            .collect();
        if found.is_empty() {
            return false;
        }
        theme::section(ui, "This drawing");
        let mut place = None;
        let mut edit_types = None;
        let mut select = None;
        let mut save = None;
        let mut mark = None;
        let mut replace = None;
        let mut delete = None;
        // Each block's types, and the one a click places: the last picked on its tile, else
        // its first.
        let types: Vec<(Vec<(u32, &str)>, usize)> = found
            .iter()
            .map(|(_, b, _)| {
                let types: Vec<(u32, &str)> = b
                    .types()
                    .into_iter()
                    .map(|(set, t)| (set, t.name.as_str()))
                    .collect();
                let current = picked_type(&self.block_picks, &drawing_pick(&b.name), || {
                    types.iter().map(|t| t.1)
                });
                (types, current)
            })
            .collect();
        let tiles: Vec<Tile<'_>> = found
            .iter()
            .zip(&types)
            .map(|((_, b, _), (types, current))| Tile {
                name: &b.name,
                items: types
                    .get(*current)
                    .map_or(&b.items[..], |(set, _)| b.drawn(*set).0),
                caption: &b.name,
                outlined: false,
                ty: (types.len() > 1).then(|| types[*current].1),
            })
            .collect();
        let mut remember = None;
        tile_list(ui, &tiles, self.block_tiles, |i, response, button| {
            let ((id, b, copies), (types, current)) = (&found[i], &types[i]);
            let mut copies_said = match copies {
                0 => "No copies in the drawing".to_owned(),
                1 => "1 copy in the drawing".to_owned(),
                n => format!("{n} copies in the drawing"),
            };
            let symbols = self.drawing.editor.doc.block_symbols(*id);
            match symbols {
                0 => {}
                1 => copies_said.push_str(", 1 symbol on a sheet"),
                n => copies_said.push_str(&format!(", {n} symbols on sheets")),
            }
            let click = if self.drawing.view.sheet_preview {
                "Click to place it on the sheet"
            } else {
                "Click to place copies"
            };
            let shown = types
                .get(*current)
                .map_or(drift_core::blocks::AS_DRAWN, |t| t.0);
            let names: Vec<&str> = types.iter().map(|t| t.1).collect();
            let mut picked = type_menu(button.as_ref(), &names, *current);
            let response = response.on_hover_text(format!(
                "{}\n{copies_said}\n{click}; right-click for more",
                b.name
            ));
            if response.clicked() {
                place = Some((*id, shown));
            }
            response.context_menu(|ui| {
                if ui.button("Place").clicked() {
                    place = Some((*id, shown));
                }
                if !types.is_empty() {
                    ui.menu_button("Place type", |ui| {
                        picked = picked.or(type_items(ui, &names, *current));
                    });
                }
                if b.is_parametric() && ui.button("Edit types…").clicked() {
                    edit_types = Some(*id);
                }
                if *copies > 0 && ui.button("Select all copies").clicked() {
                    select = Some(*id);
                }
                ui.menu_button("Category", |ui| self.category_items(ui, &[*id]));
                let mut profile = b.profile;
                if crate::theme::checkbox(ui, &mut profile, "Blender profile")
                    .on_hover_text(PROFILE_HINT)
                    .changed()
                {
                    mark = Some((*id, profile));
                    ui.close();
                }
                if ui.button("Save block as…").clicked() {
                    save = Some((*id, shown));
                }
                if ui.button("Replace from file…").clicked() {
                    replace = Some(*id);
                }
                ui.separator();
                let what = if *copies == 0 && symbols > 0 {
                    "Delete block…"
                } else if *copies == 0 {
                    "Delete block"
                } else {
                    "Delete block and copies…"
                };
                if ui.button(what).clicked() {
                    delete = Some(*id);
                }
            });
            if let Some(i) = picked {
                place = Some((*id, types[i].0));
                remember = Some((drawing_pick(&b.name), types[i].1.to_owned()));
            }
        });
        self.block_picks.extend(remember);
        if let Some((id, set)) = place {
            self.start_placing_type(id, set);
        }
        if let Some(id) = edit_types {
            self.drawing.type_picker = None;
            self.open_types_table(id, None);
        }
        if let Some(id) = select {
            self.drawing.editor.select_copies(id);
        }
        if let Some((id, set)) = save {
            self.start_save_block(id, set);
        }
        if let Some((id, profile)) = mark {
            self.drawing.editor.set_block_profile(id, profile);
        }
        if let Some(id) = replace {
            self.start_replace_block(id);
        }
        if let Some(id) = delete {
            self.request_delete_block(id, now);
        }
        true
    }

    /// The library's entries the Blocks tab lists: a category's, in the sizes of the
    /// drawing's units, or what a `search` finds anywhere.
    fn library_shown(&self, search: &str) -> Vec<&'static library::Entry> {
        let metric = self.drawing.editor.doc.units().length.is_metric();
        library::all()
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
            .collect()
    }

    /// The library: a category's blocks (or those a search finds in any), a tile for each,
    /// whatever sizes it comes in. Clicking one adds the size it shows to the drawing, once,
    /// and starts placing it; its type button has the other sizes.
    fn library_section(&mut self, ui: &mut egui::Ui, search: &str) {
        let entries = self.library_shown(search);
        if entries.is_empty() {
            ui.label(egui::RichText::new("Nothing in the library matches.").weak());
            return;
        }
        let blocks = library::by_shape(&entries);
        let mut said = match blocks.len() {
            1 => "1 block".to_owned(),
            n => format!("{n} blocks"),
        };
        if entries.len() > blocks.len() {
            said = format!("{said} · {} sizes", entries.len());
        }
        if !search.is_empty() {
            said.push_str(" found");
        }
        theme::hint(ui, &said);
        let several = entries.iter().any(|e| e.category != entries[0].category);
        let mut chosen = None;
        for category in blocks.chunk_by(|a, b| a[0].category == b[0].category) {
            if several {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(category[0][0].category.label())
                        .size(theme::size::CAPTION)
                        .family(theme::bold())
                        .color(ui.visuals().weak_text_color()),
                );
            }
            // The size each shows: the last picked on its tile, else its first.
            let current: Vec<usize> = category
                .iter()
                .map(|sizes| {
                    picked_type(&self.block_picks, sizes[0].shape(), || {
                        sizes.iter().map(|e| e.size())
                    })
                })
                .collect();
            let tiles: Vec<Tile<'_>> = category
                .iter()
                .zip(&current)
                .map(|(sizes, current)| {
                    let shown = sizes[*current];
                    let several = sizes.len() > 1;
                    let name = if several { shown.shape() } else { &shown.name };
                    let doc = &self.drawing.editor.doc;
                    Tile {
                        name,
                        items: shown.drawn().0,
                        caption: name,
                        outlined: sizes
                            .iter()
                            .any(|e| doc.block_named(&e.block.name).is_some()),
                        ty: several.then_some(shown.size()),
                    }
                })
                .collect();
            tile_list(ui, &tiles, self.block_tiles, |i, response, button| {
                let (sizes, current) = (&category[i], current[i]);
                let shown = sizes[current];
                let types: Vec<&str> = sizes.iter().map(|e| e.size()).collect();
                let mut picked = type_menu(button.as_ref(), &types, current);
                let mut hover = shown.name.clone();
                if shown.block.is_parametric() {
                    hover.push_str("\nA copy takes any other size in the Inspector");
                }
                hover.push_str(
                    if self
                        .drawing
                        .editor
                        .doc
                        .block_named(&shown.block.name)
                        .is_some()
                    {
                        "\nIn the drawing: click to place copies"
                    } else {
                        "\nClick to add it and place copies"
                    },
                );
                let response = response.on_hover_text(hover);
                if response.clicked() {
                    chosen = Some((shown, false));
                }
                if sizes.len() > 1 {
                    response.context_menu(|ui| {
                        if ui.button("Place").clicked() {
                            chosen = Some((shown, false));
                        }
                        ui.menu_button("Place type", |ui| {
                            picked = picked.or(type_items(ui, &types, current));
                        });
                    });
                }
                if let Some(i) = picked {
                    chosen = Some((sizes[i], true));
                }
            });
        }
        if let Some((e, picked)) = chosen {
            if picked {
                self.block_picks
                    .insert(e.shape().to_owned(), e.size().to_owned());
            }
            let (id, set) = self.drawing.editor.library_type(e);
            self.start_placing_type(id, set);
        }
    }

    /// The Inspector's Size row, for copies of a library block whose sizes are blocks of
    /// their own (a door, a window): another size takes its place, where it is. (The sizes
    /// of a parametric block are its types, on the Type row.)
    fn library_size_row(&mut self, ui: &mut egui::Ui, block: BlockId) {
        let Some(name) = self
            .drawing
            .editor
            .doc
            .block(block)
            .filter(|b| !b.is_parametric())
            .map(|b| b.name.clone())
        else {
            return;
        };
        let sizes = library::sizes_of(&name);
        let Some(now) = sizes.iter().find(|e| e.name == name) else {
            return;
        };
        let mut chosen = None;
        theme::row(ui, "Size", |ui| {
            egui::ComboBox::from_id_salt("instance_size")
                .icon(crate::theme::combo_icon)
                .selected_text(&now.type_name)
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| {
                    for e in &sizes {
                        let here = e.name == name;
                        if ui.selectable_label(here, &e.type_name).clicked() && !here {
                            chosen = Some(*e);
                        }
                    }
                })
                .response
                .on_hover_text(format!(
                    "The library's other sizes of {}: the one picked takes this one's place",
                    now.family
                ));
        });
        if let Some(e) = chosen {
            self.drawing.editor.replace_with_library(e);
        }
    }

    /// The inspector for picked copies of blocks. Returns true if any are picked.
    pub(crate) fn instance_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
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
        let one_block = picked.iter().all(|(_, i)| i.block == first.block);
        let follows = doc
            .block(first.block)
            .and_then(|b| b.link.clone())
            .filter(|_| one_block);
        let linked = follows.is_some();
        let heading = if picked.len() == 1 {
            name.clone()
        } else {
            format!("{} copies", picked.len())
        };
        sk.head(self, ui, Some(ToolKind::Block), &heading, "Block copy");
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
        if theme::fold_header(ui, "inspector_block_copy", "Block copy", true) {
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
            if one_block && !linked {
                self.library_size_row(ui, first.block);
            }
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
                    .on_hover_text(
                        "A block is a thing you reuse: pick another to put in its place",
                    );
            });
            if let Some(b) = replace {
                self.drawing.editor.replace_block(b);
            }
            self.copies_category_row(ui);
            // A block that follows a file is changed there: what it follows, and how they
            // stand.
            if let Some(link) = &follows {
                let state = self.drawing.links.state(first.block, link);
                let dark = ui.visuals().dark_mode;
                let mut open = false;
                theme::row(ui, "Follows", |ui| {
                    use crate::app::linked_files::LinkState;
                    let color = match state {
                        LinkState::UpToDate => theme::ok_color(dark),
                        LinkState::Changed => theme::amber(dark),
                        LinkState::Missing => theme::error_color(dark),
                        _ => ui.visuals().weak_text_color(),
                    };
                    theme::pill(ui, state.label(), color);
                    open = ui
                        .add(egui::Button::new(link.file_name()).truncate())
                        .on_hover_text(format!(
                            "{}\nThe block is drawn from this file, and again when it is \
                             saved again. Click for Linked files\u{2026}: update, relink, \
                             open or unlink",
                            link.path
                        ))
                        .clicked();
                });
                if open {
                    let ctx = ui.ctx().clone();
                    self.run_command(&ctx, crate::commands::Command::LinkedFiles);
                }
            }
            ui.horizontal_wrapped(|ui| {
                if picked.len() == 1
                    && !linked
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
                    .on_hover_text(
                        "Turn the copy into a group named after the block, with its fills",
                    )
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
            // (The block's own, as its name is.)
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
        }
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
        let mut edited = first;
        if picked.len() == 1 && theme::fold_header(ui, "inspector_placement", "Placement", true) {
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
            let turned = theme::angle_row(ui, |ui, _| {
                crate::theme::drag(
                    ui,
                    egui::DragValue::new(&mut edited.angle)
                        .speed(1.0)
                        .max_decimals(4)
                        .suffix("°"),
                );
            });
            if let Some(by) = turned {
                edited.angle = (edited.angle + by).rem_euclid(360.0);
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
        sk.foot(Foot {
            array: true,
            actions: Some(Self::instance_actions),
            ..Foot::default()
        });
        true
    }

    /// A block copy's own actions, at its Inspector's foot: its base point, its other
    /// copies, saving and replacing the block, and deleting it with every copy.
    fn instance_actions(&mut self, ui: &mut egui::Ui) {
        let picked: Vec<(InstanceId, drift_core::Instance)> =
            self.drawing.editor.picked_instances();
        let Some(&(first_id, first)) = picked.first() else {
            return;
        };
        let one_block = picked.iter().all(|(_, i)| i.block == first.block);
        // (A block that follows a file is changed there.)
        let doc = &self.drawing.editor.doc;
        let linked = one_block && doc.block(first.block).is_some_and(|b| b.link.is_some());
        let copies = self
            .drawing
            .editor
            .copy_counts()
            .get(&first.block)
            .copied()
            .unwrap_or(0);
        let now = ui.input(|i| i.time);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if picked.len() == 1
                && !linked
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
            if ui
                .button("Save block as…")
                .on_hover_text("Save the block to a file, to use in other drawings")
                .clicked()
            {
                self.start_save_block(first.block, first.set);
            }
            if one_block
                && !linked
                && ui
                    .button("Replace from file…")
                    .on_hover_text(
                        "Put a newer version of the block, from a file, in its place: every \
                         copy follows, where it is",
                    )
                    .clicked()
            {
                self.start_replace_block(first.block);
            }
        });
        ui.add_space(12.0);
        let mut delete_block = false;
        ui.horizontal_wrapped(|ui| {
            // (Delete, for what is picked, is the bar's bin and the Delete key.)
            delete_block = theme::danger_button(ui, "Delete block…")
                .on_hover_text(format!(
                    "Delete the block and {}",
                    if copies == 1 {
                        "its copy".to_owned()
                    } else {
                        format!("all {copies} of its copies")
                    }
                ))
                .clicked();
        });
        if delete_block {
            self.request_delete_block(first.block, now);
        }
    }

    /// The values of the picked copies of a parametric block (#607): each of the block's
    /// variables, with what these copies have for it. Typing another gives the copies a
    /// value of their own (Enter); typing the block's goes back to it.
    /// Set a copy value from a drag of its field: the whole drag is one undo step.
    fn scrub_copy_value(&mut self, variable: drift_core::VariableId, text: &str) {
        let ed = &mut self.drawing.editor;
        let before = ed.history.undo_depth();
        let label = ed.history.undo_label().map(str::to_owned);
        if ed.set_copy_value(variable, text).is_err() {
            return;
        }
        // (Each step of the drag after its first joins the step before it.)
        let joins = self.drawing.scrubbing == Some(variable)
            && ed.history.undo_depth() == before + 1
            && ed.history.undo_label().map(str::to_owned) == label;
        if joins && let Some(tx) = ed.history.take_last() {
            ed.history.merge_into_last(tx);
        }
        self.drawing.scrubbing = Some(variable);
    }

    /// Whether the picked dining tables have a chair at each end, to tick: named as the ends
    /// are on the canvas.
    fn end_chairs_row(&mut self, ui: &mut egui::Ui) {
        let Some(chairs) = self.drawing.editor.end_chairs() else {
            return;
        };
        let mut set = None;
        theme::row(ui, "End chairs", |ui| {
            for (k, end) in chairs.ends.iter().enumerate() {
                let mut on = end.on;
                let changed = ui
                    .add_enabled(
                        !chairs.edited,
                        crate::theme::Checkbox::new(&mut on, end.side.label())
                            .indeterminate(end.mixed),
                    )
                    .on_hover_text("A chair at this end of the table")
                    .on_disabled_hover_text(
                        "This table's block has been edited: draw its end chairs in the block",
                    )
                    .changed();
                if changed {
                    // (Some with, some without: ticking gives them all one.)
                    set = Some((k, on || end.mixed));
                }
            }
        });
        if let Some((k, on)) = set
            && let Err(e) = self.drawing.editor.set_end_chair(k, on)
        {
            let now = ui.input(|i| i.time);
            self.set_status(format!("Can't change the end chairs: {e}"), true, now);
        }
    }

    /// When a block made of the picked curves and fills shows them (#820): always, or by
    /// one of the drawing's yes/no values (the block's own, while it is edited). Shown while
    /// a block is edited, and wherever the drawing has a yes/no value to show them by.
    pub(crate) fn shown_when_section(&mut self, ui: &mut egui::Ui) {
        use drift_core::ShownWhen;
        let d = &mut self.drawing;
        let values = d.editor.yes_no_variables();
        let editing = d.editor.block_edit.is_some();
        if !editing && values.is_empty() {
            return;
        }
        let Some(picked) = d.pick_memo.shown_when(&d.editor) else {
            return;
        };
        let said = |when: Option<ShownWhen>| match when {
            None => "Always".to_owned(),
            Some(s) => {
                let name = values
                    .iter()
                    .find(|(v, _)| *v == s.variable)
                    .map_or("", |(_, n)| n.as_str());
                if s.is {
                    format!("When {name}")
                } else {
                    format!("When not {name}")
                }
            }
        };
        theme::section(ui, "Shown in copies");
        let mut choice: Option<Option<ShownWhen>> = None;
        theme::row(ui, "Shown", |ui| {
            let now = if picked.mixed {
                "Varies".to_owned()
            } else {
                said(picked.when)
            };
            egui::ComboBox::from_id_salt("shown_when")
                .icon(crate::theme::combo_icon)
                .selected_text(now)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    let current = (!picked.mixed).then_some(picked.when);
                    let mut options = vec![None];
                    for (variable, _) in &values {
                        for is in [true, false] {
                            options.push(Some(ShownWhen {
                                variable: *variable,
                                is,
                            }));
                        }
                    }
                    for option in options {
                        if ui
                            .selectable_label(current == Some(option), said(option))
                            .clicked()
                        {
                            choice = Some(option);
                        }
                    }
                })
                .response
                .on_hover_text(
                    "Which copies of a block made of this show it: all of them, or those \
                     where a yes/no value of the block is ticked (or isn't). It does nothing \
                     until this is in a block",
                );
        });
        // A new yes/no value, named here: the picked show by it.
        let kept = egui::Id::new("shown_when_new_value");
        let mut name = ui.data(|d| d.get_temp::<String>(kept)).unwrap_or_default();
        let mut add = false;
        theme::row(ui, "New value", |ui| {
            let button = 44.0;
            let field = crate::theme::field(
                ui,
                egui::TextEdit::singleline(&mut name)
                    .desired_width(ui.available_width() - button - ui.spacing().item_spacing.x)
                    .hint_text("Knob"),
            )
            .on_hover_text(
                "Name a new yes/no value and press Enter: this is shown in the copies where \
                 it is ticked",
            );
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let clicked = ui
                .add_enabled(!name.trim().is_empty(), egui::Button::new("Add"))
                .clicked();
            add = (entered || clicked) && !name.trim().is_empty();
        });
        ui.data_mut(|d| d.insert_temp(kept, name.clone()));
        let now = ui.input(|i| i.time);
        if add {
            match self.drawing.editor.show_picked_by_new(&name, true) {
                Ok(_) => ui.data_mut(|d| d.remove::<String>(kept)),
                Err(e) => self.set_status(format!("Can't add {}: {e}", name.trim()), true, now),
            }
        } else if let Some(when) = choice
            && let Err(e) = self.drawing.editor.set_picked_shown_when(when)
        {
            self.set_status(format!("Can't change when it is shown: {e}"), true, now);
        }
    }

    fn copy_values_section(&mut self, ui: &mut egui::Ui) {
        /// What a value's limits allow, to add to its field's hover ("" for none).
        fn limits_said(l: &drift_core::ValueLimits, say: impl Fn(f64) -> String) -> String {
            let range = match (l.min, l.max) {
                (Some(a), Some(b)) => format!("from {} to {}", say(a), say(b)),
                (Some(a), None) => format!("at least {}", say(a)),
                (None, Some(b)) => format!("at most {}", say(b)),
                (None, None) => String::new(),
            };
            let step = l.step.map(|s| format!("in steps of {}", say(s)));
            match (range.is_empty(), step) {
                (true, None) => String::new(),
                (true, Some(s)) => format!(". The block takes it {s}"),
                (false, None) => format!(". The block takes it {range}"),
                (false, Some(s)) => format!(". The block takes it {range}, {s}"),
            }
        }
        let values = self.drawing.editor.copy_values();
        if values.is_empty() {
            // (Tables that differ in their end chairs are copies of different blocks.)
            if self.drawing.editor.end_chairs().is_some()
                && theme::fold_header(ui, "inspector_values", "Values", true)
            {
                self.end_chairs_row(ui);
            }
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
        if !theme::fold_header(ui, "inspector_values", &heading, true) {
            return;
        }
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
        let mut scrub = None;
        // A plain length is a number field: dragged, it steps an inch (10 mm in a metric
        // drawing), or the block's own step for it, for every 6 points, and keeps within its
        // least and most; clicked, it is typed in. (Other values, and lengths given by a
        // formula, are typed.)
        let units = self.drawing.editor.doc.units();
        let (unit_step, unit) = if self.imperial() {
            (25.4, "in")
        } else {
            (10.0, "mm")
        };
        let in_unit = move |mm: f64| {
            let shown = mm / if unit == "in" { 25.4 } else { 1.0 };
            format!("{} {unit}", (shown * 1e6).round() / 1e6)
        };
        let parse = move |text: &str| {
            let none = |_: &str| None;
            drift_core::expr::evaluate_input(text, drift_core::Kind::Length, units.length, &none)
                .ok()
                .map(|r| r.value)
                .filter(|v| v.is_finite())
        };
        for v in &values {
            // A yes/no value is a box to tick (#820).
            if v.kind == drift_core::Kind::YesNo {
                theme::row(ui, &v.name, |ui| {
                    let was = v.value.is_some_and(drift_core::units::is_yes);
                    let mut on = was;
                    let tick = ui
                        .add(crate::theme::Checkbox::new(&mut on, "").indeterminate(v.mixed))
                        .on_hover_text(if v.own {
                            "This copy's own choice. Tick it as its type has it (the block, \
                             with no type) to follow that again"
                        } else {
                            "The block's choice: what it shows or hides in this copy. Tick or \
                             untick it to give this copy its own"
                        });
                    let name = v.name.clone();
                    tick.widget_info(move || {
                        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, was, &name)
                    });
                    if tick.changed() {
                        // (Some ticked, some not: a click ticks them all.)
                        let yes = on || v.mixed;
                        let text = if yes { "yes" } else { "no" };
                        set = Some((v.variable, text.to_owned(), v.name.clone()));
                    }
                    if v.own
                        && ui
                            .small_button("Reset")
                            .on_hover_text("The copy's own choice: back to its type's")
                            .clicked()
                    {
                        revert = Some((v.variable, v.name.clone()));
                    }
                });
                continue;
            }
            let limits = v.limits;
            let step = limits.step.unwrap_or(unit_step);
            let snap = move |mm: f64| {
                let stepped = if limits.step.is_some() {
                    mm
                } else {
                    (mm / step).round() * step
                };
                limits.clamp(stepped)
            };
            let kept = egui::Id::new(("copy_value_typed", v.variable.0));
            let mut typed = ui.data(|d| d.get_temp::<String>(kept)).unwrap_or_else(|| {
                if v.mixed {
                    String::new()
                } else {
                    v.expr.clone()
                }
            });
            let number = match v.value {
                Some(value)
                    if v.kind == drift_core::Kind::Length
                        && !v.mixed
                        && parse(&v.expr).is_some() =>
                {
                    Some(value)
                }
                _ => None,
            };
            let mut started = false;
            theme::row(ui, &v.name, |ui| {
                let hover = if v.own {
                    "This copy's own value. Reset, or type its type's value (the block's, \
                     with no type), to follow that again"
                } else {
                    "The block's value. Type another and press Enter to give this copy its own"
                };
                let field = if let Some(value) = number {
                    // The drag's unrounded value, kept while it lasts.
                    let raw_id = egui::Id::new(("copy_value_drag", v.variable.0));
                    let dragging = ui.data(|d| d.get_temp::<f64>(raw_id));
                    let mut raw = dragging.unwrap_or(value);
                    let field = crate::theme::drag(
                        ui,
                        egui::DragValue::new(&mut raw)
                            .speed(step / 6.0)
                            .custom_formatter(move |x, _| {
                                units.format_length(if dragging.is_some() { snap(x) } else { x })
                            })
                            .custom_parser(parse),
                    )
                    .on_hover_text(format!(
                        "{hover}. Drag it to step by {}{}",
                        if limits.step.is_some() {
                            units.format_length(step)
                        } else {
                            format!("1 {unit}")
                        },
                        limits_said(&limits, |x| units.format_length(x))
                    ));
                    if field.drag_started() {
                        started = true;
                    }
                    if field.dragged() {
                        ui.data_mut(|d| d.insert_temp(raw_id, raw));
                        if (snap(raw) - value).abs() > 1e-9 {
                            scrub = Some((v.variable, in_unit(snap(raw))));
                        }
                    } else {
                        ui.data_mut(|d| d.remove::<f64>(raw_id));
                        if field.changed() && (raw - value).abs() > 1e-9 {
                            set = Some((v.variable, in_unit(raw), v.name.clone()));
                        }
                    }
                    field
                } else {
                    let field = crate::theme::field(
                        ui,
                        egui::TextEdit::singleline(&mut typed)
                            .desired_width(ui.available_width())
                            .hint_text(if v.mixed { "Varies" } else { "" }),
                    )
                    .on_hover_text(format!(
                        "{hover}{}",
                        limits_said(&limits, |x| units.format(v.kind, x))
                    ));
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
                    field
                };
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
            if started {
                self.drawing.scrubbing = None;
            }
        }
        self.end_chairs_row(ui);
        if let Some((variable, text)) = scrub {
            self.scrub_copy_value(variable, &text);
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
