//! Select similar and Match properties, for notes and dimensions in the model and on a sheet.
//!
//! Select similar picks everything that looks like the one thing picked. Match properties
//! takes the look of the note or dimension picked; each note or dimension clicked after that
//! is given it (never its words), one undo step each, until Esc.

use std::collections::BTreeSet;

use drift_core::AnnotationRef;
use drift_edit::match_props::{Annotated, Look, look_of, similar};
use drift_edit::tools::ToolKind;

use crate::*;

/// Match properties in hand: the look being given to each note or dimension clicked.
#[derive(Clone, Debug)]
pub(crate) struct Matching {
    look: Look,
    /// The named style it follows, as it was when the look was taken.
    style: Option<drift_core::NamedStyle>,
}

impl DriftApp {
    /// The notes and dimensions picked where the canvas is: on the sheet shown, or in the
    /// model.
    fn picked_annotated(&self) -> BTreeSet<Annotated> {
        if self.drawing.view.sheet_preview {
            let Some(sheet) = self.current_sheet() else {
                return BTreeSet::new();
            };
            self.picked_sheet_annotations()
                .into_iter()
                .map(|id| Annotated::Sheet(sheet, id))
                .collect()
        } else {
            self.picked_annotations()
                .into_iter()
                .map(Annotated::Model)
                .collect()
        }
    }

    /// The one note or dimension picked, if that is all of them and it has a look to take.
    pub(crate) fn one_annotated(&self) -> Option<Annotated> {
        let picked = self.picked_annotated();
        let one = *picked.first().filter(|_| picked.len() == 1)?;
        look_of(&self.drawing.editor.doc, one).map(|_| one)
    }

    /// Whether Select similar has something to go by: one note or dimension, or in the model
    /// one text.
    pub(crate) fn can_select_similar(&self) -> bool {
        self.one_annotated().is_some() || self.one_text().is_some()
    }

    /// The one text picked in the model, with no note or dimension.
    fn one_text(&self) -> Option<drift_core::TextId> {
        let ed = &self.drawing.editor;
        let alone = !self.drawing.view.sheet_preview
            && ed.selected_texts.len() == 1
            && self.picked_annotations().is_empty();
        ed.selected_texts.first().copied().filter(|_| alone)
    }

    /// Pick everything that looks like the one thing picked.
    pub(crate) fn select_similar(&mut self, now: f64) {
        self.abort_operation();
        // (What it picks isn't a target for Match properties.)
        self.drawing.matching = None;
        let found = if let Some(id) = self.one_text() {
            self.select_similar_texts(id)
        } else if let Some(of) = self.one_annotated() {
            let like = similar(&self.drawing.editor.doc, of);
            match of {
                Annotated::Sheet(..) => {
                    let ids: BTreeSet<_> = like
                        .iter()
                        .filter_map(|a| match a {
                            Annotated::Sheet(_, id) => Some(*id),
                            Annotated::Model(_) => None,
                        })
                        .collect();
                    let n = ids.len();
                    self.pick_sheet_annotations(ids);
                    n
                }
                Annotated::Model(first) => {
                    // (What the canvas doesn't draw isn't picked from it.)
                    let others: Vec<AnnotationRef> = like
                        .iter()
                        .filter_map(|a| match a {
                            Annotated::Model(r) => Some(*r),
                            Annotated::Sheet(..) => None,
                        })
                        .filter(|r| *r != first && self.on_canvas(*r))
                        .collect();
                    let n = others.len() + 1;
                    self.drawing.editor.annotation_picks = others;
                    n
                }
            }
        } else {
            self.set_status(commands::When::SimilarSource.reason().into(), true, now);
            return;
        };
        let text = match found {
            0 | 1 => "Nothing else looks like it".to_owned(),
            n => format!("{n} picked that look alike"),
        };
        self.set_status(text, false, now);
    }

    /// Pick the model's texts set as text `id` is: the same height, font, bold and italic.
    /// Those on hidden or locked layers are left out. Returns how many are picked.
    fn select_similar_texts(&mut self, id: drift_core::TextId) -> usize {
        let ed = &mut self.drawing.editor;
        let Some(of) = ed.doc.text(id).cloned() else {
            return 0;
        };
        let like: BTreeSet<_> = ed
            .doc
            .texts()
            .filter(|(other, t)| {
                *other == id
                    || t.height == of.height
                        && t.font == of.font
                        && t.bold == of.bold
                        && t.italic == of.italic
                        && ed
                            .doc
                            .layer(t.layer)
                            .is_some_and(|l| l.visible && !l.locked)
            })
            .map(|(id, _)| id)
            .collect();
        let n = like.len();
        ed.selected_texts = like;
        ed.retain_in_scope();
        n
    }

