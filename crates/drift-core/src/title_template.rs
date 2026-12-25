//! Title block templates (#445): a title block as data rather than one of the built-in
//! styles. A template has a border and a block of a set height along the border's bottom:
//! a fixed width in the bottom-right corner, or stretched across the whole border, as a strip.
//! In it are lines, boxes, fills, texts, fields, cells and a logo box. Texts and fields name the
//! sheet's fields with `{tokens}` ([`TOKENS`]), filled in when the sheet is drawn;
//! `{company|Title}` gives `Title` when the company is empty.
//!
//! A strip is laid out at its design width (`size.x`); on wider or narrower paper each item
//! keeps to the side it is [pinned](Pin) to, stretches with the strip, or scales with it, and
//! one given a `min_width` is left out on narrower paper.
//!
//! A sheet carries its own copy (see [`Sheet::template`](crate::Sheet::template)), so a
//! drawing opens the same anywhere. The logo itself stays the drawing's (one per drawing,
//! beside the other title block settings); a template only says where it goes.

pub mod edit;

use glam::DVec2;

use crate::Rgb;
use crate::sheets::TitleBlock;
use crate::texts::TextAlign;

/// The fields a template's texts can name, as `{token}`, and what each is.
pub const TOKENS: [(&str, &str); 22] = [
    (
        "title",
        "The sheet's title (the project's name, else the sheet's)",
    ),
    ("name", "The sheet's own name"),
    ("number", "The drawing number"),
    (
        "company",
        "The company (the project's, if the sheet has none)",
    ),
    ("author", "Drawn by"),
    ("checked", "Checked by"),
    ("date", "The date"),
    ("material", "The material"),
    ("status", "What the sheet is issued for"),
    ("project", "The project's name"),
    ("project_number", "The project number"),
    ("client", "The client"),
    ("address", "The project's address"),
    ("rev", "The latest revision (- with none)"),
    ("rev_date", "The latest revision's date"),
    ("rev_description", "The latest revision's description"),
    ("scale", "The views' scale"),
    ("sheet", "This sheet's place: 2 / 5"),
    ("sheet_no", "This sheet's number, two digits: 02"),
    ("sheets", "How many sheets, two digits: 05"),
    ("size", "The paper's size letter (A, B, ... or A3)"),
    ("paper", "The paper's size (A3, ANSI B)"),
];

/// The border a template draws round the paper, and where it sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemplateBorder {
    /// The left margin (mm): ISO leaves 20 for filing.
    pub left: f64,
    /// The other three margins (mm).
    pub margin: f64,
    /// Centring marks at the middle of each side.
    pub marks: bool,
    /// The border's pen width (mm).
    pub pen: f64,
    /// Its colour; `None` for black.
    pub color: Option<Rgb>,
}

/// How a strip's item keeps its place when the strip is wider or narrower than it was laid
/// out (a corner block keeps its width, so there it changes nothing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pin {
    /// The same distance from the strip's left end.
    #[default]
    Left,
    /// The same distance from its right end.
    Right,
    /// Its left side from the left end, its right side (and a text's width) from the right:
    /// it grows with the strip.
    Stretch,
    /// In proportion to the strip's width.
    Scale,
}

impl Pin {
    pub const ALL: [Pin; 4] = [Pin::Left, Pin::Right, Pin::Stretch, Pin::Scale];

    pub fn key(self) -> &'static str {
        match self {
            Pin::Left => "left",
            Pin::Right => "right",
            Pin::Stretch => "stretch",
            Pin::Scale => "scale",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == s)
    }
}

/// How the revision table is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RevisionTable {
    /// Ruled boxes, headings in sentence case (ISO).
    #[default]
    Boxed,
    /// Ruled boxes, headings in capitals (ASME).
    BoxedCaps,
    /// Hairlines between rows under small tracked headings, as the modern sheet has.
    Hairline,
}

impl RevisionTable {
    pub const ALL: [RevisionTable; 3] = [
        RevisionTable::Boxed,
        RevisionTable::BoxedCaps,
        RevisionTable::Hairline,
    ];

