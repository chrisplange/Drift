//! The colour picker a swatch opens, laid out as designers know it from macOS and the
//! design apps:
//!
//! - an eyedropper, and tabs for Sliders and Swatches;
//! - a large preview of the colour (with the colour it opened on, to go back to);
//! - the hex, typed or pasted, and the colour model (HSL, RGB, OKLCH);
//! - a slider a channel, each painted with what it gives, and its number, typed or dragged;
//! - a group of swatches (the drawing's, recent, the design standards, the user's own),
//!   always led by the unset swatch (Ink, By layer, Match stroke), with "+" to keep the
//!   colour in a group of the user's.
//!
//! A click on a swatch picks it and closes the picker. Six hex digits pick as they are
//! typed, three when the field is left. A slider or a number dragged picks once, when the button is let go: one change,
//! one undo step. Only the colour the picker closes on is kept among the recent ones.

use std::sync::Arc;

use drift_core::Rgb;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, vec2};

use super::groups::{self, Swatch};
use super::models::Model;
use super::prefs::{self, FIRST_GROUP, GroupKey, UserGroup};
use super::{
    CELL, CELL_GAP, Follows, PER_ROW, RECENT, Unset, WIDTH, document_colours, hex, ink,
    paint_swatch, rgb_of, take, to_color32,
};
use crate::theme;

/// The picker's working state while it is open.
#[derive(Clone, Debug)]
struct Work {
    /// The model the slider values are in, and the values.
    model: Model,
    values: [f32; 3],
    /// The colour the values were last made from (or picked as): a colour changed some
    /// other way (an undo, a swatch) makes them again.
    from: Option<Rgb>,
    /// A colour being dragged out, picked when the button is let go.
    held: Option<[u8; 3]>,
    /// The colour the picker opened on.
    original: Option<Rgb>,
    /// The list of groups is open in place of the swatches.
    choosing: bool,
}

/// The eyedropper, armed by the picker `popup`: the window's pixels once they come.
#[derive(Clone)]
struct Dropper {
    popup: egui::Id,
    image: Option<Arc<egui::ColorImage>>,
}

/// Tags the eyedropper's screenshot.
pub(super) struct DropperShot;

fn dropper_id() -> egui::Id {
    egui::Id::new("colour_picker_dropper")
}

/// A group the picker can show.
enum Shown<'a> {
    Rows(Vec<Vec<Swatch>>),
    Builtin(&'a groups::Group),
}

impl Shown<'_> {
    fn rows(&self) -> &[Vec<Swatch>] {
        match self {
            Shown::Rows(r) => r,
            Shown::Builtin(g) => &g.rows,
        }
    }
}

fn plain(colours: &[[u8; 3]]) -> Vec<Vec<Swatch>> {
    colours
        .chunks(PER_ROW)
        .map(|row| {
            row.iter()
                .map(|&rgb| Swatch {
                    rgb,
                    name: String::new(),
                })
                .collect()
        })
        .collect()
}

/// A group's name as listed.
fn group_name(key: &GroupKey) -> String {
    match key {
        GroupKey::Drawing => "In this drawing".into(),
        GroupKey::Recent => "Recent".into(),
        GroupKey::Builtin(n) | GroupKey::User(n) => n.clone(),
    }
}

/// Every group, in the order listed.
fn all_groups(user: &[UserGroup]) -> Vec<GroupKey> {
    let mut out = vec![GroupKey::Drawing, GroupKey::Recent];
    out.extend(
        groups::builtin()
            .iter()
            .map(|g| GroupKey::Builtin(g.name.into())),
    );
    out.extend(user.iter().map(|g| GroupKey::User(g.name.clone())));
    out
}

