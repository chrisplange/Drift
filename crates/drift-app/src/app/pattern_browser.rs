//! The pattern browser: the library a section at a time, as a grid of swatches big enough
//! to tell a herringbone from a chevron, with a search across all of it, the patterns picked
//! lately and the ones starred. It opens from a hatch's Pattern button.

use drift_core::Hatch;
use drift_draft::{Pattern, SizedFinish, SizedKind};
use drift_edit::fills::PatternLibrary;

use super::fill_ui::paint_swatch;
use crate::*;

const RECENT: &str = "Recent";
const FAVORITES: &str = "Favorites";
/// The section of the patterns a drawing brought with it (they are in none of the library's).
pub(crate) const OWN: &str = "In this drawing";
const MADE_TO_SIZE: &str = "Made to size";
const KEY_RECENT: &str = "pattern_recent";
const KEY_FAVORITES: &str = "pattern_favorites";
/// How many patterns Recent keeps.
const RECENT_KEPT: usize = 12;
/// A swatch with its name under it.
const TILE: egui::Vec2 = egui::vec2(112.0, 98.0);
const PICTURE_HEIGHT: f32 = 58.0;
/// The list of sections, and the grid beside it (four swatches across).
const RAIL: f32 = 132.0;
const GRID: f32 = 4.0 * 112.0 + 3.0 * 4.0 + 4.0 + theme::SCROLL_GUTTER;

fn names(ui: &egui::Ui, key: &str) -> Vec<String> {
    ui.data_mut(|d| d.get_persisted::<Vec<String>>(egui::Id::new(key)))
        .unwrap_or_default()
}

fn set_names(ui: &egui::Ui, key: &str, names: Vec<String>) {
    ui.data_mut(|d| d.insert_persisted(egui::Id::new(key), names));
}

/// The patterns picked lately, the last one first.
pub(crate) fn recent(ui: &egui::Ui) -> Vec<String> {
    names(ui, KEY_RECENT)
}

/// Note that a pattern was picked.
pub(crate) fn remember(ui: &egui::Ui, name: &str) {
    let mut recent = recent(ui);
    recent.retain(|n| !n.eq_ignore_ascii_case(name));
    recent.insert(0, name.to_owned());
    recent.truncate(RECENT_KEPT);
    set_names(ui, KEY_RECENT, recent);
}

/// What a pattern is called in a list: what it is ("Tile 3 × 6 in, running bond"), its code
/// only if that is all it has.
pub(crate) fn title(p: &Pattern) -> String {
    if p.description.is_empty() {
        p.name.clone()
    } else {
        p.description.clone()
    }
}

/// What a section is called (the drawing's own patterns are in none).
pub(crate) fn section_name(section: &str) -> &str {
    if section.is_empty() { OWN } else { section }
}

/// A hatch's pattern, as a button that opens the browser.
pub(crate) fn pattern_button(
    ui: &mut egui::Ui,
    h: &mut Hatch,
    patterns: &PatternLibrary,
    width: f32,
) -> egui::Response {
    let current = patterns.get(&h.pattern);
    let text = current.map_or_else(|| h.pattern.clone(), title);
    let button = ui
        .add_sized(
            [width, ui.spacing().interact_size.y],
            egui::Button::new(text).truncate(),
        )
        .on_hover_text(format!("{}: browse the pattern library", h.pattern));
    let opened = button.clicked();
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            if let Some(p) = browser(ui, &h.pattern, patterns, opened) {
                remember(ui, &p.name);
                h.pattern = p.name.clone();
                h.model = p.model;
                ui.close();
            }
        });
    button
}

/// Where the browser opened from the canvas menu is, and whether it has just opened.
const KEY_FLOATING: &str = "pattern_browser_floating";

/// Open the browser on its own at a place (from the canvas menu's Browse patterns…).
pub(crate) fn open_floating(ctx: &egui::Context, at: egui::Pos2) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(KEY_FLOATING), (at, true)));
}

/// The browser on its own, while it is open. Returns the pattern picked. It closes on a
/// pick, a click outside it, Escape, or when there is nothing for a pattern to go to.
pub(crate) fn floating<'a>(
    ctx: &egui::Context,
    current: &str,
    patterns: &'a PatternLibrary,
    wanted: bool,
) -> Option<&'a Pattern> {
    let id = egui::Id::new(KEY_FLOATING);
    let (at, opened) = ctx.data(|d| d.get_temp::<(egui::Pos2, bool)>(id))?;
    let mut open = true;
    let mut picked = None;
    egui::Popup::new(
        id,
        ctx.clone(),
        at,
        egui::LayerId::new(egui::Order::Foreground, id),
    )
    .kind(egui::PopupKind::Menu)
    .open_bool(&mut open)
    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
    .show(|ui| {
        picked = browser(ui, current, patterns, opened);
        if let Some(p) = picked {
            remember(ui, &p.name);
        }
    });
    // (The click that opened it is outside it: that one doesn't close it.)
    let closed = !wanted
        || picked.is_some()
        || (!open && !opened)
        || ctx.input(|i| i.key_pressed(egui::Key::Escape));
    ctx.data_mut(|d| {
        if closed {
            d.remove::<(egui::Pos2, bool)>(id);
        } else {
            d.insert_temp(id, (at, false));
        }
    });
    picked
}