    pub fn key(self) -> &'static str {
        match self {
            RevisionTable::Boxed => "boxed",
            RevisionTable::BoxedCaps => "caps",
            RevisionTable::Hairline => "hairline",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == s)
    }
}

/// How a text is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextLook {
    pub bold: bool,
    /// Set in capitals.
    pub caps: bool,
    /// Extra space after each letter, as a fraction of its height (0.16 opens small capitals).
    pub tracking: f64,
    /// Its colour; `None` for black.
    pub color: Option<Rgb>,
}

/// What an item draws. Places are in mm from the block's bottom-left corner.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateDraw {
    /// A line drawn with pen width `pen` (mm).
    Line {
        a: DVec2,
        b: DVec2,
        pen: f64,
        color: Option<Rgb>,
    },
    /// A box.
    Rect {
        min: DVec2,
        max: DVec2,
        pen: f64,
        color: Option<Rgb>,
    },
    /// A solid box: a band of colour, or a black square to reverse type out of.
    Fill { min: DVec2, max: DVec2, color: Rgb },
    /// Text whose `{tokens}` are filled in: its baseline start (or middle, or end) at `at`,
    /// `height` its cap height. With a `width` it is set smaller, then cut short, to fit.
    Text {
        at: DVec2,
        height: f64,
        align: TextAlign,
        look: TextLook,
        width: Option<f64>,
        text: String,
    },
    /// A field as the modern sheet sets one: a small tracked `label` in capitals over its
    /// `value`, the value's baseline at `at`, `size` its cap height, fitted to `width`. No box.
    /// A value that is one token can be typed in place.
    Field {
        at: DVec2,
        label: String,
        value: String,
        size: f64,
        width: f64,
        look: TextLook,
        /// The label's colour; `None` for grey.
        label_color: Option<Rgb>,
    },
    /// A boxed cell: a small `label` at its top left and `value` below it, the value at most
    /// `size` high. Both may hold tokens; a value that is one token can be typed in place.
    Cell {
        min: DVec2,
        max: DVec2,
        label: String,
        value: String,
        size: f64,
    },
    /// A place a click takes for typing field `field` (a token's name), with no drawing of its
    /// own: for a field set inside another's text. `at` is where its text starts, `height`
    /// its cap height.
    Spot {
        field: String,
        min: DVec2,
        max: DVec2,
        at: DVec2,
        height: f64,
    },
    /// Where the drawing's logo goes: as large as fits, against the box's right side (left,
    /// with `left`).
    Logo { min: DVec2, max: DVec2, left: bool },
}

/// One thing in a template's block.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateItem {
    pub draw: TemplateDraw,
    /// How it keeps its place in a strip.
    pub pin: Pin,
    /// Left out where the block is narrower than this (mm); 0 for always.
    pub min_width: f64,
    /// Left out where the block is this wide or wider (mm); 0 for never: with `min_width`, a
    /// band of widths it is drawn in (a title that takes the room groups left out leave).
    pub max_width: f64,
    /// Drawn only when the drawing has a logo (`Some(true)`) or only when it has none
    /// (`Some(false)`): a title that moves over to make room for one.
    pub logo: Option<bool>,
}

impl TemplateItem {
    /// `draw`, pinned to the left, always drawn.
    pub fn new(draw: TemplateDraw) -> Self {
        Self {
            draw,
            pin: Pin::Left,
            min_width: 0.0,
            max_width: 0.0,
            logo: None,
        }
    }

    /// Left out where the block is `max_width` wide or wider.
    pub fn until_width(mut self, max_width: f64) -> Self {
        self.max_width = max_width;
        self
    }

    /// Drawn only with a logo (`true`) or only without one.
    pub fn with_logo(mut self, logo: bool) -> Self {
        self.logo = Some(logo);
        self
    }

    /// Whether it is drawn in a block `width` wide, the drawing having a logo or not.
    pub fn shown(&self, width: f64, has_logo: bool) -> bool {
        width + 1e-9 >= self.min_width
            && (self.max_width <= 0.0 || width + 1e-9 < self.max_width)
            && self.logo.is_none_or(|l| l == has_logo)
    }