/// The picker opened by a click on `response` (a swatch). Returns a new colour when one is
/// picked (`Some(None)`: back to unset).
pub(crate) fn colour_popup(
    ui: &mut egui::Ui,
    response: &egui::Response,
    value: Option<Rgb>,
    unset: Unset,
    fallback: Option<Follows>,
    dark: bool,
) -> Option<Option<Rgb>> {
    let mut out = None;
    let id = response.id.with("colour_popup");
    let work_id = id.with("work");
    let last_id = id.with("last");
    // What an unset colour shows as, for the preview and the sliders to start from.
    let unset_shows = match (unset, fallback) {
        (Unset::Named(_), Some(f)) => rgb_of(f.shown(dark)).0,
        _ => rgb_of(ink(dark)).0,
    };
    let base = |v: Option<Rgb>| v.map_or(unset_shows, |c| c.0);
    let armed = ui
        .ctx()
        .data(|d| d.get_temp::<Dropper>(dropper_id()))
        .is_some_and(|d| d.popup == id);
    // The list of groups is over the picker: a press in it isn't one outside.
    let choosing = ui
        .ctx()
        .data(|d| d.get_temp::<Work>(work_id))
        .is_some_and(|w| w.choosing);
    egui::Popup::from_toggle_button_response(response)
        .id(id)
        .close_behavior(if armed || choosing {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            egui::PopupCloseBehavior::CloseOnClickOutside
        })
        .width(WIDTH)
        .show(|ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = vec2(CELL_GAP, 8.0);
            let model = prefs::with(|p| p.model);
            let mut w: Work = ui.ctx().data(|d| d.get_temp(work_id)).unwrap_or(Work {
                model,
                values: model.values_of(base(value)),
                from: value,
                held: None,
                original: value,
                choosing: false,
            });
            if w.held.is_none() && w.from != value {
                w.values = w.model.values_of(base(value));
                w.from = value;
            }
            let shown = w.held.unwrap_or_else(|| base(value));
            let is_unset = w.held.is_none() && value.is_none();

            top_bar(ui, id, armed);
            let swatches_tab = prefs::with(|p| p.swatches_tab);
            let ink_split = is_unset
                && matches!(
                    (unset, fallback),
                    (Unset::Ink, _) | (Unset::Named(_), Some(Follows::Ink))
                );
            let unset_name = is_unset.then(|| unset.name());
            if let Some(back) = preview(ui, shown, unset_name, w.original, value, ink_split, dark) {
                out = Some(back);
                w.held = None;
            }

            // Hex and model.
            ui.horizontal(|ui| {
                let hex_width = if swatches_tab {
                    ui.available_width()
                } else {
                    84.0
                };
                if let Some(c) = hex_field(ui, id, value, hex_width, out.is_none()) {
                    out = Some(Some(c));
                    w.held = None;
                }
                if !swatches_tab {
                    let options: Vec<(Model, &str)> =
                        Model::ALL.iter().map(|m| (*m, m.label())).collect();
                    if let Some(m) = theme::segmented(ui, w.model, &options) {
                        prefs::with(|p| p.model = m);
                        w.values = m.values_of(shown);
                        w.model = m;
                    }
                }
            });
            if !swatches_tab && sliders(ui, &mut w, dark) {
                w.held = Some(w.model.colour_of(w.values));
            }

            if let Some(pick) = swatch_section(ui, &mut w, value, unset, fallback, shown, dark) {
                // One click on a swatch picks it and closes the picker.
                out = Some(pick);
                w.held = None;
                ui.close();
            }

            // A drag (or a typed number) is picked once the button is let go.
            if let Some(c) = w.held
                && !ui.input(|i| i.pointer.any_down())
            {
                w.held = None;
                let c = Rgb(c);
                w.from = Some(c);
                if Some(c) != value {
                    out = Some(Some(c));
                }
            }
            // A colour picked some other way (hex, a swatch, back) moves the sliders to it;
            // one the sliders gave keeps their values (a hue through grey).
            if let Some(pick) = out {
                w.from = pick;
                let c = base(pick);
                if w.model.colour_of(w.values) != c {
                    w.values = w.model.values_of(c);
                }
            }
            ui.ctx().data_mut(|d| d.insert_temp(work_id, w));
        });
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    if open
        && armed
        && let Some(c) = dropper(ui.ctx())
    {
        out = Some(Some(c));
    }
    if !open {
        // A colour still held from a drag is picked as the picker closes.
        if let Some(w) = take::<Work>(ui.ctx(), work_id)
            && let Some(c) = w.held
            && out.is_none()
            && Some(Rgb(c)) != value
        {
            out = Some(Some(Rgb(c)));
        }
        // Shown afresh from the colour next time it opens.
        ui.ctx()
            .data_mut(|d| d.remove::<(Option<Rgb>, String)>(id.with("hex")));
        if armed {
            ui.ctx().data_mut(|d| d.remove::<Dropper>(dropper_id()));
        }
    }
    match out {
        Some(Some(c)) => ui.ctx().data_mut(|d| {
            d.insert_temp(last_id, c);
        }),
        Some(None) => ui.ctx().data_mut(|d| d.remove::<Rgb>(last_id)),
        None => {}
    }
    // The colour the picker closed on goes first among the recent ones (not each one
    // passed through on the way).
    if !open && let Some(c) = take::<Rgb>(ui.ctx(), last_id) {
        remember(c);
    }
    out
}

/// Keep `c` first among the recent picks.
pub(super) fn remember(c: Rgb) {
    prefs::with(|p| {
        p.recent.retain(|x| *x != c.0);
        p.recent.insert(0, c.0);
        p.recent.truncate(RECENT);
    });
}

/// A small square button with a painted icon.
pub(crate) fn icon_button(
    ui: &mut egui::Ui,
    label: &str,
    on: bool,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let n = theme::neutrals(dark);
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    let fill = if on {
        Some(theme::accent_soft(dark))
    } else if resp.is_pointer_button_down_on() {
        Some(n.pressed)
    } else if resp.hovered() {
        Some(n.hover)
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, theme::radius::CONTROL, fill);
    }
    let color = if on {
        theme::accent(dark)
    } else if resp.hovered() {
        n.text
    } else {
        n.secondary
    };
    paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
        color,
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, label));
    resp
}

/// An eyedropper, for picking up a colour or a style: in outline, its nozzle at the lower
/// left, the tube, the collar across it and the bulb at the upper right.
pub(crate) fn paint_dropper(p: &egui::Painter, r: Rect, c: Color32) {
    stroke_dropper(p, r, Stroke::new(1.3, c));
}

/// The eyedropper beside a crosshair centred on `at`, while a click would pick something up:
/// in the upper right quadrant, its nozzle towards the centre. Haloed, to show on any colour.
pub(crate) fn paint_dropper_cursor(p: &egui::Painter, at: Pos2, visuals: &egui::Visuals) {
    let r = Rect::from_center_size(at + vec2(12.0, -12.0), vec2(16.0, 16.0));
    stroke_dropper(p, r, Stroke::new(4.0, visuals.extreme_bg_color));
    stroke_dropper(p, r, Stroke::new(1.3, visuals.strong_text_color()));
}