/// The sections in the order the browser lists them: the drawing's own patterns, then what
/// is drawn with most (finishes, materials), then the standards and the rest.
const ORDER: [&str; 7] = [
    OWN,
    "Finishes",
    "Materials",
    "ANSI",
    "ISO",
    "Site",
    "Decorative",
];

/// One scale for a run of swatches shown side by side (points to a millimetre), so a
/// 3 × 6 tile looks smaller than a 12 × 24 one: about five rows of the middle pattern of the
/// run, but never so small that the finest one's lines run together.
fn common_scale(run: &[&Pattern]) -> Option<f64> {
    const FINEST: f64 = 3.0;
    let mut spacings: Vec<f64> = run
        .iter()
        .map(|p| p.min_spacing())
        .filter(|s| s.is_finite() && *s > 0.0)
        .collect();
    spacings.sort_by(f64::total_cmp);
    let (finest, middle) = (*spacings.first()?, spacings[spacings.len() / 2]);
    Some((f64::from(PICTURE_HEIGHT) / 5.0 / middle).max(FINEST / finest))
}

/// The browser itself. Returns the pattern picked.
fn browser<'a>(
    ui: &mut egui::Ui,
    current: &str,
    patterns: &'a PatternLibrary,
    opened: bool,
) -> Option<&'a Pattern> {
    ui.set_max_width(RAIL + GRID + 24.0);
    let key = egui::Id::new("pattern_browser");
    let mut search: String = ui
        .data(|d| d.get_temp(key.with("search")))
        .unwrap_or_default();
    let mut section: String = ui
        .data(|d| d.get_temp(key.with("section")))
        .unwrap_or_default();
    if opened {
        // It opens where the hatch's pattern is.
        search.clear();
        section = patterns
            .get(current)
            .map_or(RECENT, |p| section_name(p.section()))
            .to_owned();
    }
    let field = ui.add(
        egui::TextEdit::singleline(&mut search)
            .hint_text("Search patterns by name, size or material")
            .desired_width(f32::INFINITY),
    );
    if opened {
        field.request_focus();
    }
    ui.add_space(4.0);

    let all: Vec<&Pattern> = patterns.all().collect();
    let recent = recent(ui);
    let mut favorites = names(ui, KEY_FAVORITES);
    let listed = |names: &[String]| -> Vec<&'a Pattern> {
        names.iter().filter_map(|n| patterns.get(n)).collect()
    };
    let mut sections: Vec<(&str, usize)> = vec![
        (RECENT, listed(&recent).len()),
        (FAVORITES, listed(&favorites).len()),
    ];
    for p in &all {
        let name = section_name(p.section());
        match sections.iter_mut().skip(2).find(|s| s.0 == name) {
            Some(s) => s.1 += 1,
            None => sections.push((name, 1)),
        }
    }

    // (A section the list above doesn't know comes last, in the library's order.)
    sections[2..].sort_by_key(|s| ORDER.iter().position(|o| *o == s.0).unwrap_or(ORDER.len()));

    let mut picked = None;
    let mut starred = None;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(RAIL);
            for (i, (name, count)) in sections.iter().enumerate() {
                if i == 2 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    let on = search.is_empty() && section == *name;
                    if ui.selectable_label(on, *name).clicked() {
                        section = (*name).to_owned();
                        search.clear();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(count.to_string())
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                    });
                });
            }
        });
        ui.separator();
        // What is shown: runs of patterns, each under a heading (or none).
        let mut runs: Vec<(String, Vec<&Pattern>)> = Vec::new();
        let mut add = |heading: &str, p: &'a Pattern| match runs.last_mut() {
            Some(run) if run.0 == heading => run.1.push(p),
            _ => runs.push((heading.to_owned(), vec![p])),
        };
        let query = search.trim().to_lowercase();
        if !query.is_empty() {
            for p in &all {
                let text = format!("{} {} {}", p.name, p.description, p.group).to_lowercase();
                if query.split_whitespace().all(|word| text.contains(word)) {
                    add(section_name(p.section()), p);
                }
            }
        } else if section == RECENT {
            listed(&recent).into_iter().for_each(|p| add("", p));
        } else if section == FAVORITES {
            listed(&favorites).into_iter().for_each(|p| add("", p));
        } else {
            if section == "Finishes" {
                for kind in SizedKind::ALL {
                    if let Some(p) = drift_draft::find(&SizedFinish::new(kind).name()) {
                        add(MADE_TO_SIZE, p);
                    }
                }
            }
            for p in &all {
                if section_name(p.section()) == section {
                    add(p.subsection(), p);
                }
            }
        }
        let now = SizedFinish::parse(current);
        // A section's swatches are to one scale, group by group; a search's, Recent's and
        // Favorites' are a mix of sizes and of paper and real size, each to its own.
        let to_scale = query.is_empty() && section != RECENT && section != FAVORITES;
        theme::scroll(
            ui,
            egui::ScrollArea::vertical()
                .id_salt("pattern_browser_grid")
                .max_height(440.0)
                .max_width(GRID)
                .min_scrolled_height(440.0)
                .auto_shrink([false, false]),
            |ui| {
                ui.vertical(|ui| {
                    ui.set_width(GRID - 4.0 - theme::SCROLL_GUTTER);
                    if runs.is_empty() {
                        let why = if !query.is_empty() {
                            format!("No pattern matches “{}”.", search.trim())
                        } else if section == RECENT {
                            "The patterns you pick are kept here.".to_owned()
                        } else {
                            "Star a pattern (the corner of its swatch) to keep it here.".to_owned()
                        };
                        ui.add_space(8.0);
                        ui.weak(why);
                    }
                    for (heading, run) in &runs {
                        if !heading.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(heading)
                                    .small()
                                    .strong()
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        let scale =
                            common_scale(run).filter(|_| to_scale && heading != MADE_TO_SIZE);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                            for p in run {
                                // A finish made to size: the one the hatch has, if it is one.
                                let made = heading == MADE_TO_SIZE;
                                let kind = SizedFinish::parse(&p.name).map(|s| s.kind);
                                let (label, on) = match kind.filter(|_| made) {
                                    Some(kind) => (
                                        format!("{}, any size", kind.word()),
                                        now.is_some_and(|n| n.kind == kind),
                                    ),
                                    None => (title(p), p.name.eq_ignore_ascii_case(current)),
                                };
                                let favorite =
                                    favorites.iter().any(|f| f.eq_ignore_ascii_case(&p.name));
                                let (clicked, star) =
                                    tile(ui, p, &label, on, favorite, !made, scale);
                                if clicked && !(made && on) {
                                    picked = Some(*p);
                                }
                                if star {
                                    starred = Some(p.name.clone());
                                }
                            }
                        });
                    }
                });
            },
        );
    });
    if let Some(name) = starred {
        match favorites.iter().position(|f| f.eq_ignore_ascii_case(&name)) {
            Some(i) => {
                favorites.remove(i);
            }
            None => favorites.push(name),
        }
        set_names(ui, KEY_FAVORITES, favorites);
    }
    ui.data_mut(|d| {
        d.insert_temp(key.with("search"), search);
        d.insert_temp(key.with("section"), section);
    });
    picked
}

