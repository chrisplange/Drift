//! The model that comes back from Blender, drawn at the drawing's own section and elevation
//! marks ([`Editor::update_at_marks`]). `drift_io::model::marks` draws; this says what is wanted,
//! and where a view goes that there was none of.
//!
//! - **A mark that points nowhere** gets a view: its curves on the Model layers, clear of all there
//!   is, a view round them, and the mark pointed at that. So does each way an elevation mark looks.
//! - **A view is its mark's while the mark points at it.** It is drawn again in place, cut where the
//!   mark now is.
//! - **A mark that points at a view of the user's** is left alone, and so is that view.
//! - **A view whose mark is gone**, or points elsewhere, stays as it was last drawn. That is said once.

use std::collections::BTreeSet;

use drift_core::{
    Annotation, AnnotationId, Bounds, DVec2, Document, DocumentError, MarkCut, ModelId,
    ModelSource, ModelView, View, ViewId, sheets,
};
use drift_draft::page::text_width;
use drift_io::model::{AtMark, Model, ModelFile, VIEW_MARGIN, Wanted};

use crate::editor::Editor;
use crate::labels::{dimension_anchor, label_world};
use crate::model_views::ModelReport;

/// The paper (mm) a view made from a mark is scaled to fit.
pub const ROOM: DVec2 = DVec2::new(180.0, 120.0);

/// The name of a view made from a mark (from way `k` of an elevation's): `Section A`,
/// `Elevation 1`.
pub fn mark_name(a: &Annotation, k: usize) -> String {
    let (kind, label) = match a {
        Annotation::Section { label, .. } => ("Section", label.clone()),
        Annotation::Elevation { .. } => (
            "Elevation",
            a.arms()
                .get(k)
                .map_or(String::new(), |arm| arm.label.clone()),
        ),
        _ => ("View", String::new()),
    };
    match label.trim() {
        "" => kind.to_owned(),
        l => format!("{kind} {l}"),
    }
}

/// What the marks ask of the model, and what there is to say of those that get nothing.
#[derive(Default)]
struct Asked {
    wanted: Wanted,
    notes: Vec<String>,
}

/// The view a way of a mark points at, if there is one.
fn points_at(doc: &Document, a: &Annotation, arm: usize) -> Option<ViewId> {
    let (view, _) = *a.links().get(arm)?;
    view.filter(|v| doc.view(*v).is_some())
}

/// The mark and which of its ways a view of the record is of now, or why it is none's.
fn mark_of(doc: &Document, v: &ModelView) -> Result<(AnnotationId, usize), String> {
    let cut = v.mark.as_ref().ok_or("it is at no mark")?;
    let own = cut.mark.and_then(|id| Some((id, doc.annotation(id)?)));
    let Some(view) = v.view.filter(|w| doc.view(*w).is_some()) else {
        // (The view was deleted, but not what it showed: it gets another.)
        let arm = cut.arm as usize;
        return match own {
            Some((id, a)) if points_at(doc, a, arm).is_none() => Ok((id, arm)),
            Some(_) => Err("its mark points at another view now".into()),
            None => Err(gone(cut)),
        };
    };
    let way = |id: AnnotationId| {
        let links = doc.annotation(id)?.links();
        Some((id, links.iter().position(|(to, _)| *to == Some(view))?))
    };
    let another = || doc.marks_of_view(view).into_iter().find_map(way);
    match cut.mark.and_then(way).or_else(another) {
        Some(found) => Ok(found),
        None if own.is_some() => Err("its mark doesn\u{2019}t point at it any more".into()),
        None => Err(gone(cut)),
    }
}

/// Why a view without its mark stays; nothing if that was said before.
fn gone(cut: &MarkCut) -> String {
    match cut.mark {
        Some(_) => "its mark was deleted".into(),
        None => String::new(),
    }
}

/// Whether no mark asks for a view, new or drawn before.
fn asks_nothing(wanted: &Wanted) -> bool {
    wanted.new.is_empty() && !wanted.views.iter().any(Result::is_ok)
}