fn stroke_dropper(p: &egui::Painter, r: Rect, s: Stroke) {
    // Along the dropper (lower left to upper right) and across it, in points.
    let k = r.width() / 14.0 * 0.86;
    let along = vec2(1.0, -1.0) * std::f32::consts::FRAC_1_SQRT_2 * k;
    let across = vec2(1.0, 1.0) * std::f32::consts::FRAC_1_SQRT_2 * k;
    let at = |t: f32, w: f32| r.center() + along * t + across * w;
    // The tube and its nozzle, open where the collar covers it.
    p.add(egui::Shape::line(
        vec![
            at(2.0, 1.9),
            at(-4.6, 1.9),
            at(-6.0, 0.8),
            at(-8.6, 0.8),
            at(-8.6, -0.8),
            at(-6.0, -0.8),
            at(-4.6, -1.9),
            at(2.0, -1.9),
        ],
        s,
    ));
    // The collar.
    p.add(egui::Shape::closed_line(
        vec![at(2.0, -3.6), at(3.8, -3.6), at(3.8, 3.6), at(2.0, 3.6)],
        s,
    ));
    // The bulb: straight sides and a round end.
    let mut bulb = vec![at(3.8, 2.1), at(6.4, 2.1)];
    bulb.extend((1..12).map(|i| {
        let a = std::f32::consts::PI * (0.5 - i as f32 / 12.0);
        at(6.4 + 2.1 * a.cos(), 2.1 * a.sin())
    }));
    bulb.extend([at(6.4, -2.1), at(3.8, -2.1)]);
    p.add(egui::Shape::line(bulb, s));
}

fn paint_sliders_icon(p: &egui::Painter, r: Rect, c: Color32) {
    for (i, knob) in [0.7, 0.3, 0.55].into_iter().enumerate() {
        let y = r.top() + 2.5 + i as f32 * 4.5;
        p.line_segment(
            [Pos2::new(r.left(), y), Pos2::new(r.right(), y)],
            Stroke::new(1.2, c),
        );
        p.circle_filled(Pos2::new(r.left() + knob * r.width(), y), 2.0, c);
    }
}

fn paint_grid_icon(p: &egui::Painter, r: Rect, c: Color32) {
    for (dx, dy) in [(0.0, 0.0), (8.0, 0.0), (0.0, 8.0), (8.0, 8.0)] {
        let cell = Rect::from_min_size(r.min + vec2(dx, dy), vec2(6.0, 6.0));
        p.rect_filled(cell, 1.5, c);
    }
}

/// The eyedropper at the left; the Sliders and Swatches tabs at the right.
fn top_bar(ui: &mut egui::Ui, id: egui::Id, armed: bool) {
    ui.horizontal(|ui| {
        let drop = icon_button(ui, "Eyedropper", armed, paint_dropper).on_hover_text(if armed {
            "Click anywhere in the window to take its color · right-click or Esc to stop"
        } else {
            "Eyedropper: take a color from anywhere in the window"
        });
        if drop.clicked() {
            if armed {
                ui.ctx().data_mut(|d| d.remove::<Dropper>(dropper_id()));
            } else {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        dropper_id(),
                        Dropper {
                            popup: id,
                            image: None,
                        },
                    );
                });
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        DropperShot,
                    )));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let swatches = prefs::with(|p| p.swatches_tab);
            if icon_button(ui, "Swatches", swatches, paint_grid_icon)
                .on_hover_text("Swatches")
                .clicked()
            {
                prefs::with(|p| p.swatches_tab = true);
            }
            if icon_button(ui, "Sliders", !swatches, paint_sliders_icon)
                .on_hover_text("Sliders")
                .clicked()
            {
                prefs::with(|p| p.swatches_tab = false);
            }
        });
    });
}

/// Text that reads on `c`.
fn ink_on(c: [u8; 3]) -> Color32 {
    let l = Model::Oklch.values_of(c)[0];
    if l > 65.0 {
        Color32::from_black_alpha(200)
    } else {
        Color32::from_white_alpha(230)
    }
}

/// The large preview: the colour, named when it is unset; beside it, once the colour has
/// changed, the colour it opened on, a click taking it back. Returns that colour when
/// clicked.
fn preview(
    ui: &mut egui::Ui,
    shown: [u8; 3],
    unset_name: Option<&str>,
    original: Option<Rgb>,
    value: Option<Rgb>,
    ink_split: bool,
    dark: bool,
) -> Option<Option<Rgb>> {
    let n = theme::neutrals(dark);
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 44.0), Sense::hover());
    let radius = theme::radius::CONTROL;
    let changed = original != value;
    let (main, old) = if changed {
        let split = rect.right() - 44.0;
        (
            Rect::from_min_max(rect.min, Pos2::new(split, rect.bottom())),
            Some(Rect::from_min_max(Pos2::new(split, rect.top()), rect.max)),
        )
    } else {
        (rect, None)
    };
    let p = ui.painter();
    let cr = |left: bool, right: bool| egui::CornerRadius {
        nw: if left { radius } else { 0 },
        sw: if left { radius } else { 0 },
        ne: if right { radius } else { 0 },
        se: if right { radius } else { 0 },
    };
    p.rect_filled(main, cr(true, old.is_none()), to_color32(Rgb(shown)));
    if ink_split {
        // Ink, split as its swatch is: white on the dark canvas, black on paper.
        let r = f32::from(radius);
        p.rect_filled(main, cr(true, old.is_none()), Color32::from_gray(0x16));
        p.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(main.left(), main.top() + r),
                Pos2::new(main.left() + 1.5, main.top() + 1.5),
                Pos2::new(main.left() + r, main.top()),
                Pos2::new(main.right() - r, main.top()),
                Pos2::new(main.left(), main.bottom() - r),
            ],
            Color32::from_gray(0xf2),
            Stroke::NONE,
        ));
    }
    if let Some(name) = unset_name {
        p.text(
            main.left_center() + vec2(10.0, 0.0),
            egui::Align2::LEFT_CENTER,
            name,
            FontId::proportional(theme::size::LABEL),
            ink_on(shown),
        );
    }
    let mut back = None;
    if let Some(old_rect) = old {
        let old_colour = original.map_or(shown, |c| c.0);
        let resp = ui.interact(old_rect, ui.id().with("colour_original"), Sense::click());
        let what = original.map_or_else(|| "unset".to_owned(), hex);
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Back to {what}"))
        });
        let p = ui.painter();
        match original {
            Some(c) => {
                p.rect_filled(old_rect, cr(false, true), to_color32(c));
            }
            None => {
                p.rect_filled(old_rect, cr(false, true), n.field);
            }
        }
        // A back arrow on hover.
        if resp.hovered() {
            let c = old_rect.center();
            let col = ink_on(old_colour);
            p.add(egui::Shape::line(
                vec![c + vec2(4.0, -4.0), c + vec2(-1.0, 0.0), c + vec2(4.0, 4.0)],
                Stroke::new(1.6, col),
            ));
        }
        if resp.on_hover_text(format!("Back to {what}")).clicked() {
            back = Some(original);
        }
    }
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(
            1.0,
            if dark {
                Color32::from_white_alpha(40)
            } else {
                Color32::from_black_alpha(40)
            },
        ),
        egui::StrokeKind::Inside,
    );
    back
}