/// One pattern in the grid: its swatch, what it is, and a star to keep it in Favorites.
/// Returns whether it was picked, and whether its star was clicked.
fn tile(
    ui: &mut egui::Ui,
    p: &Pattern,
    label: &str,
    on: bool,
    favorite: bool,
    can_star: bool,
    scale: Option<f64>,
) -> (bool, bool) {
    let (rect, response) = ui.allocate_exact_size(TILE, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &p.name));
    let visuals = ui.visuals().clone();
    if on {
        ui.painter()
            .rect_filled(rect, 4.0, visuals.selection.bg_fill.gamma_multiply(0.45));
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let picture = egui::Rect::from_min_size(
        rect.min + egui::vec2(4.0, 4.0),
        egui::vec2(rect.width() - 8.0, PICTURE_HEIGHT),
    );
    paint_swatch(ui, picture, Some(p), scale);
    let words = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 5.0, picture.bottom() + 3.0),
        rect.max - egui::vec2(5.0, 2.0),
    );
    let galley = ui.painter().layout(
        label.to_owned(),
        egui::FontId::proportional(11.0),
        visuals.text_color(),
        words.width(),
    );
    ui.painter()
        .with_clip_rect(words)
        .galley(words.min, galley, visuals.text_color());
    let mut star_clicked = false;
    if can_star {
        let corner = egui::Rect::from_min_size(
            egui::pos2(picture.right() - 20.0, picture.top() + 2.0),
            egui::vec2(18.0, 18.0),
        );
        let star = ui
            .interact(corner, response.id.with("star"), egui::Sense::click())
            .on_hover_text(if favorite {
                "Take out of Favorites"
            } else {
                "Keep in Favorites"
            });
        if favorite || response.hovered() || star.hovered() {
            let color = if favorite {
                visuals.selection.bg_fill
            } else {
                visuals.weak_text_color()
            };
            ui.painter().text(
                corner.center(),
                egui::Align2::CENTER_CENTER,
                if favorite { "★" } else { "☆" },
                egui::FontId::proportional(14.0),
                color,
            );
        }
        star_clicked = star.clicked();
    }
    let response = response.on_hover_text(if p.description.is_empty() {
        p.name.clone()
    } else {
        format!("{}\n{}", p.description, p.name)
    });
    (response.clicked() && !star_clicked, star_clicked)
}
