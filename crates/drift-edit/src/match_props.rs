//! Match properties and Select similar, for notes and dimensions in the model and on sheets:
//! how one looks given to another (never its words), and finding the others that look like
//! it.

use drift_core::{
    Annotation, AnnotationRef, ArrowStyle, Attach, Document, LeaderEnd, NoteFrame, NoteStyle,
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
    pub size: Option<f64>,
    pub attach: Attach,
}

impl LeaderLook {
    fn of(l: &drift_core::Leader) -> Self {
        Self {
            end: l.end,
            shoulder: l.shoulder,
            shoulder_len: l.shoulder_len,
            size: l.size,
            attach: l.attach,
        }
    }
}

/// How a note or dimension looks, taken from one to give to others: its own settings over
/// the drafting style and, of a note, how its text is set and how its first leader ends.
/// Never its words, where it is, or what it points at.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub over: StyleOverride,
    /// A note's text settings (`None`: taken from a dimension).
    pub note: Option<NoteStyle>,
    /// A note's first leader (`None`: it has none).
    pub leader: Option<LeaderLook>,
}

impl Look {
    /// `style` with this look's text settings. The width the text wraps to, its angle and its
    /// parts stay the note's own ([`NoteStyle::shared`]). From a dimension a note takes only the text
    /// height, which is in the settings over the drafting style ([`Look::over_for`]).
    fn note_style(&self, style: NoteStyle) -> NoteStyle {
        match &self.note {
            Some(from) => style.like(from),
            None => NoteStyle {
                height: None,
                ..style
            },
        }
    }

    /// The settings over the drafting style this look gives a note (`note`) or a dimension
    /// that has `own`. Between two of a kind, all of them. From a note to a dimension or the
    /// other way, only what both have: the text height, the arrow size and the colour. The
    /// rest (a dimension's arrows, extension lines, zeros and second units) one of them
    /// hasn't got to give, so the other keeps its own.
    fn over_for(&self, note: bool, own: StyleOverride) -> StyleOverride {
        if note == self.note.is_some() {
            return self.over;
        }
        StyleOverride {
            text_height: self
                .note
                .as_ref()
                .and_then(|n| n.height)
                .or(self.over.text_height),
            arrow_size: self.over.arrow_size,
            color: self.over.color,
            ..own
        }
    }

    fn lead(&self, leader: &mut drift_core::Leader) {
        if let Some(from) = self.leader {
            leader.end = from.end;
            leader.shoulder = from.shoulder;
            leader.shoulder_len = from.shoulder_len;
            leader.size = from.size;
            leader.attach = from.attach;
        }
    }
}

/// What Select similar compares: the kind, and the look as it is drawn (the drawing's
/// drafting style with the annotation's own settings in place).
#[derive(Clone, Debug, PartialEq)]
enum Alike {
    Note {
        height: f64,
        frame: NoteFrame,
        bold: bool,
        italic: bool,
        underline: bool,
        font: Option<drift_core::TextFont>,
    },
    Dimension {
        height: f64,
        /// The heads at its two ends, as drawn.
        arrows: [ArrowStyle; 2],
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
        underline: style.underline,
        font: style.font.clone(),
    }
}

fn dimension_alike(doc: &Document, c: &drift_core::Constraint, over: StyleOverride) -> Alike {
    let style = over.apply(&doc.draft_style());
    Alike::Dimension {
        height: style.text_height,
        // (A radius has one end: whatever is set for a second is never drawn.)
        arrows: match c {
            drift_core::Constraint::Radius { .. } => [style.arrow; 2],
            _ => [style.arrow, style.arrow_far.unwrap_or(style.arrow)],
        },
    }
}

