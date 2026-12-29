//! Colour swatches and the colour picker they open, as in creative apps: a swatch is the
//! button, one click opens the picker, and a pick is one click on a swatch. A colour left
//! unset (`None`) is shown as what it falls back to: the Ink swatch (white on the dark
//! canvas, black on paper and in print) or a named one ("By layer", "Match stroke").

mod groups;
mod models;
mod picker;
mod prefs;

pub(crate) use picker::{icon_button, paint_dropper, paint_dropper_cursor};

use drift_core::Rgb;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, vec2};

/// What an unset colour is, shown as its own swatch first in the picker.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Unset<'a> {
    /// The theme's ink: white on the dark canvas, black on paper and in print.
    Ink,
    /// Something it takes its colour from (by layer, the stroke's, a default), named.
    Named(&'a str),
}

impl Unset<'_> {
    fn name(&self) -> &str {
        match self {
            Unset::Ink => "Ink",
            Unset::Named(n) => n,
        }
    }

    /// What it is, said for the theme in use (`dark`).
    pub(crate) fn tip(&self, dark: bool) -> String {
        match self {
            Unset::Ink => ink_tip(dark).into(),
            Unset::Named(n) => format!("{n}: no color of its own"),
        }
    }

    /// The old labels for an unset colour, as the pickers were called with.
    pub(crate) fn from_label(label: &str) -> Unset<'_> {
        match label {
            "Auto" | "Ink" => Unset::Ink,
            "Same as stroke" => Unset::Named("Match stroke"),
            other => Unset::Named(other),
        }
    }
}

/// What an unset colour follows and so shows as: another colour, or the theme's ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Follows {
    Colour(Rgb),
    Ink,
}

impl Follows {
    /// What a colour that may itself be unset (Ink) shows as.
    pub(crate) fn of(c: Option<Rgb>) -> Follows {
        c.map_or(Follows::Ink, Follows::Colour)
    }

    /// As it shows now, in the theme in use (`dark`).
    fn shown(self, dark: bool) -> Color32 {
        match self {
            Follows::Colour(c) => to_color32(c),
            Follows::Ink => ink(dark),
        }
    }
}

/// How many recent picks the picker keeps.
const RECENT: usize = 11;
/// A swatch in the picker's grid, and the gap between two.
const CELL: f32 = 18.0;
const CELL_GAP: f32 = 4.0;
/// Swatches in a row of the grid (a Tailwind family's eleven shades).
const PER_ROW: usize = 11;
/// The picker's width: the unset swatch's column, then the grid and room for its scroll bar.
const WIDTH: f32 =
    CELL + 8.0 + PER_ROW as f32 * (CELL + CELL_GAP) - CELL_GAP + crate::theme::SCROLL_GUTTER;

/// Where the open drawing's colours are left for the pickers each pass.
pub(crate) fn document_colours_id() -> egui::Id {
    egui::Id::new("colour_picker_document")
}

/// Set by an open picker every pass (so the next pass brings the colours up to date before
/// it is drawn); taken by the app.
fn document_colours_wanted_id() -> egui::Id {
    egui::Id::new("colour_picker_document_wanted")
}

/// The open drawing's colours as left for the pickers: `fresh` is false when, at the moment
/// they were offered, the drawing had changed since they were worked out.
#[derive(Clone, Debug, Default)]
pub(crate) struct Offered {
    pub fresh: bool,
    pub colours: Vec<[u8; 3]>,
}

/// Leave the drawing's colours for this pass's pickers.
pub(crate) fn offer_document_colours(ctx: &egui::Context, fresh: bool, colours: Vec<[u8; 3]>) {
    ctx.data_mut(|d| d.insert_temp(document_colours_id(), Offered { fresh, colours }));
}

/// True (once) when a picker was open since last asked: the drawing's colours are wanted.
pub(crate) fn document_colours_wanted(ctx: &egui::Context) -> bool {
    take::<bool>(ctx, document_colours_wanted_id()).unwrap_or(false)
}