    pub fn pinned(mut self, pin: Pin) -> Self {
        self.pin = pin;
        self
    }

    pub fn from_width(mut self, min_width: f64) -> Self {
        self.min_width = min_width;
        self
    }

    /// The texts it fills in (label and value, or text).
    pub fn texts(&self) -> Vec<&str> {
        match &self.draw {
            TemplateDraw::Text { text, .. } => vec![text],
            TemplateDraw::Field { label, value, .. } | TemplateDraw::Cell { label, value, .. } => {
                vec![label, value]
            }
            _ => Vec::new(),
        }
    }

    /// What it draws, laid out in a block `width` wide that was designed `design` wide.
    pub fn placed(&self, design: f64, width: f64) -> TemplateDraw {
        let delta = width - design;
        let k = if design > 0.0 { width / design } else { 1.0 };
        let x = |x: f64, far: bool| match self.pin {
            Pin::Left => x,
            Pin::Right => x + delta,
            Pin::Stretch if far => x + delta,
            Pin::Stretch => x,
            Pin::Scale => x * k,
        };
        let p = |v: DVec2, far: bool| DVec2::new(x(v.x, far), v.y);
        let grown = |w: f64| match self.pin {
            Pin::Stretch => (w + delta).max(0.0),
            Pin::Scale => w * k,
            _ => w,
        };
        let mut d = self.draw.clone();
        match &mut d {
            TemplateDraw::Line { a, b, .. } => {
                let far = a.x > b.x;
                *a = p(*a, far);
                *b = p(*b, !far);
            }
            TemplateDraw::Rect { min, max, .. }
            | TemplateDraw::Fill { min, max, .. }
            | TemplateDraw::Cell { min, max, .. }
            | TemplateDraw::Logo { min, max, .. } => {
                *min = p(*min, false);
                *max = p(*max, true);
            }
            TemplateDraw::Spot { min, max, at, .. } => {
                *min = p(*min, false);
                *max = p(*max, true);
                *at = p(*at, false);
            }
            TemplateDraw::Text {
                at, width, align, ..
            } => {
                // A text set from its end keeps to the far side when it stretches.
                *at = p(*at, *align == TextAlign::Right);
                *width = width.map(grown);
            }
            TemplateDraw::Field { at, width, .. } => {
                *at = p(*at, false);
                *width = grown(*width);
            }
        }
        d
    }
}

/// A title block template.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleBlockTemplate {
    pub name: String,
    /// The border, or none (blank paper less the printer's margin).
    pub border: Option<TemplateBorder>,
    /// The block's width and height (mm). A corner block keeps this width; a strip is as wide
    /// as the border and this is the width it was laid out at. Zero for no block.
    pub size: DVec2,
    /// A strip across the border's whole width, rather than a block in its corner.
    pub stretch: bool,
    /// What is drawn in the block, in drawing order, on a paper-coloured patch.
    pub items: Vec<TemplateItem>,
    /// How the revision table is drawn.
    pub revisions: RevisionTable,
}

impl TitleBlockTemplate {
    /// The built-in title block a sheet with this template keeps as well: what a Drift that
    /// doesn't know templates shows, and what tells a template still chosen from one that an
    /// older Drift changed (see [`Sheet::template`](crate::Sheet::template)).
    pub fn fallback(&self) -> TitleBlock {
        if self.border.is_some() {
            TitleBlock::Border
        } else {
            TitleBlock::None
        }
    }

    /// Whether it has a block (some width and height).
    pub fn has_block(&self) -> bool {
        self.size.x > 0.0 && self.size.y > 0.0
    }

    /// The tokens its texts name that Drift doesn't know, each once.
    /// (`custom`: the drawing's own fields.)
    pub fn unknown_tokens(&self, custom: &[crate::CustomField]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut look = |s: &str| {
            for t in tokens(s) {
                let known =
                    TOKENS.iter().any(|(k, _)| *k == t) || custom.iter().any(|f| f.name == t);
                if !known && !out.iter().any(|o| o == t) {
                    out.push(t.to_owned());
                }
            }
        };
        for item in &self.items {
            for t in item.texts() {
                look(t);
            }
            if let TemplateDraw::Spot { field, .. } = &item.draw {
                look(&format!("{{{field}}}"));
            }
        }
        out
    }
}