/// Hex, typed or pasted (with or without the #, three or six digits). The text is kept with
/// the colour it was made from, and made again from the colour in use when that changes
/// some other way (a slider, an undo) while the field isn't being typed in.
fn hex_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: Option<Rgb>,
    width: f32,
    nothing_else_picked: bool,
) -> Option<Rgb> {
    let text_id = id.with("hex");
    let edit_id = id.with("hex_field");
    let typing = ui.memory(|m| m.has_focus(edit_id));
    let (mut from, mut text): (Option<Rgb>, String) = ui
        .ctx()
        .data(|d| d.get_temp(text_id))
        .unwrap_or_else(|| (value, value.map_or_else(String::new, hex)));
    if from != value && !typing {
        from = value;
        text = value.map_or_else(String::new, hex);
    }
    let mut out = None;
    let r = theme::field(
        ui,
        egui::TextEdit::singleline(&mut text)
            .id(edit_id)
            .hint_text("#RRGGBB")
            .font(FontId::monospace(theme::size::MONO))
            .desired_width(width - 12.0),
    )
    .on_hover_text("Hex: type or paste #RRGGBB or #RGB");
    let parsed = super::parse_hex(&text);
    // Six digits as typed; three (#abc) only once the field is left, so typing #abcdef
    // doesn't pass through #AABBCC.
    let six = text.trim().trim_start_matches('#').len() == 6;
    // Esc lets go of the field too, but takes back what was typed, as egui's own fields do.
    let escaped = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
    let done = r.lost_focus() && nothing_else_picked && !escaped;
    if let Some(c) = parsed
        && ((r.changed() && six) || done)
    {
        if Some(c) != value {
            out = Some(c);
        }
        from = Some(c);
    }
    if done || escaped {
        // Left as the colour it gave, or as the colour in use if it gave none.
        text = from.map_or_else(String::new, hex);
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        ui.close();
    }
    ui.ctx().data_mut(|d| d.insert_temp(text_id, (from, text)));
    out
}

/// The sliders, one a channel of the model, each with its number. True when one changed.
fn sliders(ui: &mut egui::Ui, w: &mut Work, dark: bool) -> bool {
    let n = theme::neutrals(dark);
    let mut changed = false;
    let channels = w.model.channels();
    let number_width = 52.0;
    ui.spacing_mut().item_spacing.y = 6.0;
    for (i, ch) in channels.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let label = ui
                .add_sized(
                    [12.0, 20.0],
                    egui::Label::new(
                        egui::RichText::new(ch.short)
                            .size(theme::size::CAPTION)
                            .color(n.secondary),
                    ),
                )
                .on_hover_text(ch.name);
            let track_width = ui.available_width() - number_width - 8.0;
            let (rect, resp) =
                ui.allocate_exact_size(vec2(track_width, 20.0), Sense::click_and_drag());
            let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 12.0));
            let ends = 8.0;
            if resp.is_pointer_button_down_on()
                && let Some(p) = ui.input(|inp| inp.pointer.interact_pos())
            {
                let t =
                    ((p.x - track.left() - ends) / (track.width() - 2.0 * ends)).clamp(0.0, 1.0);
                let v = t * ch.max;
                if (v - w.values[i]).abs() > f32::EPSILON {
                    w.values[i] = v;
                    changed = true;
                }
            }
            if resp.has_focus() {
                let step = if ch.decimals == 0 {
                    1.0
                } else {
                    ch.max / 100.0
                };
                let delta = ui.input(|inp| {
                    f32::from(i8::from(inp.key_pressed(egui::Key::ArrowRight)))
                        - f32::from(i8::from(inp.key_pressed(egui::Key::ArrowLeft)))
                });
                if delta != 0.0 {
                    w.values[i] = (w.values[i] + delta * step).clamp(0.0, ch.max);
                    changed = true;
                }
            }
            paint_track(
                ui,
                track,
                ends,
                w.model,
                w.values,
                i,
                resp.has_focus(),
                dark,
            );
            let shown_value = f64::from(w.values[i]);
            resp.on_hover_text(ch.name)
                .widget_info(|| egui::WidgetInfo::slider(true, shown_value, ch.name));
            let mut v = w.values[i];
            let speed = f64::from(ch.max) / 300.0;
            let number = theme::drag_sized(
                ui,
                number_width,
                egui::DragValue::new(&mut v)
                    .range(0.0..=ch.max)
                    .fixed_decimals(ch.decimals)
                    .speed(speed)
                    .update_while_editing(false),
            )
            .labelled_by(label.id)
            .on_hover_text(ch.name);
            if number.changed() && (v - w.values[i]).abs() > f32::EPSILON {
                w.values[i] = v;
                changed = true;
            }
        });
    }
    changed
}