/// The drawing's colours for an open picker, which asks for them every pass so the next one
/// starts up to date. Whether they are stale is decided once, when the app offers them at the
/// top of the pass: offered stale (the picker just opened on colours from before the last
/// change) makes this pass run again (its output thrown away). A change made later in the same
/// pass, by a widget drawn before or after the picker, is not seen here: the picker shows the
/// colours from the top of the pass for that one frame, and the next pass has the new ones.
fn document_colours(ctx: &egui::Context) -> Vec<[u8; 3]> {
    let Some(offered) = ctx.data(|d| d.get_temp::<Offered>(document_colours_id())) else {
        return Vec::new();
    };
    ctx.data_mut(|d| d.insert_temp(document_colours_wanted_id(), true));
    if !offered.fresh {
        ctx.request_discard("the drawing's colours, for an open colour picker");
        // (If this pass can't be run again, the next frame has them.)
        ctx.request_repaint();
    }
    offered.colours
}

pub(crate) fn to_color32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0[0], c.0[1], c.0[2])
}

pub(crate) fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.0[0], c.0[1], c.0[2])
}

/// Ink, as it shows in the theme in use (`dark`) and on paper.
pub(crate) fn ink_tip(dark: bool) -> &'static str {
    if dark {
        "Ink: white on the dark canvas, black on paper and in print"
    } else {
        "Ink: black on the canvas, on paper and in print"
    }
}

pub(crate) fn parse_hex(text: &str) -> Option<Rgb> {
    let t = text.trim().trim_start_matches('#');
    if !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let t = match t.len() {
        // #abc → #aabbcc
        3 => t.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => t.to_owned(),
        _ => return None,
    };
    let byte = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
    Some(Rgb([byte(0)?, byte(2)?, byte(4)?]))
}

/// The theme's ink as shown now.
pub(crate) fn ink(dark: bool) -> Color32 {
    if dark {
        Color32::from_gray(0xe6)
    } else {
        Color32::from_gray(0x20)
    }
}

/// Paint a swatch: the colour, or for Ink a square split white / black corner to corner,
/// or for a named fallback what it follows (`fallback`: a colour, or Ink split as above) with
/// a small link in its corner, or, when that isn't known (several picks following different
/// colours), a neutral square crossed by a fine line.
/// A hairline edge keeps white and black swatches visible on either theme.
pub(crate) fn paint_swatch(
    painter: &egui::Painter,
    rect: Rect,
    value: Option<Rgb>,
    unset: Unset,
    fallback: Option<Follows>,
    dark: bool,
) {
    let radius = 3;
    let edge = if dark {
        Color32::from_white_alpha(70)
    } else {
        Color32::from_black_alpha(60)
    };
    let paint_ink = || {
        painter.rect_filled(rect, radius, Color32::from_gray(0x16));
        let r = rect.shrink(0.5);
        painter.add(egui::Shape::convex_polygon(
            vec![r.left_top(), r.right_top(), r.left_bottom()],
            Color32::from_gray(0xf2),
            Stroke::NONE,
        ));
    };
    match (value, unset, fallback) {
        (Some(c), _, _) => {
            painter.rect_filled(rect, radius, to_color32(c));
        }
        (None, Unset::Ink, _) | (None, Unset::Named(_), Some(Follows::Ink)) => paint_ink(),
        (None, Unset::Named(_), Some(Follows::Colour(c))) => {
            painter.rect_filled(rect, radius, to_color32(c));
        }
        (None, Unset::Named(_), None) => {
            let (fill, slash) = if dark {
                (Color32::from_gray(0x3a), Color32::from_gray(0xa0))
            } else {
                (Color32::from_gray(0xd8), Color32::from_gray(0x60))
            };
            painter.rect_filled(rect, radius, fill);
            let r = rect.shrink(2.5);
            painter.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.2, slash));
        }
    }
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    if value.is_none() && matches!(unset, Unset::Named(_)) && fallback.is_some() {
        link_mark(painter, rect, dark);
    }
}