    pub(crate) fn matching_properties(&self) -> bool {
        self.drawing.matching.is_some()
    }

    /// Take the look of the note or dimension picked: the ones clicked next are given it.
    /// (Again, with it in hand: let it go.)
    pub(crate) fn start_match_properties(&mut self, now: f64) {
        if self.matching_properties() {
            self.end_match_properties(now);
            return;
        }
        self.abort_operation();
        let look = self
            .one_annotated()
            .and_then(|of| look_of(&self.drawing.editor.doc, of));
        let Some(look) = look else {
            self.set_status(commands::When::MatchSource.reason().into(), true, now);
            return;
        };
        // Clicks pick with the select tool.
        if !self.drawing.view.sheet_preview || self.sheet_tool() {
            self.ensure_select_tool();
        }
        let named = look.over.named;
        let style = named.and_then(|id| self.drawing.editor.doc.named_style(id));
        let style = style.cloned();
        self.drawing.matching = Some(Matching { look, style });
        self.set_status(
            "Match properties: click the notes and dimensions to look like this one. Esc ends"
                .into(),
            false,
            now,
        );
    }

    pub(crate) fn end_match_properties(&mut self, now: f64) {
        if self.drawing.matching.take().is_some() {
            self.set_status("Match properties ended".into(), false, now);
        }
    }

    /// The note or dimension under the pointer where the canvas is, as the canvas found it
    /// when it was last drawn.
    fn annotated_under_pointer(&self) -> Option<Annotated> {
        let d = &self.drawing;
        if d.view.sheet_preview {
            let sheet = self.current_sheet()?;
            return d
                .view
                .sheet_anno_hover
                .map(|id| Annotated::Sheet(sheet, id));
        }
        let doc = &d.editor.doc;
        d.hovered_constraint
            .filter(|id| doc.constraint(*id).is_some_and(|c| c.is_dimension()))
            .map(AnnotationRef::Dimension)
            .or(d.editor.hovered_annotation.map(AnnotationRef::Annotation))
            .map(Annotated::Model)
    }

    /// Each frame with Match properties in hand: a plain click on a note or dimension gives
    /// it the look, as one undo step. Only a click does: what a box, a paste or an undo
    /// leaves picked is not a target, and one that is picked already is one on a click.
    /// (The click also picks it, as any click does.) Another tool taken up ends it.
    pub(crate) fn match_properties_tick(&mut self, ctx: &egui::Context, now: f64) {
        let Some(matching) = &self.drawing.matching else {
            return;
        };
        let picking = if self.drawing.view.sheet_preview {
            !self.sheet_tool()
        } else {
            self.tool.kind() == ToolKind::Select
        };
        if !picking {
            self.drawing.matching = None;
            return;
        }
        let clicked = ctx
            .input(|i| i.pointer.primary_clicked() && !(i.modifiers.shift || i.modifiers.command));
        // (A drag under way is let finish: it has a step of its own open.)
        if !clicked || self.tool.is_busy() || self.drawing.editor.doc.in_transaction() {
            return;
        }
        // (Over a window or a panel the canvas has nothing under the pointer.)
        let over_canvas = ctx.pointer_interact_pos().is_some_and(|p| {
            self.drawing.view.canvas_rect.contains(p)
                && ctx
                    .layer_id_at(p)
                    .is_none_or(|l| l.order == egui::Order::Background)
        });
        let Some(to) = self.annotated_under_pointer().filter(|_| over_canvas) else {
            return;
        };
        let mut look = matching.look.clone();
        // (That style changed since: as it is now.)
        if let Some(was) = &matching.style
            && let Some(id) = look.over.named
            && let Some(style) = self.drawing.editor.doc.named_style(id)
        {
            style.instead_of(was, &mut look.over, look.note.as_mut());
        }
        let text = if self.drawing.editor.match_properties(&look, to) {
            "Properties matched"
        } else if look_of(&self.drawing.editor.doc, to).is_some() {
            "It looks that way already"
        } else {
            "Only notes and dimensions can be matched"
        };
        self.set_status(text.into(), false, now);
    }
}
