//! Following a named style, and making or changing one from what is picked. The drawing's own
//! half (a change of a style reaching what follows it) is in `drift_core`.

use drift_core::{Annotation, AnnotationRef, NamedStyle, NoteStyle, StyleId, StyleOverride};

use crate::editor::Editor;
use crate::match_props::Annotated;

/// What to do about the named style of the picked dimensions and notes.
#[derive(Clone, Debug, PartialEq)]
pub enum StylePick {
    /// Follow this one, taking all its settings; or none, staying as they look.
    Follow(Option<StyleId>),
    /// Make a style of this name that looks as the first of them, for them all to follow.
    New(String),
    /// Give the style the first of them follows the settings it has of its own.
    Update,
    /// Back to their style's settings, each to its own style's (or the drawing's).
    Reset,
}

/// A run of changes to one named style (a size being typed or dragged), with the style and all
/// that follows it as they were when it began.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleRun {
    pub id: StyleId,
    was: NamedStyle,
    followers: Vec<(Annotated, StyleOverride, Option<NoteStyle>)>,
}

impl Editor {
    /// The start of a run of changes to style `id`.
    pub fn style_run(&self, id: StyleId) -> Option<StyleRun> {
        let model = self
            .doc
            .style_overrides()
            .map(|(r, look)| (Annotated::Model(r), look));
        let sheets = self.doc.sheets().flat_map(|(s, sheet)| {
            let all = sheet.annotations.iter();
            all.map(move |(a, x)| (Annotated::Sheet(s, *a), x.look()))
        });
        Some(StyleRun {
            id,
            was: self.doc.named_style(id)?.clone(),
            followers: model
                .chain(sheets)
                .filter(|(_, look)| look.named == Some(id))
                .filter_map(|(of, look)| Some((of, look, self.look_at(of)?.1)))
                .collect(),
        })
    }

    /// Change the style of `run` to `now`, in the open step. What follows it is as if it was
    /// changed once, from what it was when the run began: a value passed on the way doesn't
    /// take over a setting of something's own that is the same.
    pub fn change_named_style(
        &mut self,
        run: &StyleRun,
        now: NamedStyle,
    ) -> Result<(), drift_core::NamedStyleError> {
        self.doc.set_named_style(run.id, now)?;
        let Some(now) = self.doc.named_style(run.id).cloned() else {
            return Ok(());
        };
        for (of, look, note) in &run.followers {
            let (mut look, mut note) = (*look, note.clone());
            now.instead_of(&run.was, &mut look, note.as_mut());
            if self
                .look_at(*of)
                .is_some_and(|(l, n)| (l, &n) != (look, &note))
            {
                self.set_look_at(*of, look, note);
            }
        }
        Ok(())
    }

    /// Whether `of` is a note, and how it looks: its settings over the drafting style and, of a
    /// note, how its text is set. `None` if it isn't there.
    fn look_at(&self, of: Annotated) -> Option<(StyleOverride, Option<NoteStyle>)> {
        match of {
            Annotated::Model(r) => {
                let note = match r {
                    AnnotationRef::Dimension(id) => {
                        self.doc.constraint(id)?;
                        None
                    }
                    AnnotationRef::Annotation(id) => match self.doc.annotation(id)? {
                        Annotation::Note { style, .. } => Some(style.clone()),
                        _ => None,
                    },
                };
                Some((self.doc.style_override(r), note))
            }
            Annotated::Sheet(sheet, id) => match self.doc.sheet_annotation(sheet, id)? {
                drift_core::SheetAnnotation::Note { look, style, .. } => {
                    Some((*look, Some(style.clone())))
                }
                drift_core::SheetAnnotation::Dimension { look, .. } => Some((*look, None)),
                _ => None,
            },
        }
    }

    fn set_look_at(&mut self, of: Annotated, look: StyleOverride, note: Option<NoteStyle>) {
        match of {
            Annotated::Model(r) => {
                if let (AnnotationRef::Annotation(id), Some(note)) = (r, &note)
                    && let Some(mut a) = self.doc.annotation(id).cloned()
                {
                    if let Annotation::Note { style, .. } = &mut a {
                        style.clone_from(note);
                    }
                    let _ = self.doc.set_annotation(id, a);
                }
                self.doc.set_style_override(r, look);
            }
            Annotated::Sheet(sheet, id) => {
                let Some(mut a) = self.doc.sheet_annotation(sheet, id).cloned() else {
                    return;
                };
                a.restyle(&|l, n| {
                    *l = look;
                    if let (Some(n), Some(note)) = (n, &note) {
                        n.clone_from(note);
                    }
                });
                let _ = self.doc.set_sheet_annotation(sheet, id, a);
            }
        }
    }

    /// Do what `pick` says to `picked`, which are all notes or all something else, as one undo
    /// step. False, and nothing done, if there is nothing to do; an error says why a style
    /// can't be made.
    pub fn pick_named_style(
        &mut self,
        picked: &[Annotated],
        pick: &StylePick,
    ) -> Result<bool, drift_core::NamedStyleError> {
        // (A line or a fill picked with them has no style.)
        let Some((look, note)) = picked.iter().find_map(|p| self.look_at(*p)) else {
            return Ok(false);
        };
        let notes = note.is_some();
        self.doc.begin();
        let label = match pick {
            StylePick::Follow(id) => {
                let style = id.and_then(|id| self.doc.named_style(id).cloned());
                // (One gone meanwhile, or for the other kind, isn't there to follow.)
                if id.is_some() && style.as_ref().is_none_or(|s| s.for_notes() != notes) {
                    self.doc.rollback();
                    return Ok(false);
                }
                for p in picked {
                    let Some((mut look, mut note)) = self.look_at(*p) else {
                        continue;
                    };
                    if note.is_some() != notes {
                        continue;
                    }
                    if let Some(style) = &style {
                        style.give(&mut look, note.as_mut());
                    }
                    look.named = *id;
                    self.set_look_at(*p, look, note);
                }
                "Pick style"
            }
            StylePick::New(name) => {
                let style = NamedStyle {
                    name: name.clone(),
                    look,
                    note,
                };
                let id = match self.doc.add_named_style(style) {
                    Ok(id) => id,
                    Err(e) => {
                        self.doc.rollback();
                        return Err(e);
                    }
                };
                let Some(style) = self.doc.named_style(id).cloned() else {
                    self.doc.rollback();
                    return Ok(false);
                };
                for p in picked {
                    let Some((mut look, mut note)) = self.look_at(*p) else {
                        continue;
                    };
                    if note.is_some() == notes {
                        style.give(&mut look, note.as_mut());
                        look.named = Some(id);
                        self.set_look_at(*p, look, note);
                    }
                }
                "New style"
            }
            StylePick::Update => {
                if let Some(id) = look.named
                    && let Some(was) = self.doc.named_style(id).cloned()
                {
                    let now = NamedStyle { look, note, ..was };
                    if let Err(e) = self.doc.set_named_style(id, now) {
                        self.doc.rollback();
                        return Err(e);
                    }
                }
                "Change style"
            }
            StylePick::Reset => {
                for p in picked {
                    let Some((mut look, mut note)) = self.look_at(*p) else {
                        continue;
                    };
                    match look.named.and_then(|id| self.doc.named_style(id).cloned()) {
                        Some(style) => style.give(&mut look, note.as_mut()),
                        None => look = StyleOverride::default(),
                    }
                    self.set_look_at(*p, look, note);
                }
                "Annotation style"
            }
        };
        Ok(self.commit(label))
    }
}