/// A swatch that follows another colour: a small chain link in its corner.
fn link_mark(painter: &egui::Painter, r: Rect, dark: bool) {
    let c = r.right_bottom() - vec2(3.0, 3.0);
    let (bg, fg) = if dark {
        (Color32::from_gray(0x1e), Color32::from_gray(0xd0))
    } else {
        (Color32::from_gray(0xf4), Color32::from_gray(0x40))
    };
    painter.circle_filled(c, 3.6, bg);
    for dx in [-1.2, 1.2] {
        painter.circle_stroke(c + vec2(dx, 0.0), 1.5, Stroke::new(0.9, fg));
    }
}

/// A colour control filling `width`: its swatch and its hex (or what it falls back to), one
/// click opening the picker. `name` says what it colours, read out with its colour as the
/// value (not the row's own label, which would name two controls alike). `fallback` is the
/// colour an unset value shows as, when known. Returns a new colour when one is picked
/// (`Some(None)`: back to unset).
pub(crate) fn colour_button(
    ui: &mut egui::Ui,
    name: &str,
    value: Option<Rgb>,
    unset: Unset,
    fallback: Option<Follows>,
    dark: bool,
    width: f32,
) -> Option<Option<Rgb>> {
    let height = ui.spacing().interact_size.y;
    let (rect, response) =
        ui.allocate_exact_size(vec2(width.max(60.0), height), egui::Sense::click());
    let visuals = ui.style().interact(&response);
    ui.painter().rect(
        rect,
        crate::theme::radius::CONTROL,
        visuals.weak_bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let swatch = Rect::from_center_size(
        Pos2::new(rect.left() + 4.0 + 7.0, rect.center().y),
        vec2(14.0, 14.0),
    );
    paint_swatch(ui.painter(), swatch, value, unset, fallback, dark);
    let text = value.map_or_else(|| unset.name().to_owned(), hex);
    // Unset, it is read out with what it shows as: "By layer, #E5484D".
    let follows = match (value, unset, fallback) {
        (None, Unset::Named(_), Some(Follows::Colour(c))) => Some(hex(c)),
        (None, Unset::Named(_), Some(Follows::Ink)) => Some("Ink".to_owned()),
        _ => None,
    };
    let spoken = follows
        .as_ref()
        .map_or_else(|| text.clone(), |f| format!("{text}, {f}"));
    let color = if value.is_some() {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().text(
        Pos2::new(swatch.right() + 7.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::TextStyle::Body.resolve(ui.style()),
        color,
    );
    let tip = match (value, follows) {
        (Some(c), _) => format!("{} · click to change", hex(c)),
        (None, Some(f)) => format!("{}: {f} for now · click to change", unset.name()),
        (None, None) => unset.tip(dark),
    };
    let response = response.on_hover_text(tip);
    response.widget_info(|| labeled_with_value(egui::WidgetType::ColorButton, name, &spoken));
    colour_popup(ui, &response, value, unset, fallback, dark)
}

/// A control's accessible name (`label`, what it is for) and the value it holds (`value`),
/// read out together.
pub(crate) fn labeled_with_value(
    typ: egui::WidgetType,
    label: &str,
    value: &str,
) -> egui::WidgetInfo {
    let mut info = egui::WidgetInfo::labeled(typ, true, label);
    info.current_text_value = Some(value.to_owned());
    info
}

pub(crate) use picker::colour_popup;
pub(crate) use prefs::{load as load_prefs, save as save_prefs};

fn rgb_of(c: Color32) -> Rgb {
    Rgb([c.r(), c.g(), c.b()])
}

/// Remove and return what is kept under `id`.
fn take<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, id: egui::Id) -> Option<T> {
    ctx.data_mut(|d| {
        let v = d.get_temp::<T>(id);
        d.remove::<T>(id);
        v
    })
}

#[cfg(test)]
mod tests {
    use super::models::Model;
    use super::prefs::{self, GroupKey};
    use super::*;

    #[test]
    fn hex_takes_what_people_paste() {
        assert_eq!(parse_hex("#D04040"), Some(Rgb([0xd0, 0x40, 0x40])));
        assert_eq!(parse_hex("d04040"), Some(Rgb([0xd0, 0x40, 0x40])));
        assert_eq!(parse_hex(" #abc "), Some(Rgb([0xaa, 0xbb, 0xcc])));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(hex(Rgb([0x0a, 0xb0, 0xff])), "#0AB0FF");
        // Six bytes that aren't six characters: no colour, and no panic.
        assert_eq!(parse_hex("1€23"), None);
        assert_eq!(parse_hex("aéabc"), None);
        assert_eq!(parse_hex("#ééé"), None);
    }

    #[test]
    fn ink_is_said_as_it_shows_in_each_theme() {
        let dark = Unset::Ink.tip(true);
        let light = Unset::Ink.tip(false);
        assert!(dark.contains("white"), "{dark}");
        assert!(!light.contains("white"), "{light}");
        assert!(light.contains("black on the canvas"), "{light}");
    }

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    /// A colour control and every colour it gave.
    struct Picker {
        value: Option<Rgb>,
        fallback: Option<Follows>,
        picks: Vec<Option<Rgb>>,
    }

    fn picker(value: Option<Rgb>, fallback: Option<Follows>) -> Harness<'static, Picker> {
        picker_in(value, fallback, Model::Rgb)
    }

    /// The picker, its sliders in `model`, with the user's picker settings as new.
    fn picker_in(
        value: Option<Rgb>,
        fallback: Option<Follows>,
        model: Model,
    ) -> Harness<'static, Picker> {
        prefs::with(|p| {
            *p = prefs::Prefs::default();
            p.model = model;
        });
        let mut h = Harness::builder().with_size([520.0, 720.0]).build_ui_state(
            |ui, p: &mut Picker| {
                let unset = Unset::Named("By layer");
                if let Some(c) =
                    colour_button(ui, "Stroke color", p.value, unset, p.fallback, true, 120.0)
                {
                    p.value = c;
                    p.picks.push(c);
                }
            },
            Picker {
                value,
                fallback,
                picks: Vec::new(),
            },
        );
        crate::theme::install_fonts(&h.ctx);
        h.run();
        h
    }

    fn open(h: &mut Harness<'static, Picker>) {
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run();
        h.run();
    }

    fn click_label(h: &mut Harness<'static, Picker>, label: &str) {
        h.get_by_label(label).click();
        h.run();
        h.run();
    }

    /// A channel's number field (`short`: "R", "H", "C"…): where it is and its value.
    fn number(h: &Harness<'static, Picker>, short: &str) -> (Pos2, f64) {
        let n = h
            .get_all_by_role(egui::accesskit::Role::SpinButton)
            .find(|n| n.accesskit_node().label().as_deref() == Some(short))
            .unwrap_or_else(|| panic!("the {short} number"));
        let value = n.accesskit_node().numeric_value().unwrap_or_default();
        (n.rect().center(), value)
    }

    /// A channel's slider (by its name): where its track is.
    fn slider(h: &Harness<'static, Picker>, name: &str) -> egui::Rect {
        h.get_all_by_role(egui::accesskit::Role::Slider)
            .find(|n| n.accesskit_node().label().as_deref() == Some(name))
            .unwrap_or_else(|| panic!("the {name} slider"))
            .rect()
    }

    fn recent() -> Vec<[u8; 3]> {
        prefs::with(|p| p.recent.clone())
    }

    fn press(h: &mut Harness<'static, Picker>, at: Pos2, pressed: bool) {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
    }

    fn close(h: &mut Harness<'static, Picker>) {
        press(h, egui::pos2(510.0, 710.0), true);
        press(h, egui::pos2(510.0, 710.0), false);
        h.run();
    }

    fn type_text(h: &mut Harness<'static, Picker>, text: &str) {
        for c in text.chars() {
            h.event(egui::Event::Text(c.to_string()));
            h.run();
        }
    }

    /// Click a channel's number, type `text` over it and press Enter.
    fn type_number(h: &mut Harness<'static, Picker>, short: &str, text: &str) {
        let (at, _) = number(h, short);
        press(h, at, true);
        press(h, at, false);
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        type_text(h, text);
        h.key_press(egui::Key::Enter);
        h.run();
        h.run();
    }

    #[test]
    fn a_slider_drag_is_one_pick_and_one_recent_colour() {
        let mut h = picker(Some(Rgb([0x40, 0x40, 0x40])), None);
        open(&mut h);
        let track = slider(&h, "Red");
        let at = egui::pos2(track.left() + 20.0, track.center().y);
        h.hover_at(at);
        h.run();
        press(&mut h, at, true);
        for i in 1..=12 {
            h.event(egui::Event::PointerMoved(
                at + egui::vec2(8.0 * i as f32, 0.0),
            ));
            h.run();
        }
        assert!(
            h.state().picks.is_empty(),
            "nothing picked while the drag goes on"
        );
        press(&mut h, at + egui::vec2(96.0, 0.0), false);
        h.run();
        let picks = h.state().picks.clone();
        assert_eq!(picks.len(), 1, "one pick for the drag: {picks:?}");
        let c = picks[0].unwrap().0;
        assert!(c[0] > 0x40, "the drag raised red: {c:?}");
        assert_eq!([c[1], c[2]], [0x40, 0x40], "and left green and blue");
        // Closed: the colour it closed on is the one recent colour.
        close(&mut h);
        assert_eq!(recent(), vec![h.state().value.unwrap().0]);
    }

    #[test]
    fn a_number_typed_picks_when_entered() {
        let mut h = picker_in(Some(Rgb([0x40, 0x40, 0x40])), None, Model::Hsl);
        open(&mut h);
        let (at, before) = number(&h, "L");
        assert!(
            (before - 25.1).abs() < 0.5,
            "#404040 is 25% light: {before}"
        );
        press(&mut h, at, true);
        press(&mut h, at, false);
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        type_text(&mut h, "50");
        assert!(h.state().picks.is_empty(), "nothing picked while typing");
        h.key_press(egui::Key::Enter);
        h.run();
        h.run();
        assert_eq!(h.state().picks, vec![Some(Rgb([0x80, 0x80, 0x80]))]);
        assert!((number(&h, "L").1 - 50.0).abs() < 1e-6);
    }

    #[test]
    fn hue_is_typed_and_kept_through_grey() {
        // A red at full saturation, its hue typed as 240: blue.
        let mut h = picker_in(Some(Rgb([0xff, 0, 0])), None, Model::Hsl);
        open(&mut h);
        type_number(&mut h, "H", "240");
        assert_eq!(h.state().value, Some(Rgb([0, 0, 0xff])));
        // Saturation to 0 (grey) and back: the hue is still 240, not reset to red.
        type_number(&mut h, "S", "0");
        assert_eq!(h.state().value, Some(Rgb([0x80, 0x80, 0x80])));
        type_number(&mut h, "S", "100");
        assert_eq!(h.state().value, Some(Rgb([0, 0, 0xff])));
    }

    #[test]
    fn switching_models_shows_the_same_colour_in_each() {
        let mut h = picker_in(Some(Rgb([0xff, 0, 0])), None, Model::Rgb);
        open(&mut h);
        assert_eq!(number(&h, "R").1, 255.0);
        click_label(&mut h, "HSL");
        assert_eq!(prefs::with(|p| p.model), Model::Hsl, "kept for next time");
        assert_eq!(number(&h, "H").1, 0.0);
        assert_eq!(number(&h, "S").1, 100.0);
        assert_eq!(number(&h, "L").1, 50.0);
        click_label(&mut h, "OKLCH");
        let l = number(&h, "L").1;
        let c = number(&h, "C").1;
        assert!((l - 62.8).abs() < 0.1, "{l}");
        assert!((c - 0.258).abs() < 0.001, "{c}");
        assert!(h.state().picks.is_empty(), "a model is a view, not a pick");
        // Lightness typed in OKLCH changes the colour and keeps its hue.
        type_number(&mut h, "L", "40");
        let picked = h.state().value.unwrap();
        let back = Model::Oklch.values_of(picked.0);
        assert!((back[0] - 40.0).abs() < 0.6, "{back:?}");
        assert!((back[2] - 29.2).abs() < 3.0, "the hue kept: {back:?}");
    }

    #[test]
    fn hex_six_digits_pick_as_typed_three_when_entered() {
        let mut h = picker(None, None);
        open(&mut h);
        h.get_by_role(egui::accesskit::Role::TextInput).click();
        h.run();
        type_text(&mut h, "#abcdef");
        assert_eq!(
            h.state().picks,
            vec![Some(Rgb([0xab, 0xcd, 0xef]))],
            "not #AABBCC on the way"
        );
        // The sliders follow.
        assert_eq!(number(&h, "R").1, f64::from(0xab));
        for _ in 0..7 {
            h.key_press(egui::Key::Backspace);
            h.run();
        }
        type_text(&mut h, "#fff");
        assert_eq!(h.state().picks.len(), 1, "three digits wait for Enter");
        h.key_press(egui::Key::Enter);
        h.run();
        h.run();
        assert_eq!(h.state().picks.last(), Some(&Some(Rgb([0xff; 3]))));
        assert_eq!(h.state().picks.len(), 2);
        // Closed on white: only it is kept among the recent colours.
        assert_eq!(recent(), vec![[0xff; 3]]);
    }

    #[test]
    fn escape_takes_back_three_hex_digits_not_yet_entered() {
        let mut h = picker(Some(Rgb([0xd0, 0x40, 0x40])), None);
        open(&mut h);
        let field = h.get_by_role(egui::accesskit::Role::TextInput);
        field.click();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        type_text(&mut h, "#abc");
        h.key_press(egui::Key::Escape);
        h.run();
        h.run();
        assert!(h.state().picks.is_empty(), "{:?}", h.state().picks);
        assert_eq!(h.state().value, Some(Rgb([0xd0, 0x40, 0x40])));
    }

    #[test]
    fn a_colour_well_says_what_it_colours_and_its_colour() {
        let h = picker(Some(Rgb([0xff, 0, 0])), None);
        let well = h.get_by_role(egui::accesskit::Role::ColorWell);
        assert_eq!(
            well.accesskit_node().label().as_deref(),
            Some("Stroke color")
        );
        assert_eq!(well.accesskit_node().value().as_deref(), Some("#FF0000"));
        // Unset, it says what it shows as, when that is one colour.
        let h = picker(None, Some(Follows::Ink));
        let well = h.get_by_role(egui::accesskit::Role::ColorWell);
        assert_eq!(
            well.accesskit_node().value().as_deref(),
            Some("By layer, Ink")
        );
        let h = picker(None, Some(Follows::Colour(Rgb([0xe5, 0x48, 0x4d]))));
        let well = h.get_by_role(egui::accesskit::Role::ColorWell);
        assert_eq!(
            well.accesskit_node().value().as_deref(),
            Some("By layer, #E5484D")
        );
        let h = picker(None, None);
        let well = h.get_by_role(egui::accesskit::Role::ColorWell);
        assert_eq!(well.accesskit_node().value().as_deref(), Some("By layer"));
    }

    #[test]
    fn hex_follows_the_colour_when_it_changes_elsewhere() {
        let mut h = picker(Some(Rgb([0xd0, 0x40, 0x40])), None);
        open(&mut h);
        let shown = |h: &Harness<'static, Picker>| {
            h.get_by_role(egui::accesskit::Role::TextInput)
                .accesskit_node()
                .value()
                .unwrap_or_default()
        };
        assert_eq!(shown(&h), "#D04040");
        // An undo changes the colour while the picker is open: hex and sliders follow.
        h.state_mut().value = Some(Rgb([0x00, 0x00, 0xff]));
        h.run();
        h.run();
        assert_eq!(shown(&h), "#0000FF");
        assert_eq!(number(&h, "B").1, 255.0);
    }

    #[test]
    fn the_unset_swatch_leads_every_group_and_picks_unset() {
        let mut h = picker(Some(Rgb([0xd0, 0x40, 0x40])), Some(Follows::Ink));
        open(&mut h);
        for group in ["Tailwind", "AutoCAD index", "Recent"] {
            click_label(&mut h, "Swatch group");
            click_label(&mut h, group);
            assert!(h.query_by_label("By layer").is_some(), "in {group}");
        }
        click_label(&mut h, "By layer");
        assert_eq!(h.state().picks, vec![None]);
    }

    #[test]
    fn a_swatch_of_a_standard_set_picks_its_colour() {
        let mut h = picker(None, None);
        open(&mut h);
        click_label(&mut h, "Swatch group");
        click_label(&mut h, "Tailwind");
        assert_eq!(
            prefs::with(|p| p.group.clone()),
            GroupKey::Builtin("Tailwind".into())
        );
        click_label(&mut h, "slate-500 #64748B");
        assert_eq!(h.state().picks, vec![Some(Rgb([0x64, 0x74, 0x8b]))]);
    }

    #[test]
    fn plus_keeps_the_colour_in_a_group_of_ones_own() {
        let mut h = picker(Some(Rgb([0x12, 0x34, 0x56])), None);
        open(&mut h);
        // From another group, "+" makes the first group of one's own and shows it.
        click_label(&mut h, "Add to group");
        assert_eq!(
            prefs::with(|p| p.user.clone()),
            vec![prefs::UserGroup {
                name: prefs::FIRST_GROUP.into(),
                colours: vec![[0x12, 0x34, 0x56]],
            }]
        );
        assert!(h.query_by_label("#123456").is_some(), "shown in the group");
        // Another colour, added to the group shown; the same one again is kept once.
        h.state_mut().value = Some(Rgb([0xab, 0xcd, 0xef]));
        h.run();
        h.run();
        click_label(&mut h, "Add to group");
        click_label(&mut h, "Add to group");
        assert_eq!(
            prefs::with(|p| p.user[0].colours.clone()),
            vec![[0x12, 0x34, 0x56], [0xab, 0xcd, 0xef]]
        );
        // It is kept with the user's settings.
        let text = prefs::with(|p| p.to_text());
        assert!(text.contains("user My colors\t#123456 #ABCDEF"), "{text}");
        // A right-click takes one out.
        h.get_by_label("#ABCDEF").click_secondary();
        h.run();
        h.run();
        assert_eq!(
            prefs::with(|p| p.user[0].colours.clone()),
            vec![[0x12, 0x34, 0x56]]
        );
        // A click on one picks it and closes the picker.
        click_label(&mut h, "#123456");
        assert_eq!(h.state().value, Some(Rgb([0x12, 0x34, 0x56])));
        assert!(h.query_by_label("Add to group").is_none());
        // Opened again, it shows the same group.
        open(&mut h);
        assert!(h.query_by_label("#123456").is_some());
    }

    #[test]
    fn a_new_group_is_named_and_can_be_renamed() {
        let mut h = picker(Some(Rgb([1, 2, 3])), None);
        open(&mut h);
        click_label(&mut h, "Swatch group");
        click_label(&mut h, "New group");
        assert_eq!(
            prefs::with(|p| p.group.clone()),
            GroupKey::User("My colors".into())
        );
        h.get_by_label("Group name").click();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        type_text(&mut h, "Brand");
        assert_eq!(
            prefs::with(|p| p.group.clone()),
            GroupKey::User("Brand".into())
        );
        assert_eq!(prefs::with(|p| p.user[0].name.clone()), "Brand");
    }

    #[test]
    fn the_preview_takes_back_the_colour_it_opened_on() {
        let mut h = picker(Some(Rgb([0xd0, 0x40, 0x40])), None);
        open(&mut h);
        assert!(
            h.query_by_label("Back to #D04040").is_none(),
            "nothing to go back to"
        );
        h.get_by_role(egui::accesskit::Role::TextInput).click();
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        type_text(&mut h, "#00ff00");
        assert_eq!(h.state().value, Some(Rgb([0, 0xff, 0])));
        click_label(&mut h, "Back to #D04040");
        assert_eq!(h.state().value, Some(Rgb([0xd0, 0x40, 0x40])));
    }

    #[test]
    fn the_eyedropper_takes_the_colour_under_the_click() {
        let mut h = picker(Some(Rgb([0, 0, 0])), None);
        open(&mut h);
        click_label(&mut h, "Eyedropper");
        // The window's pixels, as the screenshot it asked for brings them: a green square
        // at (300, 600) to (340, 640) points.
        let ppp = h.ctx.pixels_per_point();
        let size = h.ctx.content_rect().size() * ppp;
        let [w, hgt] = [size.x as usize, size.y as usize];
        let mut image = egui::ColorImage::filled([w, hgt], Color32::from_gray(0x20));
        for y in (600.0 * ppp) as usize..(640.0 * ppp) as usize {
            for x in (300.0 * ppp) as usize..(340.0 * ppp) as usize {
                image.pixels[y * w + x] = Color32::from_rgb(0x22, 0xc5, 0x5e);
            }
        }
        h.event(egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            user_data: egui::UserData::new(picker::DropperShot),
            image: std::sync::Arc::new(image),
        });
        h.run();
        let at = egui::pos2(320.0, 620.0);
        h.hover_at(at);
        h.run();
        press(&mut h, at, true);
        press(&mut h, at, false);
        h.run();
        assert_eq!(h.state().picks, vec![Some(Rgb([0x22, 0xc5, 0x5e]))]);
        assert!(
            h.query_by_label("Eyedropper").is_some(),
            "the picker stays open after the click outside it"
        );
    }

    #[test]
    fn sampling_reads_physical_pixels() {
        let mut image = egui::ColorImage::filled([4, 4], Color32::BLACK);
        image.pixels[2 * 4 + 3] = Color32::from_rgb(1, 2, 3);
        assert_eq!(
            picker::sample(&image, egui::pos2(1.5, 1.0), 2.0),
            Some([1, 2, 3])
        );
        assert_eq!(picker::sample(&image, egui::pos2(9.0, 1.0), 2.0), None);
    }

    /// A drawing's colours, kept as the app keeps them: worked out only when a picker asks.
    struct Drawing {
        colours: Vec<[u8; 3]>,
        revision: u32,
        made_at: Option<u32>,
        made: Vec<[u8; 3]>,
    }

    #[test]
    fn an_open_picker_shows_the_drawings_colours_as_they_are_this_frame() {
        prefs::with(|p| *p = prefs::Prefs::default());
        let mut h = Harness::builder().with_size([520.0, 720.0]).build_ui_state(
            |ui, d: &mut Drawing| {
                if document_colours_wanted(ui.ctx()) {
                    d.made_at = Some(d.revision);
                    d.made = d.colours.clone();
                }
                offer_document_colours(ui.ctx(), d.made_at == Some(d.revision), d.made.clone());
                let _ = colour_button(ui, "Stroke color", None, Unset::Ink, None, true, 120.0);
            },
            Drawing {
                colours: vec![[0x12, 0x34, 0x56]],
                revision: 0,
                made_at: None,
                made: Vec::new(),
            },
        );
        crate::theme::install_fonts(&h.ctx);
        h.run();
        assert_eq!(
            h.state().made_at,
            None,
            "nothing worked out with no picker open"
        );
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run();
        assert!(h.query_by_label("#123456").is_some());
        // The drawing changes (an undo) while the picker is open: the very next frame shows
        // its colours, not the last ones, worked out before the picker is drawn, so the pass
        // isn't run twice (a drag's every frame would otherwise run the whole app twice).
        let reruns =
            |h: &Harness<'_, Drawing>| h.ctx.cumulative_pass_nr() - h.ctx.cumulative_frame_nr();
        let before = reruns(&h);
        h.state_mut().colours = vec![[0x65, 0x43, 0x21]];
        h.state_mut().revision += 1;
        h.step();
        assert!(
            h.query_by_label("#654321").is_some(),
            "this frame's colours"
        );
        assert!(h.query_by_label("#123456").is_none());
        assert_eq!(reruns(&h), before, "no pass run again");
    }

    #[test]
    fn an_unset_colour_opens_the_sliders_at_what_it_shows() {
        let mut h = picker(None, Some(Follows::Colour(Rgb([0xc8, 0x20, 0x20]))));
        open(&mut h);
        assert_eq!(number(&h, "R").1, f64::from(0xc8), "at the fallback colour");
    }
}