/// A slider's track, painted with the colour each place on it gives (the other channels as
/// they are), and its round thumb.
#[allow(clippy::too_many_arguments)]
fn paint_track(
    ui: &egui::Ui,
    track: Rect,
    ends: f32,
    model: Model,
    values: [f32; 3],
    channel: usize,
    focused: bool,
    dark: bool,
) {
    const STEPS: usize = 48;
    let max = model.channels()[channel].max;
    // A hue's track is always the whole spectrum, as in every design app: at full
    // saturation in HSL, with some chroma in OKLCH, so a grey still shows where hues are.
    let mut base = values;
    match (model, channel) {
        (Model::Hsl, 0) => base = [base[0], 100.0, 50.0],
        (Model::Oklch, 2) => base[1] = base[1].max(0.12),
        _ => {}
    }
    let at = |t: f32| {
        let mut v = base;
        v[channel] = t * max;
        to_color32(Rgb(model.colour_of(v)))
    };
    let p = ui.painter();
    let r = track.height() / 2.0;
    let inner = track.shrink2(vec2(r, 0.0));
    p.circle_filled(Pos2::new(inner.left(), track.center().y), r, at(0.0));
    p.circle_filled(Pos2::new(inner.right(), track.center().y), r, at(1.0));
    let mut mesh = egui::Mesh::default();
    for k in 0..=STEPS {
        let t = k as f32 / STEPS as f32;
        let c = at(t);
        let x = inner.left() + t * inner.width();
        mesh.colored_vertex(Pos2::new(x, track.top()), c);
        mesh.colored_vertex(Pos2::new(x, track.bottom()), c);
        if k > 0 {
            let i = (2 * k) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    p.add(mesh);
    p.rect_stroke(
        track,
        r,
        Stroke::new(
            1.0,
            if dark {
                Color32::from_white_alpha(30)
            } else {
                Color32::from_black_alpha(40)
            },
        ),
        egui::StrokeKind::Inside,
    );
    // The thumb, at the value, filled with its colour.
    let t = (values[channel] / max).clamp(0.0, 1.0);
    let x = track.left() + ends + t * (track.width() - 2.0 * ends);
    let c = Pos2::new(x, track.center().y);
    p.circle_filled(c, 8.0, Color32::from_black_alpha(90));
    p.circle_filled(c, 7.5, Color32::WHITE);
    p.circle_filled(c, 5.5, to_color32(Rgb(model.colour_of(values))));
    if focused {
        p.circle_stroke(c, 9.5, Stroke::new(1.5, theme::accent(dark)));
    }
}

/// The group's name (a click lists the groups) and "+"; under them the unset swatch and the
/// group's swatches, or the list of groups. Returns a pick.
#[allow(clippy::too_many_arguments)]
fn swatch_section(
    ui: &mut egui::Ui,
    w: &mut Work,
    value: Option<Rgb>,
    unset: Unset,
    fallback: Option<Follows>,
    current: [u8; 3],
    dark: bool,
) -> Option<Option<Rgb>> {
    let n = theme::neutrals(dark);
    // Asked for every pass while the picker is open, so the next pass has them fresh.
    let document = document_colours(ui.ctx());
    let (key, user) = prefs::with(|p| {
        // A group that has gone (a user group deleted, renamed elsewhere) shows the drawing.
        let known = all_groups(&p.user).contains(&p.group);
        if !known {
            p.group = GroupKey::Drawing;
        }
        (p.group.clone(), p.user.clone())
    });
    let mut out = None;
    // The header: the group's name, and "+".
    let mut header = Rect::NOTHING;
    ui.horizontal(|ui| {
        let plus_width = 24.0;
        let (rect, resp) = ui.allocate_exact_size(
            vec2(ui.available_width() - plus_width - CELL_GAP, 22.0),
            Sense::click(),
        );
        header = rect;
        let fill = if resp.hovered() || w.choosing {
            n.hover
        } else {
            n.control
        };
        ui.painter().rect(
            rect,
            theme::radius::CONTROL,
            fill,
            Stroke::new(1.0, n.control_border),
            egui::StrokeKind::Inside,
        );
        let name = group_name(&key);
        ui.painter().text(
            rect.left_center() + vec2(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            &name,
            FontId::proportional(theme::size::LABEL),
            n.text,
        );
        theme::chevron(
            ui.painter(),
            rect.right_center() - vec2(10.0, 0.0),
            !w.choosing,
            n.secondary,
        );
        let about = match &key {
            GroupKey::Builtin(b) => groups::builtin()
                .iter()
                .find(|g| g.name == b)
                .map_or("", |g| g.about)
                .to_owned(),
            GroupKey::Drawing => "The colors this drawing uses".to_owned(),
            GroupKey::Recent => "Your recent picks".to_owned(),
            GroupKey::User(_) => {
                "Your own group: + adds, right-click a swatch to remove it".to_owned()
            }
        };
        resp.widget_info(|| {
            super::labeled_with_value(egui::WidgetType::ComboBox, "Swatch group", &name)
        });
        if resp.on_hover_text(about).clicked() {
            w.choosing = !w.choosing;
        }
        let target = match &key {
            GroupKey::User(g) => g.clone(),
            _ => user
                .first()
                .map_or(FIRST_GROUP.to_owned(), |g| g.name.clone()),
        };
        let plus = icon_button(ui, "Add to group", false, |p, r, c| {
            let s = Stroke::new(1.5, c);
            p.line_segment(
                [
                    r.center_top() + vec2(0.0, 2.0),
                    r.center_bottom() - vec2(0.0, 2.0),
                ],
                s,
            );
            p.line_segment(
                [
                    r.left_center() + vec2(2.0, 0.0),
                    r.right_center() - vec2(2.0, 0.0),
                ],
                s,
            );
        })
        .on_hover_text(format!("Add {} to {target}", hex(Rgb(current))));
        if plus.clicked() {
            add_to_group(&target, current);
            w.choosing = false;
        }
    });

    // The swatches have the same room whatever group shows, and the list of groups opens
    // over the picker: the picker keeps its size, so it stays where it opened.
    let room = section_height(prefs::with(|p| p.swatches_tab));
    let top = ui.cursor().top();
    let keep_room = |ui: &mut egui::Ui| {
        let left = top + room - ui.min_rect().bottom();
        if left > 0.0 {
            ui.allocate_space(vec2(1.0, (left - ui.spacing().item_spacing.y).max(0.0)));
        }
    };
    if w.choosing {
        let list = egui::Area::new(ui.id().with("colour_group_list"))
            .order(egui::Order::Tooltip)
            .fixed_pos(header.left_bottom() + vec2(0.0, 2.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing = vec2(CELL_GAP, 8.0);
                    group_list(ui, w, &key, &user, &document, dark);
                });
            });
        // A click outside the list closes it (the picker stays).
        let outside = ui.input(|i| {
            i.pointer.any_click()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !list.response.rect.contains(p) && !header.contains(p))
        });
        if outside {
            w.choosing = false;
        }
    }

    let shown = match &key {
        GroupKey::Drawing => Shown::Rows(plain(&document)),
        GroupKey::Recent => Shown::Rows(plain(&prefs::with(|p| p.recent.clone()))),
        GroupKey::Builtin(b) => groups::builtin()
            .iter()
            .find(|g| g.name == b)
            .map_or(Shown::Rows(Vec::new()), Shown::Builtin),
        GroupKey::User(u) => Shown::Rows(plain(
            &user
                .iter()
                .find(|g| &g.name == u)
                .map_or_else(Vec::new, |g| g.colours.clone()),
        )),
    };
    let picked = |c: Option<Rgb>| value == c;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(CELL_GAP, CELL_GAP);
        // The unset swatch, always first.
        let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
        paint_swatch(ui.painter(), r, None, unset, fallback, dark);
        ring(ui, r, picked(None), resp.hovered());
        let resp = resp.on_hover_text(unset.tip(dark));
        let name = unset.name().to_owned();
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, picked(None), &name)
        });
        if resp.clicked() {
            out = Some(None);
        }
        ui.add_space(8.0 - CELL_GAP);
        let rows = shown.rows();
        let max_height = room;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(CELL_GAP, CELL_GAP);
            if rows.iter().all(Vec::is_empty) {
                let empty = match &key {
                    GroupKey::Drawing => "No colors in this drawing yet",
                    GroupKey::Recent => "Colors you pick show here",
                    _ => "Empty: + adds the color above",
                };
                theme::hint(ui, empty);
                return;
            }
            theme::scroll(
                ui,
                egui::ScrollArea::vertical()
                    .id_salt("colour_swatches")
                    .max_height(max_height)
                    .min_scrolled_height(max_height)
                    .auto_shrink([false, true]),
                |ui| {
                    ui.spacing_mut().item_spacing = vec2(CELL_GAP, CELL_GAP);
                    for row in rows {
                        for line in row.chunks(PER_ROW) {
                            ui.horizontal(|ui| {
                                for s in line {
                                    if let Some(pick) = swatch(ui, s, &key, value, unset, dark) {
                                        out = Some(Some(pick));
                                    }
                                }
                            });
                        }
                    }
                },
            );
        });
    });
    keep_room(ui);
    out
}

