//! Title block templates (#445): a title block as data rather than one of the built-in
//! styles. A template has a border, a block of a fixed size pinned to the border's
//! bottom-right corner, and the lines, boxes, texts, cells and logo box in it. Texts and
//! cells name the sheet's fields with `{tokens}` ([`TOKENS`]), filled in when the sheet is
//! drawn.
//!
//! A sheet carries its own copy (see [`Sheet::template`](crate::Sheet::template)), so a
//! drawing opens the same anywhere. The logo itself stays the drawing's (one per drawing,
//! beside the other title block settings); a template only says where it goes.

use glam::DVec2;

use crate::sheets::TitleBlock;
use crate::texts::TextAlign;

/// The fields a template's texts and cells can name, as `{token}`, and what each is.
pub const TOKENS: [(&str, &str); 18] = [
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
    ("scale", "The views' scale"),
    ("sheet", "This sheet's place: 2 / 5"),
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
}

/// One thing in a template's block. Places are in mm from the block's bottom-left corner.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateItem {
    /// A line drawn with pen width `pen` (mm).
    Line { a: DVec2, b: DVec2, pen: f64 },
    /// A box.
    Rect { min: DVec2, max: DVec2, pen: f64 },
    /// Text whose `{tokens}` are filled in: its baseline start (or middle, or end) at `at`,
    /// `height` its cap height.
    Text {
        at: DVec2,
        height: f64,
        align: TextAlign,
        bold: bool,
        text: String,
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
    /// Where the drawing's logo goes: as large as fits, against the box's right side.
    Logo { min: DVec2, max: DVec2 },
}

/// A title block template.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleBlockTemplate {
    pub name: String,
    /// The border, or none (blank paper less the printer's margin).
    pub border: Option<TemplateBorder>,
    /// The block's width and height (mm), pinned to the border's bottom-right corner. Zero
    /// for a template with no block.
    pub size: DVec2,
    /// What is drawn in the block, in drawing order, on a paper-coloured patch.
    pub items: Vec<TemplateItem>,
    /// The revision table's headings in capitals (REV, DESCRIPTION), as ASME sets them.
    pub revision_caps: bool,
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

    /// The tokens its texts and cells name that Drift doesn't know, each once.
    pub fn unknown_tokens(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut look = |s: &str| {
            for t in tokens(s) {
                if !TOKENS.iter().any(|(k, _)| *k == t) && !out.iter().any(|o| o == t) {
                    out.push(t.to_owned());
                }
            }
        };
        for item in &self.items {
            match item {
                TemplateItem::Text { text, .. } => look(text),
                TemplateItem::Cell { label, value, .. } => {
                    look(label);
                    look(value);
                }
                TemplateItem::Spot { field, .. } => look(&format!("{{{field}}}")),
                _ => {}
            }
        }
        out
    }
}

/// The `{tokens}` in `text`, in order.
pub fn tokens(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            let open = rest.find('{')?;
            let after = &rest[open + 1..];
            let close = after.find('}')?;
            let name = &after[..close];
            rest = &after[close + 1..];
            if !name.is_empty() && !name.contains('{') {
                return Some(name);
            }
        }
    })
}

/// `text` with each `{token}` replaced by `value(token)`; a token it gives nothing for stays
/// as written.
pub fn fill_tokens(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        let name = &after[..close];
        match value(name) {
            Some(v) if !name.is_empty() && !name.contains('{') => {
                out.push_str(&rest[..open]);
                out.push_str(&v);
                rest = &after[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The token `text` is, if it is exactly one (`{number}`), for typing that field in place.
pub fn sole_token(text: &str) -> Option<&str> {
    let name = text.trim().strip_prefix('{')?.strip_suffix('}')?;
    (!name.is_empty() && !name.contains(['{', '}'])).then_some(name)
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
    fn unknown_tokens_are_listed_once() {
        let t = TitleBlockTemplate {
            name: "T".into(),
            border: None,
            size: DVec2::new(100.0, 20.0),
            items: vec![
                TemplateItem::Text {
                    at: DVec2::ZERO,
                    height: 3.0,
                    align: TextAlign::Left,
                    bold: false,
                    text: "{title} {job} {job}".into(),
                },
                TemplateItem::Cell {
                    min: DVec2::ZERO,
                    max: DVec2::ONE,
                    label: "{sheet}".into(),
                    value: "{phase}".into(),
                    size: 3.0,
                },
            ],
            revision_caps: false,
        };
        assert_eq!(t.unknown_tokens(), ["job", "phase"]);
        assert_eq!(t.fallback(), TitleBlock::None);
    }
}