fn asked(doc: &Document, source: Option<&ModelSource>) -> Asked {
    let mut out = Asked::default();
    let mut drawn: BTreeSet<(AnnotationId, usize)> = BTreeSet::new();
    let at = |id: AnnotationId, arm: usize| -> Option<AtMark> {
        let a = doc.annotation(id)?;
        Some(AtMark {
            name: mark_name(a, arm),
            cut: MarkCut::of(id, a).into_iter().nth(arm)?,
        })
    };
    for v in source.iter().flat_map(|s| &s.views) {
        // (One whose lines were all deleted is no more.)
        if !v
            .curves
            .iter()
            .filter_map(|c| c.id)
            .any(|id| doc.contains(id))
        {
            out.wanted.views.push(Err(String::new()));
            continue;
        }
        let of = mark_of(doc, v).and_then(|(id, arm)| {
            // (Two views can't be one mark's: the first is.)
            if !drawn.insert((id, arm)) {
                return Err("its mark has another view".into());
            }
            at(id, arm).ok_or_else(|| "its mark has no length".into())
        });
        out.wanted.views.push(of);
    }
    for (id, a) in doc.annotations().filter(|(_, a)| a.set().is_some()) {
        for arm in 0..a.links().len() {
            if drawn.contains(&(id, arm)) {
                continue;
            }
            match points_at(doc, a, arm).and_then(|v| doc.view(v)) {
                Some(view) => out.notes.push(format!(
                    "{} points at the view \u{201c}{}\u{201d} already, so none was drawn for it",
                    mark_name(a, arm),
                    view.name
                )),
                None => out.wanted.new.extend(at(id, arm)),
            }
        }
    }
    out
}

impl Editor {
    /// The record of the views at marks, if there are any.
    fn model_at_marks(&self) -> Option<(ModelId, &ModelSource)> {
        let mut all = self.doc.models().filter(|(_, m)| m.at_marks());
        all.find(|(id, _)| self.doc.model_is_drawn(*id))
    }

    /// Where the marks have a model cut, if the views of it aren't as the file with this sum has
    /// them there: a mark has no view yet, or was moved, or they were drawn from another file.
    pub fn marks_behind(&self, hash: u64) -> Option<Vec<MarkCut>> {
        let source = self.model_at_marks().map(|(_, m)| m);
        let Wanted { views, new } = asked(&self.doc, source).wanted;
        let was = source.iter().flat_map(|m| &m.views);
        // (What this file drew nothing for, it won't now.)
        let tried = source.filter(|m| m.hash == hash);
        let tried = |cut: &MarkCut| {
            let mut undrawn = tried.iter().flat_map(|m| &m.undrawn);
            undrawn.any(|u| (u.mark, u.arm) == (cut.mark, cut.arm) && u.is_as(cut))
        };
        let moved = was.zip(&views).any(|(v, at)| match (&v.mark, at) {
            (Some(was), Ok(at)) => !was.is_as(&at.cut) && !tried(&at.cut),
            _ => false,
        });
        let another = source.is_some_and(|m| m.hash != hash) && views.iter().any(Result::is_ok);
        let unseen = new.iter().any(|at| !tried(&at.cut));
        let drawn = views.into_iter().flatten();
        (another || moved || unseen).then(|| drawn.chain(new).map(|at| at.cut).collect())
    }

    /// Whether some mark asks for a view that the file last drawn from had nothing for.
    pub fn marks_undrawn(&self) -> bool {
        let source = self.model_at_marks();
        source.is_some_and(|(_, m)| !m.undrawn.is_empty())
    }

    /// Why no model is drawn at a mark, if none is and there is nothing to draw one at.
    pub fn no_marks_to_draw(&self) -> Option<String> {
        if self.model_at_marks().is_some() {
            return None;
        }
        let Asked { wanted, notes } = asked(&self.doc, None);
        if !wanted.new.is_empty() {
            return None;
        }
        Some(match &notes[..] {
            [] => NO_MARK.into(),
            [first, more @ ..] => {
                let more = match more.len() {
                    0 => String::new(),
                    n => format!(", nor for {n} more that do"),
                };
                format!(
                    "{first}{more}. Take the view away from the mark in the Inspector to have it \
                     drawn"
                )
            }
        })
    }

