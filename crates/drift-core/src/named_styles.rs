//! Named styles for dimensions and notes: a set of settings under a name, which any number of
//! them follow. See [`crate::Document::named_styles`].

use crate::{NoteStyle, StyleOverride};

/// Stable identifier of a named style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StyleId(pub u32);

impl std::fmt::Display for StyleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "h{}", self.0)
    }
}

/// A named style, for notes or for dimensions (and what is drawn like them: ordinates, levels,
/// coordinates, slopes, hole and chamfer callouts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NamedStyle {
    pub name: String,
    /// What it sets over the drawing's drafting style; what it leaves out follows the drawing.
    pub look: StyleOverride,
    /// How a note's text is set, but for what is each note's own
    /// ([`NoteStyle::shared`]).
    /// `None`: it is a style for dimensions.
    pub note: Option<NoteStyle>,
}

/// Why a style can't be called that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedStyleError {
    Blank,
    Taken,
}

impl std::fmt::Display for NamedStyleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NamedStyleError::Blank => "A style needs a name",
            NamedStyleError::Taken => "Another style has that name",
        })
    }
}

impl NamedStyle {
    /// Whether it is for notes, rather than for dimensions.
    pub fn for_notes(&self) -> bool {
        self.note.is_some()
    }

    /// As it is kept: its name trimmed, and nothing in it that is each item's own.
    pub(crate) fn settled(mut self) -> Self {
        self.name = self.name.trim().to_owned();
        self.look.named = None;
        if let Some(note) = &mut self.note {
            *note = note.shared();
            note.settle_rest();
        }
        self
    }

    /// Give `look` (and of a note, `note`) all of this style's settings. Which style it
    /// follows is for the caller to set.
    pub fn give(&self, look: &mut StyleOverride, note: Option<&mut NoteStyle>) {
        *look = StyleOverride {
            named: look.named,
            ..self.look
        };
        if let (Some(to), Some(from)) = (note, &self.note) {
            *to = to.like(from);
        }
    }

    /// Give `look` (and of a note, `note`) this style's settings where it has those of `was`,
    /// the style it followed: the rest are its own.
    pub fn instead_of(
        &self,
        was: &NamedStyle,
        look: &mut StyleOverride,
        note: Option<&mut NoteStyle>,
    ) {
        look.follow(&was.look, &self.look);
        if let (Some(to), Some(was), Some(now)) = (note, &was.note, &self.note) {
            follow_note(to, was, now);
        }
    }

    /// How many settings of something that follows this are its own.
    pub fn own_settings(&self, look: &StyleOverride, note: Option<&NoteStyle>) -> usize {
        let text = match (note, &self.note) {
            (Some(a), Some(b)) => [
                a.align != b.align,
                a.frame != b.frame,
                a.mask != b.mask,
                a.bold != b.bold,
                a.italic != b.italic,
                a.height != b.height,
                a.font != b.font,
                a.underline != b.underline,
                a.spacing != b.spacing,
                a.list != b.list,
            ]
            .into_iter()
            .filter(|x| *x)
            .count(),
            _ => 0,
        };
        look.changed_from(&self.look) + text
    }
}

/// `v` made `now` if it is `was`.
fn follow<T: PartialEq + Copy>(v: &mut T, was: T, now: T) {
    if *v == was {
        *v = now;
    }
}

fn follow_note(to: &mut NoteStyle, was: &NoteStyle, now: &NoteStyle) {
    // (Named one by one, so a setting added to notes has to be given a thought here.)
    let NoteStyle {
        align,
        wrap: _,
        frame,
        mask,
        bold,
        italic,
        height,
        font,
        underline,
        spacing,
        list,
        angle: _,
        runs: _,
    } = to;
    follow(align, was.align, now.align);
    follow(frame, was.frame, now.frame);
    follow(mask, was.mask, now.mask);
    follow(bold, was.bold, now.bold);
    follow(italic, was.italic, now.italic);
    follow(height, was.height, now.height);
    if *font == was.font {
        font.clone_from(&now.font);
    }
    follow(underline, was.underline, now.underline);
    follow(spacing, was.spacing, now.spacing);
    follow(list, was.list, now.list);
}

impl StyleOverride {
    /// Each setting that is `was`'s made `now`'s.
    fn follow(&mut self, was: &StyleOverride, now: &StyleOverride) {
        let StyleOverride {
            named: _,
            text_height,
            arrow,
            arrow_far,
            arrow_size,
            extension_gap,
            extension_overshoot,
            extensions,
            extension_length,
            line_weight,
            text_at,
            text_mask,
            trailing_zeros,
            leading_zero,
            alt_units,
            unit,
            decimals,
            round,
            angles,
            color,
        } = self;
        follow(text_height, was.text_height, now.text_height);
        follow(arrow, was.arrow, now.arrow);
        follow(arrow_far, was.arrow_far, now.arrow_far);
        follow(arrow_size, was.arrow_size, now.arrow_size);
        follow(extension_gap, was.extension_gap, now.extension_gap);
        follow(
            extension_overshoot,
            was.extension_overshoot,
            now.extension_overshoot,
        );
        follow(extensions, was.extensions, now.extensions);
        follow(extension_length, was.extension_length, now.extension_length);
        follow(line_weight, was.line_weight, now.line_weight);
        follow(text_at, was.text_at, now.text_at);
        follow(text_mask, was.text_mask, now.text_mask);
        follow(trailing_zeros, was.trailing_zeros, now.trailing_zeros);
        follow(leading_zero, was.leading_zero, now.leading_zero);
        follow(alt_units, was.alt_units, now.alt_units);
        follow(unit, was.unit, now.unit);
        follow(decimals, was.decimals, now.decimals);
        follow(round, was.round, now.round);
        follow(angles, was.angles, now.angles);
        follow(color, was.color, now.color);
    }
}