/// How tall the swatches are, on each tab.
fn section_height(swatches_tab: bool) -> f32 {
    if swatches_tab {
        10.0 * (CELL + CELL_GAP)
    } else {
        4.0 * (CELL + CELL_GAP) - CELL_GAP
    }
}

/// One swatch of a group: a click picks it; in a user group a right-click removes it.
fn swatch(
    ui: &mut egui::Ui,
    s: &Swatch,
    key: &GroupKey,
    value: Option<Rgb>,
    unset: Unset,
    dark: bool,
) -> Option<Rgb> {
    let c = Rgb(s.rgb);
    let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
    paint_swatch(ui.painter(), r, Some(c), unset, None, dark);
    let on = value == Some(c);
    ring(ui, r, on, resp.hovered());
    let label = if s.name.is_empty() {
        hex(c)
    } else {
        format!("{} {}", s.name, hex(c))
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, &label));
    let tip = match key {
        GroupKey::User(_) => format!("{label} · right-click to remove"),
        _ if s.name.is_empty() => label.clone(),
        _ => format!("{} · {}", s.name, hex(c)),
    };
    let resp = resp.on_hover_text(tip);
    if let GroupKey::User(g) = key
        && resp.secondary_clicked()
    {
        prefs::with(|p| {
            if let Some(g) = p.user.iter_mut().find(|u| &u.name == g) {
                g.colours.retain(|x| *x != s.rgb);
            }
        });
    }
    resp.clicked().then_some(c)
}