    /// Whether there is a mark to draw a model at, or a view at one to draw again: with none,
    /// [`update_at_marks`](Self::update_at_marks) is refused. (A record of views at marks can
    /// outlast its marks and its views.)
    pub fn draws_at_marks(&self) -> bool {
        let known = self.model_at_marks().map(|(_, m)| m);
        !asks_nothing(&asked(&self.doc, known).wanted)
    }

    /// What [`update_at_marks`](Self::update_at_marks) would do, or why it can't.
    pub fn plan_at_marks(&self, model: &Model, file: &ModelFile) -> Result<ModelReport, String> {
        let mut trial = Editor::new(self.doc.clone());
        trial.prefs = self.prefs.clone();
        trial.update_at_marks(model, file)
    }

    /// Draw a model that is in the drawing's coordinates at each of its section and elevation
    /// marks: again in place where that was done before, and beside the drawing where it wasn't.
    /// One step; refused, nothing changes.
    pub fn update_at_marks(
        &mut self,
        model: &Model,
        file: &ModelFile,
    ) -> Result<ModelReport, String> {
        let known = self.model_at_marks().map(|(id, m)| (id, m.clone()));
        let Asked { wanted, notes } = asked(&self.doc, known.as_ref().map(|(_, m)| m));
        if asks_nothing(&wanted) {
            return Err(NO_MARK.into());
        }
        let source = match &known {
            Some((_, m)) => m.clone(),
            None => model.record_at_marks(file, METER),
        };
        let mut to = model.redraw_at_marks(&source, file, &wanted)?;
        // (Why one stays is said once.)
        for (v, _) in to
            .views
            .iter_mut()
            .zip(&wanted.views)
            .filter(|(_, at)| at.is_err())
        {
            if let Some(cut) = &mut v.stays.mark {
                cut.mark = None;
            }
        }
        if to.new.is_empty() && !to.views.iter().any(|v| v.now.is_ok()) {
            let stays = to.views.iter().filter_map(|v| v.now.as_ref().err());
            let why = stays.chain(&to.notes).find(|why| !why.is_empty()).cloned();
            return Err(why.unwrap_or_else(|| "there is nothing of it at the marks".into()));
        }
        self.set_out(&source, &mut to.new);
        to.notes.extend(notes);
        self.put_model_views(known.map(|(id, _)| id), &to)
    }

    /// About where there is text: the drawing's own, its notes' and other labels', and its
    /// dimensions'. (No less than it takes, whichever way it is set or turned.)
    fn written(&self) -> Vec<Bounds> {
        let doc = &self.doc;
        let style = doc.draft_style();
        let round = |at: DVec2, text: &str, height: f64, wrap: Option<f64>| {
            let lines = text.lines().map(|l| {
                let wide = text_width(l, height).max(height);
                wrap.map_or(wide, |w| wide.min(w))
            });
            let wide = lines.fold(height, f64::max);
            Bounds::from_center_half_size(at, DVec2::splat(wide + 2.0 * height))
        };
        let usual = style.text_world_height();
        let own = doc
            .texts()
            .map(|(_, t)| round(t.at, &t.text, t.height, t.wrap));
        let labels = doc.annotations().filter_map(|(_, a)| {
            let at = label_world(doc, a)?;
            Some(match a {
                Annotation::Note { text, style: s, .. } => {
                    let height = s.height.map_or(usual, |h| h * style.scale);
                    round(at, text, height, s.wrap.map(|w| w * style.scale))
                }
                _ => round(at, SOME_LABEL, usual, None),
            })
        });
        let dimensions = doc.constraints().filter_map(|(id, c)| {
            let at = dimension_anchor(doc, c)? + doc.model_placement(id)?;
            Some(round(at, SOME_LABEL, usual, None))
        });
        own.chain(labels).chain(dimensions).collect()
    }