fn alike(doc: &Document, of: Annotated) -> Option<Alike> {
    match of {
        Annotated::Model(r @ AnnotationRef::Dimension(id)) => doc
            .constraint(id)
            .filter(|c| c.is_dimension())
            .map(|c| dimension_alike(doc, c, doc.style_override(r))),
        Annotated::Model(r @ AnnotationRef::Annotation(id)) => match doc.annotation(id)? {
            Annotation::Note { style, .. } => Some(note_alike(doc, style, doc.style_override(r))),
            _ => None,
        },
        Annotated::Sheet(sheet, id) => match doc.sheet_annotation(sheet, id)? {
            SheetAnnotation::Note { style, look, .. } => Some(note_alike(doc, style, *look)),
            SheetAnnotation::Dimension { measure, look, .. } => {
                Some(dimension_alike(doc, measure, *look))
            }
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => None,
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
                note: Some(style.clone()),
                leader: leaders.first().map(LeaderLook::of),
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
                note: Some(style.clone()),
                leader: leaders.first().map(|l| LeaderLook::of(&l.leader)),
            }),
            SheetAnnotation::Dimension { look, .. } => Some(Look {
                over: *look,
                note: None,
                leader: None,
            }),
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => None,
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
        .filter(|a| alike(doc, *a).as_ref() == Some(&want))
        .collect()
}

