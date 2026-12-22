//! Match properties and Select similar, for notes and dimensions in the model and on sheets:
//! how one looks given to another (never its words), and finding the others that look like
//! it.

use drift_core::{
    Annotation, AnnotationRef, ArrowStyle, Document, LeaderEnd, NoteFrame, NoteStyle,
    SheetAnnotation, SheetAnnotationId, SheetId, StyleOverride,
};

use crate::editor::Editor;

/// A note or dimension: the model's, or a sheet's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Annotated {
    Model(AnnotationRef),
    Sheet(SheetId, SheetAnnotationId),
}

/// How a note's leader ends and meets the text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeaderLook {
    pub end: LeaderEnd,
    pub shoulder: bool,
    pub shoulder_len: f64,
}

/// How a note or dimension looks, taken from one to give to others: its own settings over
/// the drafting style and, of a note, how its text is set and how its first leader ends.
/// Never its words, where it is, or what it points at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub over: StyleOverride,
    /// A note's text settings (`None`: taken from a dimension).
    pub note: Option<NoteStyle>,
    /// A note's first leader (`None`: it has none).
    pub leader: Option<LeaderLook>,
}

impl Look {
    /// `style` with this look's text settings. The width the text wraps to stays the
    /// note's own: it was set for its words.
    fn note_style(&self, style: NoteStyle) -> NoteStyle {
        match self.note {
            Some(from) => NoteStyle {
                wrap: style.wrap,
                ..from
            },
            None => style,
        }
    }

    fn lead(&self, leader: &mut drift_core::Leader) {
        if let Some(from) = self.leader {
            leader.end = from.end;
            leader.shoulder = from.shoulder;
            leader.shoulder_len = from.shoulder_len;
        }
    }
}

/// What Select similar compares: the kind, and the look as it is drawn (the drawing's
/// drafting style with the annotation's own settings in place).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Alike {
    Note {
        height: f64,
        frame: NoteFrame,
        bold: bool,
        italic: bool,
    },
    Dimension {
        height: f64,
        arrow: ArrowStyle,
    },
}

fn note_alike(doc: &Document, style: &NoteStyle, over: StyleOverride) -> Alike {
    Alike::Note {
        height: style
            .height
            .unwrap_or_else(|| over.apply(&doc.draft_style()).text_height),
        frame: style.frame,
        bold: style.bold,
        italic: style.italic,
    }
}

fn dimension_alike(doc: &Document, over: StyleOverride) -> Alike {
    let style = over.apply(&doc.draft_style());
    Alike::Dimension {
        height: style.text_height,
        arrow: style.arrow,
    }
}

fn alike(doc: &Document, of: Annotated) -> Option<Alike> {
    match of {
        Annotated::Model(r @ AnnotationRef::Dimension(id)) => doc
            .constraint(id)
            .filter(|c| c.is_dimension())
            .map(|_| dimension_alike(doc, doc.style_override(r))),
        Annotated::Model(r @ AnnotationRef::Annotation(id)) => match doc.annotation(id)? {
            Annotation::Note { style, .. } => Some(note_alike(doc, style, doc.style_override(r))),
            _ => None,
        },
        Annotated::Sheet(sheet, id) => match doc.sheet_annotation(sheet, id)? {
            SheetAnnotation::Note { style, look, .. } => Some(note_alike(doc, style, *look)),
            SheetAnnotation::Dimension { look, .. } => Some(dimension_alike(doc, *look)),
        },
    }
}

/// The look of `of` (`None`: it isn't a note or a dimension, or isn't there).
pub fn look_of(doc: &Document, of: Annotated) -> Option<Look> {
    match of {
        Annotated::Model(r @ AnnotationRef::Dimension(id)) => doc
            .constraint(id)
            .filter(|c| c.is_dimension())
            .map(|_| Look {
                over: doc.style_override(r),
                note: None,
                leader: None,
            }),
        Annotated::Model(r @ AnnotationRef::Annotation(id)) => match doc.annotation(id)? {
            Annotation::Note { style, leaders, .. } => Some(Look {
                over: doc.style_override(r),
                note: Some(*style),
                leader: leaders.first().map(|l| LeaderLook {
                    end: l.end,
                    shoulder: l.shoulder,
                    shoulder_len: l.shoulder_len,
                }),
            }),
            _ => None,
        },
        Annotated::Sheet(sheet, id) => match doc.sheet_annotation(sheet, id)? {
            SheetAnnotation::Note {
                style,
                look,
                leaders,
                ..
            } => Some(Look {
                over: *look,
                note: Some(*style),
                leader: leaders.first().map(|l| LeaderLook {
                    end: l.leader.end,
                    shoulder: l.leader.shoulder,
                    shoulder_len: l.leader.shoulder_len,
                }),
            }),
            SheetAnnotation::Dimension { look, .. } => Some(Look {
                over: *look,
                note: None,
                leader: None,
            }),
        },
    }
}

