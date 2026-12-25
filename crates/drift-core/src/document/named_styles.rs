//! The drawing's named styles, and what follows them.
//!
//! What follows a style keeps its settings written out, so whatever draws, prints or exports
//! it needs to know nothing of the list. A change of the style reaches each of its settings
//! that is still the style's: one changed on the item itself is its own, and stays.

use super::*;
use crate::{
    Annotation, AnnotationRef, NamedStyle, NamedStyleError, NoteStyle, SheetAnnotation, StyleId,
    StyleOverride,
};

impl Document {
    /// The drawing's named styles, in the order they were made.
    pub fn named_styles(&self) -> &BTreeMap<StyleId, NamedStyle> {
        &self.named_styles
    }

    /// The list, shared: for what outlives a borrow of the drawing.
    pub fn named_styles_shared(&self) -> crate::Shared<BTreeMap<StyleId, NamedStyle>> {
        self.named_styles.clone()
    }

    pub fn named_style(&self, id: StyleId) -> Option<&NamedStyle> {
        self.named_styles.get(&id)
    }

    /// The style for notes (`notes`) or for dimensions that is called `name`.
    pub fn named_style_called(&self, name: &str, notes: bool) -> Option<StyleId> {
        let is = |s: &NamedStyle| s.name == name.trim() && s.for_notes() == notes;
        let mut found = self.named_styles.iter().filter(|(_, s)| is(s));
        found.next().map(|(id, _)| *id)
    }

    /// `name`, or `name 2`, `name 3`... if a style for the same things has it.
    pub fn free_style_name(&self, name: &str, notes: bool) -> String {
        let name = match name.trim() {
            "" => "Style",
            n => n,
        };
        std::iter::once(name.to_owned())
            .chain((2..).map(|n| format!("{name} {n}")))
            .find(|n| self.named_style_called(n, notes).is_none())
            .unwrap_or_default()
    }

    fn checked_style(
        &self,
        id: Option<StyleId>,
        style: NamedStyle,
    ) -> Result<NamedStyle, NamedStyleError> {
        let style = style.settled();
        if style.name.is_empty() {
            return Err(NamedStyleError::Blank);
        }
        match self.named_style_called(&style.name, style.for_notes()) {
            Some(other) if Some(other) != id => Err(NamedStyleError::Taken),
            _ => Ok(style),
        }
    }

    /// Add a style, which nothing follows yet.
    pub fn add_named_style(&mut self, style: NamedStyle) -> Result<StyleId, NamedStyleError> {
        let style = self.checked_style(None, style)?;
        let id = StyleId(self.next_drafting());
        self.touch_key(Key::NamedStyles);
        self.named_styles.insert(id, style);
        Ok(id)
    }

    /// Add a style with a known id (loading a file). A name that is blank, or that another
    /// has, is made one of its own.
    pub fn insert_named_style(&mut self, id: StyleId, style: NamedStyle) {
        self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
        let mut style = style.settled();
        style.name = self.free_style_name(&style.name, style.for_notes());
        self.touch_key(Key::NamedStyles);
        self.named_styles.insert(id, style);
    }

    /// Change a style, and with it everything that follows it, in the model and on every
    /// sheet: each setting that was the style's. A style stays one for notes, or for
    /// dimensions.
    pub fn set_named_style(
        &mut self,
        id: StyleId,
        style: NamedStyle,
    ) -> Result<(), NamedStyleError> {
        let Some(was) = self.named_styles.get(&id).cloned() else {
            return Ok(());
        };
        let mut style = self.checked_style(Some(id), style)?;
        style.note = was.note.clone().map(|n| style.note.take().unwrap_or(n));
        if style == was {
            return Ok(());
        }
        self.touch_key(Key::NamedStyles);
        self.named_styles.insert(id, style.clone());
        if style.look != was.look || style.note != was.note {
            self.restyle(id, &|look, note| style.instead_of(&was, look, note));
        }
        Ok(())
    }