impl Editor {
    /// Give `to` the look `look`, as one undoable step. One of the same kind takes all of it;
    /// a note from a dimension, or a dimension from a note, only what both have
    /// ([`Look::over_for`]). False (and no step) if `to` isn't a note or a dimension, or
    /// looks that way already.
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
                let over = look.over_for(note.is_some(), self.doc.style_override(r));
                if same_note && self.doc.style_override(r) == over {
                    return false;
                }
                self.doc.begin();
                if let Some((id, a)) = note
                    && self.doc.set_annotation(id, a).is_err()
                {
                    self.doc.rollback();
                    self.sync();
                    return false;
                }
                self.doc.set_style_override(r, over);
                self.commit("Match properties")
            }
            Annotated::Sheet(sheet, id) => {
                let Some(mut a) = self.doc.sheet_annotation(sheet, id).cloned() else {
                    return false;
                };
                let was = a.clone();
                let is_note = matches!(a, SheetAnnotation::Note { .. });
                a.set_look(look.over_for(is_note, a.look()));
                if let SheetAnnotation::Note { leaders, style, .. } = &mut a {
                    leaders.iter_mut().for_each(|l| look.lead(&mut l.leader));
                    *style = look.note_style(style.clone());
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
        // A dimension takes what a note has to give (here the text height) and keeps the
        // settings only a dimension has: its own arrows and zeros.
        let own = StyleOverride {
            arrow: Some(ArrowStyle::Tick),
            trailing_zeros: Some(true),
            alt_units: Some(None),
            ..StyleOverride::default()
        };
        let r = AnnotationRef::Dimension(dim);
        ed.doc.set_style_override(r, own);
        assert!(ed.match_properties(&look, Annotated::Model(r)));
        assert_eq!(
            ed.doc.style_override(r),
            StyleOverride {
                text_height: Some(5.0),
                ..own
            }
        );
        assert_eq!(ed.history.undo_depth(), depth + 2);
        // And a dimension gives a note its text height, arrow size and colour only: the
        // note keeps its frame, and takes none of the dimension's arrows or zeros.
        let from_dim = look_of(&ed.doc, Annotated::Model(r)).unwrap();
        let plain = ed
            .doc
            .add_annotation(Annotation::Note {
                text: "PLAIN".into(),
                at: V(80.0, 80.0),
                leaders: Vec::new(),
                style: NoteStyle {
                    height: Some(9.0),
                    ..boxed()
                },
            })
            .unwrap();
        let plain_r = AnnotationRef::Annotation(plain);
        assert!(ed.match_properties(&from_dim, Annotated::Model(plain_r)));
        assert_eq!(
            ed.doc.style_override(plain_r),
            StyleOverride {
                text_height: Some(5.0),
                ..StyleOverride::default()
            }
        );
        match ed.doc.annotation(plain).unwrap() {
            Annotation::Note { style, .. } => {
                assert_eq!(style.height, None, "the height is the dimension's now");
                assert_eq!((style.frame, style.bold), (NoteFrame::Box, true));
            }
            other => panic!("a note: {other:?}"),
        }
        ed.undo();
        ed.undo();
        assert_eq!(ed.doc.style_override(r), own);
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
                reads: None,
                keynote: None,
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
        // A note's look on a sheet dimension: its text height, in one step. The arrows
        // are the dimension's own, which a note has none of to give.
        let mut ed = Editor::new(doc);
        let look = look_of(&ed.doc, on(tall)).unwrap();
        let depth = ed.history.undo_depth();
        assert!(ed.match_properties(&look, on(dim)));
        assert_eq!(ed.history.undo_depth(), depth + 1);
        assert_eq!(
            ed.doc.sheet_annotation(sheet, dim).unwrap().look(),
            StyleOverride {
                text_height: Some(5.0),
                ..StyleOverride::default()
            }
        );
        // A plain note leaves a dimension's own settings as they are: nothing to do.
        let plain_look = look_of(&ed.doc, on(plain)).unwrap();
        let mut d = ed.doc.sheet_annotation(sheet, dim).unwrap().clone();
        let own = StyleOverride {
            arrow: Some(ArrowStyle::Open),
            alt_units: Some(None),
            ..StyleOverride::default()
        };
        d.set_look(own);
        ed.set_sheet_annotation(sheet, dim, d, "Arrows").unwrap();
        assert!(!ed.match_properties(&plain_look, on(dim)));
        assert_eq!(ed.doc.sheet_annotation(sheet, dim).unwrap().look(), own);
        let look = look_of(&ed.doc, on(tall)).unwrap();
        let depth = ed.history.undo_depth();
        assert!(ed.match_properties(&look, on(dim)));
        assert_eq!(
            ed.doc.sheet_annotation(sheet, dim).unwrap().look(),
            StyleOverride {
                text_height: Some(5.0),
                ..own
            }
        );
        assert!(!ed.match_properties(&look, on(dim)));
        assert_eq!(ed.history.undo_depth(), depth + 1);
    }

    #[test]
    fn match_properties_carries_a_leaders_size_and_attachment() {
        let mut doc = Document::new();
        let lead = Leader {
            size: Some(4.5),
            attach: Attach::Underline,
            ..Leader::to(Anchor::Free(V(0.0, 0.0)))
        };
        let mut note = |leaders| {
            doc.add_annotation(Annotation::Note {
                text: "N".into(),
                at: V(10.0, 10.0),
                leaders,
                style: NoteStyle::default(),
            })
            .unwrap()
        };
        let from = note(vec![lead]);
        let to = note(vec![Leader::to(Anchor::Free(V(5.0, 5.0))); 2]);
        let mut ed = Editor::new(doc);
        let look = look_of(&ed.doc, Annotated::Model(AnnotationRef::Annotation(from))).unwrap();
        assert!(ed.match_properties(&look, Annotated::Model(AnnotationRef::Annotation(to))));
        let Some(Annotation::Note { leaders, .. }) = ed.doc.annotation(to) else {
            panic!("the note");
        };
        assert!(
            leaders
                .iter()
                .all(|l| l.size == Some(4.5) && l.attach == Attach::Underline)
        );
    }

    #[test]
    fn select_similar_tells_apart_dimensions_by_their_second_head() {
        let mut doc = Document::new();
        let a = doc.add_point(V(0.0, 0.0));
        let mut dims = Vec::new();
        for k in 1..=3 {
            let b = doc.add_point(V(100.0 * f64::from(k), 0.0));
            let value = 100.0 * f64::from(k);
            let dim = Constraint::Distance { a, b, value };
            dims.push(AnnotationRef::Dimension(doc.add_constraint(dim).unwrap()));
        }
        let far = |arrow_far| StyleOverride {
            arrow_far,
            ..StyleOverride::default()
        };
        doc.set_style_override(dims[1], far(Some(ArrowStyle::OpenDot)));
        // The same head as the first end's is no difference: they are drawn alike.
        doc.set_style_override(dims[2], far(Some(doc.draft_style().arrow)));
        let like = |r| similar(&doc, Annotated::Model(r));
        assert_eq!(like(dims[0]), [dims[0], dims[2]].map(Annotated::Model));
        assert_eq!(like(dims[1]), [Annotated::Model(dims[1])]);
        // A radius never draws a second head, so one set there is no difference.
        let radii = [10.0, 20.0].map(|value| {
            let curve = doc.add_circle(a, value).unwrap();
            let c = Constraint::Radius { curve, value };
            AnnotationRef::Dimension(doc.add_constraint(c).unwrap())
        });
        doc.set_style_override(radii[1], far(Some(ArrowStyle::OpenDot)));
        let like = similar(&doc, Annotated::Model(radii[0]));
        assert!(radii.iter().all(|r| like.contains(&Annotated::Model(*r))));
    }
}