/// The list of groups, in place of the swatches: a click shows one. Under it, "New group"
/// and, for a group of the user's, its name and Delete.
fn group_list(
    ui: &mut egui::Ui,
    w: &mut Work,
    key: &GroupKey,
    user: &[UserGroup],
    document: &[[u8; 3]],
    dark: bool,
) {
    let n = theme::neutrals(dark);
    let recent = prefs::with(|p| p.recent.clone());
    let preview_of = |k: &GroupKey| -> (usize, Vec<[u8; 3]>) {
        let first = |rows: &[Vec<Swatch>]| -> Vec<[u8; 3]> {
            rows.iter().flatten().map(|s| s.rgb).collect()
        };
        let all = match k {
            GroupKey::Drawing => document.to_vec(),
            GroupKey::Recent => recent.clone(),
            GroupKey::Builtin(b) => groups::builtin()
                .iter()
                .find(|g| g.name == b)
                .map_or_else(Vec::new, |g| first(&g.rows)),
            GroupKey::User(u) => user
                .iter()
                .find(|g| &g.name == u)
                .map_or_else(Vec::new, |g| g.colours.clone()),
        };
        let count = all.len();
        // A few spread through the group.
        let step = (count / 6).max(1);
        (count, all.into_iter().step_by(step).take(6).collect())
    };
    theme::scroll(
        ui,
        egui::ScrollArea::vertical()
            .id_salt("colour_groups")
            .max_height(330.0)
            .min_scrolled_height(330.0)
            .auto_shrink([false, true]),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let groups = all_groups(user);
            for (i, k) in groups.iter().enumerate() {
                // Lines between the drawing's and recent, the standards, Drift's own, the
                // user's.
                if matches!(i, 2)
                    || matches!(k, GroupKey::User(_)) && !matches!(groups[i - 1], GroupKey::User(_))
                    || matches!(k, GroupKey::Builtin(b) if b == "Soft neutrals")
                {
                    ui.add_space(3.0);
                    let y = ui.cursor().top();
                    ui.painter()
                        .hline(ui.max_rect().x_range(), y, Stroke::new(1.0, n.border));
                    ui.add_space(4.0);
                }
                let name = group_name(k);
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                theme::paint_row(ui, rect, k == key, resp.hovered());
                ui.painter().text(
                    rect.left_center() + vec2(8.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(theme::size::LABEL),
                    n.text,
                );
                let (count, colours) = preview_of(k);
                let mut x = rect.right() - 6.0;
                for c in colours.iter().rev() {
                    let r = Rect::from_min_size(
                        Pos2::new(x - 10.0, rect.center().y - 5.0),
                        vec2(10.0, 10.0),
                    );
                    ui.painter().rect_filled(r, 2, to_color32(Rgb(*c)));
                    x -= 12.0;
                }
                ui.painter().text(
                    Pos2::new(x - 4.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    count.to_string(),
                    FontId::proportional(theme::size::CAPTION),
                    n.tertiary,
                );
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, true, k == key, &name)
                });
                if resp.clicked() {
                    prefs::with(|p| p.group = k.clone());
                    w.choosing = false;
                }
            }
        },
    );
    ui.horizontal(|ui| {
        if ui.button("New group").clicked() {
            let name = new_group_name(user);
            prefs::with(|p| {
                p.user.push(UserGroup {
                    name: name.clone(),
                    colours: Vec::new(),
                });
                p.group = GroupKey::User(name);
            });
        }
        if let GroupKey::User(current) = key {
            let mut text = current.clone();
            let field = theme::field(
                ui,
                egui::TextEdit::singleline(&mut text)
                    .desired_width(ui.available_width() - 70.0)
                    .hint_text("Name"),
            )
            .on_hover_text("This group's name");
            field.widget_info(|| {
                super::labeled_with_value(egui::WidgetType::TextEdit, "Group name", &text)
            });
            let clean = prefs::clean_name(&text);
            if field.changed() && !clean.is_empty() && user.iter().all(|g| g.name != clean) {
                prefs::with(|p| {
                    if let Some(g) = p.user.iter_mut().find(|g| &g.name == current) {
                        g.name = clean.clone();
                    }
                    p.group = GroupKey::User(clean);
                });
            }
            if theme::danger_button(ui, "Delete").clicked() {
                prefs::with(|p| {
                    p.user.retain(|g| &g.name != current);
                    p.group = GroupKey::Drawing;
                });
            }
        }
    });
}