    /// Say where views there were none of go: in a row to the right of all there is, on the level
    /// of those there are, so floors line up.
    pub(crate) fn set_out(&self, source: &ModelSource, new: &mut [drift_io::model::ViewNow]) {
        let doc = &self.doc;
        let mut all = self.bounds();
        let plan = all;
        let crops = doc.views().map(|(_, v)| v.crop());
        let under = doc.underlays().map(|(_, u)| u.bounds());
        for b in crops.chain(under).filter(|b| !b.is_empty()) {
            all.include(b.min);
            all.include(b.max);
        }
        for (id, a) in doc.annotations() {
            let points = MarkCut::of(id, a).into_iter().flat_map(|c| c.line);
            points.for_each(|p| all.include(p));
        }
        // (Hidden, it is there all the same.)
        for b in doc
            .iter()
            .filter_map(|(id, _)| doc.shape(id))
            .map(|s| s.bounds())
        {
            all.include(b.min);
            all.include(b.max);
        }
        for b in self.written() {
            all.include(b.min);
            all.include(b.max);
        }
        let mut right = if all.is_empty() { 0.0 } else { all.max.x };
        let mut level = source.views.first().map(|v| v.at.y);
        let drawing_scale = doc.draft_style().scale;
        let imperial = !doc.units().length.is_metric();
        for now in new {
            let b = now.view.bounds;
            let room = margin(b);
            // (The room between two is as much again, for dimensions.)
            let x = right + 2.0 * room - b.min.x;
            let y = *level.get_or_insert_with(|| {
                let middle = if plan.is_empty() {
                    0.0
                } else {
                    plan.center().y
                };
                (middle - b.center().y).round()
            });
            now.view.at = DVec2::new(x.round(), y);
            now.view.scale = sheets::new_view_scale(crop(b).size(), ROOM, imperial, drawing_scale);
            right = now.view.at.x + b.max.x + room;
        }
    }
}

/// As long as what a dimension or a callout says.
const SOME_LABEL: &str = "00000 mm";

const NO_MARK: &str = "the drawing has no section or elevation mark to draw it at";

/// Millimeters to one unit of the file the add-on writes.
const METER: f64 = 1000.0;

/// The room a view has round what it draws.
fn margin(drawn: Bounds) -> f64 {
    drawn.size().max_element() * VIEW_MARGIN
}

fn crop(drawn: Bounds) -> Bounds {
    let room = margin(drawn);
    Bounds {
        min: drawn.min - room,
        max: drawn.max + room,
    }
}

/// Make the view round what a camera of the file sees, just drawn for the first time, and call
/// it as the camera is called.
pub(crate) fn view_of_camera(doc: &mut Document, v: &mut ModelView, camera: &str) {
    let own = crop(v.bounds);
    let there = Bounds {
        min: own.min + v.at,
        max: own.max + v.at,
    };
    let view = View::new(camera, there, v.scale);
    v.view = Some(doc.add_view(view.annotated_for(doc.draft_style().scale)));
}

/// Make the view round one just drawn at a mark, and point the mark at it.
pub(crate) fn view_at_mark(doc: &mut Document, v: &mut ModelView) -> Result<(), DocumentError> {
    let Some((id, arm, mut a)) = v.mark.as_ref().and_then(|cut| {
        let id = cut.mark?;
        Some((id, cut.arm as usize, doc.annotation(id)?.clone()))
    }) else {
        return Ok(());
    };
    let own = crop(v.bounds);
    let there = Bounds {
        min: own.min + v.at,
        max: own.max + v.at,
    };
    let view = View::new(mark_name(&a, arm), there, v.scale);
    let made = doc.add_view(view.annotated_for(doc.draft_style().scale));
    if let Some((view, port)) = a.links_mut().into_iter().nth(arm) {
        (*view, *port) = (Some(made), None);
    }
    v.view = Some(made);
    doc.set_annotation(id, a)
}