/// The names besides [`TOKENS`] and [`tags::TOKENS`](crate::tags::TOKENS) that a note reads
/// otherwise, or will.
const RESERVED: [&str; 6] = [
    "view",
    "view_scale",
    "view_number",
    "view_sheet",
    "room",
    "room_number",
];

/// How long a custom field's name can be.
pub const FIELD_NAME: usize = 40;

/// Why `name` can't be a new field of a drawing that has `custom`.
pub fn field_name_refusal(name: &str, custom: &[crate::CustomField]) -> Option<String> {
    let name = name.trim();
    let same = |k: &str| k.to_lowercase() == name.to_lowercase();
    if name.is_empty() {
        return Some("Type a name".into());
    }
    if name.contains(['{', '}', '|']) || name.chars().any(char::is_control) {
        return Some("A name can't have { } or |".into());
    }
    if name.chars().count() > FIELD_NAME {
        return Some(format!("A name can have {FIELD_NAME} letters"));
    }
    // (The sheet's fields in any case; the rest, which are plain words, as they are written.)
    if TOKENS.iter().any(|(k, _)| same(k))
        || RESERVED.contains(&name)
        || crate::tags::is_token(name)
    {
        return Some(format!("{{{name}}} is a name Drift uses"));
    }
    let there = custom.iter().find(|f| same(f.name.trim()))?;
    Some(format!("There is a {} field already", there.name))
}

/// The name of a `{token}`'s inside: `company` of `company|Title`.
fn token_name(inside: &str) -> &str {
    inside.split_once('|').map_or(inside, |(n, _)| n).trim()
}

/// The `{tokens}` in `text`, in order, by name.
pub fn tokens(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            let open = rest.find('{')?;
            let after = &rest[open + 1..];
            let close = after.find('}')?;
            let inside = &after[..close];
            rest = &after[close + 1..];
            let name = token_name(inside);
            if !name.is_empty() && !inside.contains('{') {
                return Some(name);
            }
        }
    })
}

