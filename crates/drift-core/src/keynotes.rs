//! Keynotes: one list for the drawing, each with a short key (`A3`), a text and a group. A
//! sheet's note names one and writes its key or its text ([`TOKENS`]); a table lists those a
//! sheet uses ([`TableSource::Keynotes`](crate::TableSource::Keynotes)).

/// Stable identifier of a keynote (spelled as a named style's, a view template's and a room's:
/// they are numbered together).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeynoteId(pub u32);

impl std::fmt::Display for KeynoteId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "h{}", self.0)
    }
}

/// The longest key, text and group a keynote has (characters), and the most in a drawing.
pub const KEY: usize = 40;
pub const TEXT: usize = 1_000;
pub const GROUP: usize = 200;
pub const MOST: usize = 10_000;

/// The fields a sheet's note reads from its keynote, and what each is.
pub const TOKENS: [(&str, &str); 2] = [
    ("keynote", "Its keynote's key"),
    ("keynote_text", "Its keynote's text"),
];

/// Whether `{name}` reads a note's keynote.
pub fn is_token(name: &str) -> bool {
    TOKENS.iter().any(|(k, _)| *k == name)
}

/// Whether a note's `text` writes its keynote.
pub fn in_text(text: &str) -> bool {
    text.contains("{") && crate::title_template::tokens(text).any(is_token)
}

/// A keynote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keynote {
    pub key: String,
    pub text: String,
    /// What it is listed under; empty for none.
    pub group: String,
}

/// Why a keynote can't be kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeynoteError {
    NoKey,
    /// Another has that key.
    Taken(String),
    TooMany,
}

impl std::fmt::Display for KeynoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeynoteError::NoKey => write!(f, "Type a key"),
            KeynoteError::Taken(key) => write!(f, "{key} is in the list already"),
            KeynoteError::TooMany => write!(f, "A drawing can have {MOST} keynotes"),
        }
    }
}

impl Keynote {
    /// As a drawing keeps it: on one line each, trimmed, and no longer than they can be.
    pub fn settled(&self) -> Self {
        let cut = |s: &str, n: usize| {
            let line: String = s
                .trim()
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(n)
                .collect();
            line.trim_end().to_owned()
        };
        Self {
            key: cut(&self.key, KEY),
            text: cut(&self.text, TEXT),
            group: cut(&self.group, GROUP),
        }
    }

    /// What a note that shows its text writes: its text, or its key while it has none.
    pub fn said(&self) -> &str {
        if self.text.is_empty() {
            &self.key
        } else {
            &self.text
        }
    }
}

/// What a note shows of its keynote, where that is all it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteShows {
    Key,
    Text,
    Both,
}

impl NoteShows {
    pub const ALL: [NoteShows; 3] = [NoteShows::Key, NoteShows::Text, NoteShows::Both];

    pub fn label(self) -> &'static str {
        match self {
            NoteShows::Key => "Key",
            NoteShows::Text => "Text",
            NoteShows::Both => "Key and text",
        }
    }

    /// A note's text that shows it.
    pub fn text(self) -> &'static str {
        match self {
            NoteShows::Key => "{keynote}",
            NoteShows::Text => "{keynote_text}",
            NoteShows::Both => "{keynote} {keynote_text}",
        }
    }

    /// What `text` shows, `None` for words of its own.
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.text() == text.trim())
    }

    /// Set `style` as suits it: a key alone in a hexagon, in its middle; words on lines from the
    /// left, without a frame that only a word fits. (Any other frame is left as it is.)
    pub fn suit(self, style: &mut crate::NoteStyle) {
        use crate::{NoteFrame, TextAlign};
        if self == NoteShows::Key {
            style.frame = NoteFrame::Hexagon;
            style.align = TextAlign::Center;
            style.wrap = None;
        } else {
            if matches!(style.frame, NoteFrame::Hexagon | NoteFrame::Circle) {
                style.frame = NoteFrame::None;
            }
            style.align = TextAlign::Left;
            style.wrap = style.wrap.or(Some(60.0));
        }
        style.runs.clear();
    }
}

/// `key` as it is told from others: in any case.
pub fn folded(key: &str) -> String {
    key.trim().to_lowercase()
}

/// A part of a key: a run of digits, by its value (how many digits it has, then those), or what
/// is between.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeyPart {
    Number(usize, String),
    Words(String),
}

/// The order keys (and groups) go in, as people count: `2`, `10`, `10A`; `A9`, `A10`.
pub fn key_order(key: &str) -> (Vec<KeyPart>, String) {
    let whole = folded(key);
    let mut parts = Vec::new();
    let mut rest = whole.as_str();
    while let Some(first) = rest.chars().next() {
        let digit = first.is_ascii_digit();
        let end = rest
            .find(|c: char| c.is_ascii_digit() != digit)
            .unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        parts.push(if digit {
            let value = part.trim_start_matches('0');
            KeyPart::Number(value.len(), value.to_owned())
        } else {
            KeyPart::Words(part.to_owned())
        });
        rest = after;
    }
    (parts, whole)
}

/// The key that comes after `last`: its last number, one more (`A3`: `A4`; `09`: `10`). `None`
/// for one without a number.
pub fn next_key(last: &str) -> Option<String> {
    let end = last.rfind(|c: char| c.is_ascii_digit())? + 1;
    let head = last.get(..end)?;
    let start = head.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| {
        i + head[i..].chars().next().map_or(1, char::len_utf8)
    });
    let digits = head.get(start..)?;
    let n: u64 = digits.parse::<u64>().ok()?.checked_add(1)?;
    let wide = digits.len();
    Some(format!("{}{n:0wide$}{}", &last[..start], &last[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_sort_as_people_count_them() {
        let want = ["", "2", "09", "10", "10A", "10B", "A9", "a10", "A10b", "B1"];
        let mut keys = want;
        keys.reverse();
        keys.sort_by_cached_key(|k| key_order(k));
        assert_eq!(keys, want);
        let spec = ["03 30 00.A2", "03 30 00.A10", "09 29 00.B1"];
        let mut keys = [spec[2], spec[1], spec[0]];
        keys.sort_by_cached_key(|k| key_order(k));
        assert_eq!(keys, spec);
        // (Longer than any number.)
        assert!(key_order(&"9".repeat(40)) > key_order(&"8".repeat(40)));
    }

    #[test]
    fn a_new_key_follows_the_last_one() {
        for (last, next) in [
            ("A3", Some("A4")),
            ("09", Some("10")),
            ("A09", Some("A10")),
            ("99", Some("100")),
            ("é7", Some("é8")),
            ("3a", Some("4a")),
            ("NOTE", None),
            ("", None),
        ] {
            assert_eq!(next_key(last).as_deref(), next, "{last}");
        }
        assert_eq!(next_key(&"9".repeat(40)), None);
    }
}