fn new_group_name(user: &[UserGroup]) -> String {
    let taken = |n: &str| user.iter().any(|g| g.name == n);
    if !taken(FIRST_GROUP) {
        return FIRST_GROUP.to_owned();
    }
    (2..)
        .map(|i| format!("{FIRST_GROUP} {i}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// Keep `c` in the user's group `name` (made if it isn't there), and show that group.
pub(super) fn add_to_group(name: &str, c: [u8; 3]) {
    prefs::with(|p| {
        let i = match p.user.iter().position(|g| g.name == name) {
            Some(i) => i,
            None => {
                p.user.push(UserGroup {
                    name: name.to_owned(),
                    colours: Vec::new(),
                });
                p.user.len() - 1
            }
        };
        let g = &mut p.user[i];
        if !g.colours.contains(&c) {
            g.colours.push(c);
        }
        p.group = GroupKey::User(g.name.clone());
    });
}

/// A swatch's ring: the accent round the colour in use, a quiet one under the pointer.
fn ring(ui: &egui::Ui, r: Rect, picked: bool, hovered: bool) {
    let dark = ui.visuals().dark_mode;
    if picked {
        ui.painter().rect_stroke(
            r.expand(2.0),
            4,
            Stroke::new(1.5, theme::accent(dark)),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter().rect_stroke(
            r.expand(1.5),
            4,
            Stroke::new(1.0, ui.visuals().strong_text_color().gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
    }
}

/// The colour at `pos` (points) in a screenshot of the window.
pub(super) fn sample(
    image: &egui::ColorImage,
    pos: Pos2,
    pixels_per_point: f32,
) -> Option<[u8; 3]> {
    let x = (pos.x * pixels_per_point).floor();
    let y = (pos.y * pixels_per_point).floor();
    let [w, h] = image.size;
    if x < 0.0 || y < 0.0 || x as usize >= w || y as usize >= h {
        return None;
    }
    let c = image.pixels[y as usize * w + x as usize];
    Some([c.r(), c.g(), c.b()])
}

/// The armed eyedropper: over the whole window, a click takes the colour under it, from a
/// screenshot taken as it was armed; a loupe shows the pixels round the pointer.
/// Right-click (or Esc, which closes the picker) puts it away. Returns the colour taken.
fn dropper(ctx: &egui::Context) -> Option<Rgb> {
    let mut d = ctx.data(|m| m.get_temp::<Dropper>(dropper_id()))?;
    ctx.input(|i| {
        for e in &i.events {
            if let egui::Event::Screenshot {
                image, user_data, ..
            } = e
                && user_data
                    .data
                    .as_ref()
                    .is_some_and(|u| u.downcast_ref::<DropperShot>().is_some())
            {
                d.image = Some(image.clone());
            }
        }
    });
    let ppp = ctx.pixels_per_point();
    let screen = ctx.content_rect();
    let mut picked = None;
    let mut done = false;
    egui::Area::new(dropper_id().with("overlay"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Eyedropper")
            });
            if let (Some(pos), Some(image)) = (resp.hover_pos(), &d.image) {
                loupe(ui, pos, image, ppp, screen);
                paint_dropper_cursor(ui.painter(), pos, ui.visuals());
            }
            if resp.clicked()
                && let (Some(pos), Some(image)) = (resp.interact_pointer_pos(), &d.image)
            {
                picked = sample(image, pos, ppp).map(Rgb);
                done = true;
            }
            if resp.secondary_clicked() {
                done = true;
            }
        });
    if done {
        ctx.data_mut(|m| m.remove::<Dropper>(dropper_id()));
    } else {
        ctx.data_mut(|m| m.insert_temp(dropper_id(), d));
    }
    picked
}

/// The eyedropper's loupe: the pixels round `pos`, enlarged, the one taken outlined, and
/// its hex.
fn loupe(ui: &egui::Ui, pos: Pos2, image: &egui::ColorImage, ppp: f32, screen: Rect) {
    const HALF: i32 = 5;
    const PX: f32 = 7.0;
    let side = (2 * HALF + 1) as f32 * PX;
    let mut origin = pos + vec2(18.0, 18.0);
    if origin.x + side > screen.right() {
        origin.x = pos.x - 18.0 - side;
    }
    if origin.y + side + 22.0 > screen.bottom() {
        // (Clear of the eyedropper drawn at the pointer.)
        origin.y = pos.y - 28.0 - side - 22.0;
    }
    let frame = Rect::from_min_size(origin, vec2(side, side));
    let p = ui.painter();
    p.rect_filled(
        frame.expand(3.0),
        theme::radius::MENU,
        Color32::from_gray(0x18),
    );
    let [w, h] = image.size;
    let cx = (pos.x * ppp).floor() as i32;
    let cy = (pos.y * ppp).floor() as i32;
    for dy in -HALF..=HALF {
        for dx in -HALF..=HALF {
            let (x, y) = (cx + dx, cy + dy);
            let c = if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                image.pixels[y as usize * w + x as usize]
            } else {
                Color32::BLACK
            };
            let r = Rect::from_min_size(
                origin + vec2((dx + HALF) as f32 * PX, (dy + HALF) as f32 * PX),
                vec2(PX, PX),
            );
            p.rect_filled(r, 0, c);
        }
    }
    let centre = Rect::from_min_size(
        origin + vec2(HALF as f32 * PX, HALF as f32 * PX),
        vec2(PX, PX),
    );
    p.rect_stroke(
        centre.expand(1.0),
        0,
        Stroke::new(1.5, Color32::WHITE),
        egui::StrokeKind::Outside,
    );
    p.rect_stroke(
        frame.expand(3.0),
        theme::radius::MENU,
        Stroke::new(1.0, Color32::from_white_alpha(60)),
        egui::StrokeKind::Inside,
    );
    if let Some(c) = sample(image, pos, ppp) {
        let label = Rect::from_min_size(
            frame.left_bottom() + vec2(-3.0, 6.0),
            vec2(side + 6.0, 20.0),
        );
        p.rect_filled(label, theme::radius::CONTROL, Color32::from_gray(0x18));
        let sw = Rect::from_center_size(label.left_center() + vec2(12.0, 0.0), vec2(12.0, 12.0));
        p.rect_filled(sw, 2, to_color32(Rgb(c)));
        p.text(
            sw.right_center() + vec2(6.0, 0.0),
            egui::Align2::LEFT_CENTER,
            hex(Rgb(c)),
            FontId::monospace(theme::size::CAPTION),
            Color32::from_gray(0xe6),
        );
    }
}