/// The notes or dimensions that look like `of`, itself among them: those of its kind where
/// it is (the model's, or its sheet's own) with the same text height and, for notes, the
/// same frame, bold and italic; for dimensions, the same arrows. Empty if `of` is neither.
pub fn similar(doc: &Document, of: Annotated) -> Vec<Annotated> {
    let Some(want) = alike(doc, of) else {
        return Vec::new();
    };
    let all: Vec<Annotated> = match of {
        Annotated::Model(_) => doc
            .constraints()
            .filter(|(_, c)| c.is_dimension())
            .map(|(id, _)| AnnotationRef::Dimension(id))
            .chain(
                doc.annotations()
                    .map(|(id, _)| AnnotationRef::Annotation(id)),
            )
            .map(Annotated::Model)
            .collect(),
        Annotated::Sheet(sheet, _) => doc
            .sheet(sheet)
            .into_iter()
            .flat_map(|s| s.annotations.keys())
            .map(|id| Annotated::Sheet(sheet, *id))
            .collect(),
    };
    all.into_iter()
        .filter(|a| alike(doc, *a) == Some(want))
        .collect()
}

impl Editor {
    /// Give `to` the look `look`, as one undoable step. A note takes all of it; a dimension
    /// takes the settings over the drafting style and nothing of a note's. False (and no
    /// step) if `to` isn't a note or a dimension, or looks that way already.
    pub fn match_properties(&mut self, look: &Look, to: Annotated) -> bool {
        match to {
            Annotated::Model(r) => {
                let note = match r {
                    AnnotationRef::Dimension(id) => {
                        if !self.doc.constraint(id).is_some_and(|c| c.is_dimension()) {
                            return false;
                        }
                        None
                    }
                    AnnotationRef::Annotation(id) => match self.doc.annotation(id).cloned() {
                        Some(Annotation::Note {
                            text,
                            at,
                            mut leaders,
                            style,
                        }) => {
                            leaders.iter_mut().for_each(|l| look.lead(l));
                            let style = look.note_style(style);
                            Some((
                                id,
                                Annotation::Note {
                                    text,
                                    at,
                                    leaders,
                                    style,
                                },
                            ))
                        }
                        _ => return false,
                    },
                };
                let same_note = note
                    .as_ref()
                    .is_none_or(|(id, a)| self.doc.annotation(*id) == Some(a));
                if same_note && self.doc.style_override(r) == look.over {
                    return false;
                }
                self.doc.begin();
                if let Some((id, a)) = note {
                    let _ = self.doc.set_annotation(id, a);
                }
                self.doc.set_style_override(r, look.over);
                self.commit("Match properties")
            }
            Annotated::Sheet(sheet, id) => {
                let Some(mut a) = self.doc.sheet_annotation(sheet, id).cloned() else {
                    return false;
                };
                let was = a.clone();
                a.set_look(look.over);
                if let SheetAnnotation::Note { leaders, style, .. } = &mut a {
                    leaders.iter_mut().for_each(|l| look.lead(&mut l.leader));
                    *style = look.note_style(*style);
                }
                a != was
                    && self
                        .set_sheet_annotation(sheet, id, a, "Match properties")
                        .is_ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{Anchor, Bounds, Constraint, DVec2, Leader, Sheet, View, Viewport};

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn boxed() -> NoteStyle {
        NoteStyle {
            frame: NoteFrame::Box,
            bold: true,
            wrap: Some(40.0),
            ..NoteStyle::default()
        }
    }

    fn open_arrows() -> StyleOverride {
        StyleOverride {
            arrow: Some(ArrowStyle::Open),
            text_height: Some(5.0),
            ..StyleOverride::default()
        }
    }

    #[test]
    fn a_model_note_gives_its_look_to_a_note_and_a_dimension() {
        let mut doc = Document::new();
        let a = doc.add_point(V(0.0, 0.0));
        let b = doc.add_point(V(100.0, 0.0));
        doc.add_line(a, b).unwrap();
        let dim = doc
            .add_constraint(Constraint::Distance { a, b, value: 100.0 })
            .unwrap();
        let mut lead = Leader::to(Anchor::Free(V(0.0, 0.0)));
        lead.end = LeaderEnd::Dot;
        lead.shoulder = false;
        let from = doc
            .add_annotation(Annotation::Note {
                text: "FROM".into(),
                at: V(10.0, 10.0),
                leaders: vec![lead],
                style: boxed(),
            })
            .unwrap();
        doc.set_style_override(AnnotationRef::Annotation(from), open_arrows());
        let to = doc
            .add_annotation(Annotation::Note {
                text: "TO".into(),
                at: V(50.0, 50.0),
                leaders: vec![Leader::to(Anchor::Point(a)), Leader::to(Anchor::Point(b))],
                style: NoteStyle {
                    wrap: Some(12.0),
                    ..NoteStyle::default()
                },
            })
            .unwrap();
        let mut ed = Editor::new(doc);
        let look = look_of(&ed.doc, Annotated::Model(AnnotationRef::Annotation(from))).unwrap();
        let depth = ed.history.undo_depth();
        assert!(ed.match_properties(&look, Annotated::Model(AnnotationRef::Annotation(to))));
        assert_eq!(ed.history.undo_depth(), depth + 1);
        match ed.doc.annotation(to).unwrap() {
            Annotation::Note {
                text,
                at,
                leaders,
                style,
            } => {
                assert_eq!((text.as_str(), *at), ("TO", V(50.0, 50.0)));
                assert_eq!(style.frame, NoteFrame::Box);
                assert!(style.bold);
                assert_eq!(style.wrap, Some(12.0), "its own width");
                assert_eq!(leaders.len(), 2);
                assert!(
                    leaders
                        .iter()
                        .all(|l| l.end == LeaderEnd::Dot && !l.shoulder)
                );
                assert_eq!(
                    leaders[0].to,
                    Anchor::Point(a),
                    "still pointing where it did"
                );
            }
            other => panic!("a note: {other:?}"),
        }
        assert_eq!(
            ed.doc.style_override(AnnotationRef::Annotation(to)),
            open_arrows()
        );
        // Again: nothing to do, no step.
        assert!(!ed.match_properties(&look, Annotated::Model(AnnotationRef::Annotation(to))));
        assert_eq!(ed.history.undo_depth(), depth + 1);
        // A dimension takes the settings over the drafting style.
        assert!(ed.match_properties(&look, Annotated::Model(AnnotationRef::Dimension(dim))));
        assert_eq!(
            ed.doc.style_override(AnnotationRef::Dimension(dim)),
            open_arrows()
        );
        assert_eq!(ed.history.undo_depth(), depth + 2);
        ed.undo();
        assert!(
            ed.doc
                .style_override(AnnotationRef::Dimension(dim))
                .is_empty()
        );
        // The two notes and nothing else are alike now.
        let like = similar(&ed.doc, Annotated::Model(AnnotationRef::Annotation(to)));
        assert_eq!(
            like,
            vec![
                Annotated::Model(AnnotationRef::Annotation(from)),
                Annotated::Model(AnnotationRef::Annotation(to)),
            ]
        );
    }

    #[test]
    fn sheet_annotations_are_alike_by_kind_and_look() {
        let mut doc = Document::new();
        let a = doc.add_point(V(0.0, 0.0));
        let b = doc.add_point(V(1000.0, 0.0));
        doc.add_line(a, b).unwrap();
        let crop = Bounds {
            min: V(-500.0, -500.0),
            max: V(1500.0, 500.0),
        };
        let view = doc.add_view(View::new("Plan", crop, 10.0));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let sheet = doc.add_sheet(s);
        let port = doc.tie_viewport(sheet, 0).unwrap();
        let height = doc.draft_style().text_height;
        let mut note = |text: &str, style: NoteStyle, look: StyleOverride| {
            let a = SheetAnnotation::Note {
                text: text.into(),
                at: V(50.0, 50.0),
                leaders: Vec::new(),
                style,
                look,
            };
            doc.add_sheet_annotation(sheet, a).unwrap()
        };
        let plain = note("PLAIN", NoteStyle::default(), StyleOverride::default());
        let box_a = note("A", boxed(), StyleOverride::default());
        let box_b = note("B", boxed(), StyleOverride::default());
        // The drawing's text height, said twice over: the same height as drawn.
        let box_c = note(
            "C",
            NoteStyle {
                height: Some(height),
                wrap: None,
                ..boxed()
            },
            StyleOverride::default(),
        );
        let tall = note("TALL", boxed(), open_arrows());
        let measure = Constraint::Distance { a, b, value: 0.0 };
        let dim = doc
            .add_sheet_annotation(sheet, SheetAnnotation::dimension(port, measure, None))
            .unwrap();
        let on = |id| Annotated::Sheet(sheet, id);
        assert_eq!(
            similar(&doc, on(box_a)),
            vec![on(box_a), on(box_b), on(box_c)]
        );
        assert_eq!(similar(&doc, on(plain)), vec![on(plain)]);
        assert_eq!(similar(&doc, on(tall)), vec![on(tall)]);
        assert_eq!(similar(&doc, on(dim)), vec![on(dim)]);
        // A note's look on a sheet dimension: its arrows and height, one step.
        let mut ed = Editor::new(doc);
        let look = look_of(&ed.doc, on(tall)).unwrap();
        let depth = ed.history.undo_depth();
        assert!(ed.match_properties(&look, on(dim)));
        assert_eq!(ed.history.undo_depth(), depth + 1);
        assert_eq!(
            ed.doc.sheet_annotation(sheet, dim).unwrap().look(),
            open_arrows()
        );
        assert!(!ed.match_properties(&look, on(dim)));
        assert_eq!(ed.history.undo_depth(), depth + 1);
    }
}