    /// Take a style off the list. What followed it stays as it looks, following none.
    pub fn remove_named_style(&mut self, id: StyleId) {
        if !self.named_styles.contains_key(&id) {
            return;
        }
        self.restyle(id, &|look, _| look.named = None);
        self.touch_key(Key::NamedStyles);
        self.named_styles.remove(&id);
    }

    /// Run `change` on the look of all that follows style `id`: its settings over the drafting
    /// style and, of a note, how its text is set.
    fn restyle(
        &mut self,
        id: StyleId,
        change: &dyn Fn(&mut StyleOverride, Option<&mut NoteStyle>),
    ) {
        let refs: Vec<(AnnotationRef, StyleOverride)> = self
            .style_overrides()
            .filter(|(_, look)| look.named == Some(id))
            .collect();
        for (r, mut look) in refs {
            let note = match r {
                AnnotationRef::Annotation(a) => self.annotations.get(&a).cloned().map(|x| (a, x)),
                AnnotationRef::Dimension(_) => None,
            };
            match note {
                Some((a, mut on @ Annotation::Note { .. })) => {
                    if let Annotation::Note { style, .. } = &mut on {
                        change(&mut look, Some(style));
                    }
                    // (Not checked again: nothing of what it refers to is changed.)
                    if self.annotations.get(&a) != Some(&on) {
                        self.touch_key(Key::Annotation(a));
                        self.annotations.insert(a, on);
                    }
                }
                _ => change(&mut look, None),
            }
            self.set_style_override(r, look);
        }
        let follows = |a: &SheetAnnotation| a.look().named == Some(id);
        let on: Vec<SheetId> = self
            .sheets
            .iter()
            .filter(|(_, s)| s.annotations.values().any(follows))
            .map(|(id, _)| *id)
            .collect();
        for s in on {
            let mut sheet = self.sheets[&s].clone();
            for a in sheet.annotations.values_mut().filter(|a| follows(a)) {
                a.restyle(change);
            }
            self.set_sheet(s, sheet);
        }
    }

    /// How many dimensions and notes follow a style, in the model and on sheets.
    pub fn named_style_uses(&self, id: StyleId) -> usize {
        let follows = |look: StyleOverride| look.named == Some(id);
        let sheets = self.sheets.values().flat_map(|s| s.annotations.values());
        self.style_overrides().filter(|(_, l)| follows(*l)).count()
            + sheets.filter(|a| follows(a.look())).count()
    }

    /// Whether something that is a note (`note`), or isn't one, can follow style `id`.
    fn can_follow(&self, id: StyleId, note: bool) -> bool {
        self.named_style(id).is_some_and(|s| s.for_notes() == note)
    }

    /// `look`, for a note (`note`) or anything else, following nothing if the style it names
    /// isn't in the drawing or is for the other kind.
    pub(super) fn settled_look(&self, mut look: StyleOverride, note: bool) -> StyleOverride {
        look.named = look.named.filter(|id| self.can_follow(*id, note));
        look
    }

    /// The same for what is on a sheet.
    pub(super) fn settle_looks(&self, sheet: &mut Sheet) {
        for a in sheet.annotations.values_mut() {
            let look = a.look();
            if look.named.is_some() {
                let note = matches!(a, SheetAnnotation::Note { .. });
                a.set_look(self.settled_look(look, note));
            }
        }
    }

    /// Something copied here from `from`, with the look `look` (and of a note, `note`): it
    /// follows the style here that is called what its own was, looking as that one does; or
    /// its own, brought along.
    pub fn bring_style(
        &mut self,
        from: &Document,
        look: &mut StyleOverride,
        note: Option<&mut NoteStyle>,
    ) {
        let Some(was) = look.named.take().and_then(|id| from.named_style(id)) else {
            return;
        };
        let here = match self.named_style_called(&was.name, was.for_notes()) {
            Some(id) => id,
            None => match self.add_named_style(was.clone()) {
                Ok(id) => id,
                Err(_) => return,
            },
        };
        if let Some(style) = self.named_style(here).cloned() {
            style.instead_of(was, look, note);
            look.named = Some(here);
        }
    }
}