/// `text` with each `{token}` replaced by `value(token)`, or by its fallback
/// (`{company|Title}`) where that is empty; a token it gives nothing for stays as written.
pub fn fill_tokens(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        let inside = &after[..close];
        let name = token_name(inside);
        let filled = (!name.is_empty() && !inside.contains('{'))
            .then(|| value(name))
            .flatten();
        match filled {
            Some(v) => {
                out.push_str(&rest[..open]);
                match inside.split_once('|') {
                    Some((_, or)) if v.trim().is_empty() => out.push_str(or),
                    _ => out.push_str(&v),
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The token `text` is, if it is exactly one (`{number}`, `{company|Title}`), for typing that
/// field in place.
pub fn sole_token(text: &str) -> Option<&str> {
    let inside = text.trim().strip_prefix('{')?.strip_suffix('}')?;
    let name = token_name(inside);
    (!name.is_empty() && !inside.contains(['{', '}'])).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_found_and_filled() {
        let t = "Sheet {sheet} of {title}{}";
        assert_eq!(tokens(t).collect::<Vec<_>>(), ["sheet", "title"]);
        let filled = fill_tokens(t, |k| (k == "sheet").then(|| "2 / 5".to_owned()));
        assert_eq!(filled, "Sheet 2 / 5 of {title}{}");
        assert_eq!(fill_tokens("{a", |_| Some("x".into())), "{a");
        assert_eq!(fill_tokens("{{a}", |_| Some("x".into())), "{x");
        assert_eq!(sole_token(" {number} "), Some("number"));
        assert_eq!(sole_token("No. {number}"), None);
    }

    #[test]
    fn an_empty_token_gives_its_fallback() {
        let empty = |_: &str| Some(String::new());
        let acme = |_: &str| Some("Acme".to_owned());
        assert_eq!(fill_tokens("{company|Title}", empty), "Title");
        assert_eq!(fill_tokens("{company|Title}", acme), "Acme");
        assert_eq!(fill_tokens("[{company}]", empty), "[]");
        assert_eq!(sole_token("{company|Title}"), Some("company"));
        assert_eq!(tokens("{ company |x}").collect::<Vec<_>>(), ["company"]);
    }

    #[test]
    fn a_strips_items_keep_to_their_pins() {
        let line = TemplateDraw::Line {
            a: DVec2::new(10.0, 0.0),
            b: DVec2::new(90.0, 0.0),
            pen: 0.2,
            color: None,
        };
        let ends = |pin: Pin| match TemplateItem::new(line.clone())
            .pinned(pin)
            .placed(100.0, 200.0)
        {
            TemplateDraw::Line { a, b, .. } => (a.x, b.x),
            _ => (f64::NAN, f64::NAN),
        };
        assert_eq!(ends(Pin::Left), (10.0, 90.0));
        assert_eq!(ends(Pin::Right), (110.0, 190.0));
        assert_eq!(ends(Pin::Stretch), (10.0, 190.0));
        assert_eq!(ends(Pin::Scale), (20.0, 180.0));
        let title = TemplateItem::new(TemplateDraw::Text {
            at: DVec2::new(5.0, 9.0),
            height: 5.0,
            align: TextAlign::Left,
            look: TextLook::default(),
            width: Some(60.0),
            text: "{title}".into(),
        })
        .pinned(Pin::Stretch);
        let TemplateDraw::Text { at, width, .. } = title.placed(100.0, 140.0) else {
            panic!("a text")
        };
        assert_eq!((at.x, width), (5.0, Some(100.0)));
    }

    #[test]
    fn unknown_tokens_are_listed_once() {
        let t = TitleBlockTemplate {
            name: "T".into(),
            border: None,
            size: DVec2::new(100.0, 20.0),
            stretch: false,
            items: vec![
                TemplateItem::new(TemplateDraw::Text {
                    at: DVec2::ZERO,
                    height: 3.0,
                    align: TextAlign::Left,
                    look: TextLook::default(),
                    width: None,
                    text: "{title} {job} {job|-}".into(),
                }),
                TemplateItem::new(TemplateDraw::Cell {
                    min: DVec2::ZERO,
                    max: DVec2::ONE,
                    label: "{sheet}".into(),
                    value: "{phase}".into(),
                    size: 3.0,
                }),
            ],
            revisions: RevisionTable::Boxed,
        };
        assert_eq!(t.unknown_tokens(&[]), ["job", "phase"]);
        let field = |name: &str| crate::CustomField {
            name: name.into(),
            ..Default::default()
        };
        assert_eq!(t.unknown_tokens(&[field("phase")]), ["job"]);
        assert_eq!(t.fallback(), TitleBlock::None);
    }

    #[test]
    fn a_field_name_that_clashes_is_refused() {
        let custom = [crate::CustomField {
            name: "Phase".into(),
            value: String::new(),
        }];
        let refused = |n: &str| field_name_refusal(n, &custom);
        for ok in [
            "Consultant",
            " Fire rating ",
            "Area",
            "Block",
            "Größe",
            "View",
        ] {
            assert_eq!(refused(ok), None, "{ok}");
        }
        for (bad, why) in [
            ("  ", "Type a name"),
            ("a{b", "A name can't have { } or |"),
            ("a|b", "A name can't have { } or |"),
            ("Title", "{Title} is a name Drift uses"),
            ("area", "{area} is a name Drift uses"),
            ("view", "{view} is a name Drift uses"),
            ("phase", "There is a Phase field already"),
        ] {
            assert_eq!(refused(bad).as_deref(), Some(why), "{bad}");
        }
        assert!(refused(&"x".repeat(FIELD_NAME)).is_none());
        assert!(refused(&"x".repeat(FIELD_NAME + 1)).is_some());
    }
}
