//! Copying a sheet's own annotations (Copy, Paste and Duplicate on a sheet), and moving them
//! along with other things picked there.

use drift_core::{
    Anchor, DVec2, PortId, Sheet, SheetAnnotation, SheetAnnotationId, SheetId, SheetLeader, ViewId,
};

use crate::editor::{EditError, Editor};
use crate::sheet_leaders::{port_at, stand_in_ports};

/// Annotations copied off a sheet, with the view each viewport they were tied to showed. They
/// hold ids of the drawing they came from, so they are only good in that drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetCopies {
    pub from: SheetId,
    items: Vec<SheetAnnotation>,
    ports: Vec<(PortId, ViewId)>,
    /// Where each note's leaders pointed on the paper.
    tips: Vec<Vec<Option<DVec2>>>,
}

impl SheetCopies {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// [`SheetCopies`] as they would be put down on a sheet: `sheet` is that sheet with an id on every
/// viewport they need (a stand-in where it has none yet), for laying them out before they
/// are there.
#[derive(Clone, Debug)]
pub struct FittedCopies {
    pub sheet: Sheet,
    pub items: Vec<SheetAnnotation>,
    /// Dimensions left out: the sheet doesn't show their view, or their geometry went.
    pub left: usize,
}

/// `a` moved whole by `by` (paper mm), as part of a group: a note with its leaders' paper
/// tips (one through a view stays on what it points at), or a dimension's label (from
/// `label_now` if it hasn't been placed).
pub fn moved_whole(a: &SheetAnnotation, by: DVec2, label_now: Option<DVec2>) -> SheetAnnotation {
    let mut a = crate::sheet_annotations::moved(a, by, label_now);
    if let SheetAnnotation::Note { leaders, .. } = &mut a {
        for l in leaders.iter_mut().filter(|l| l.port.is_none()) {
            if let Anchor::Free(p) = &mut l.leader.to {
                *p += by;
            }
        }
    }
    a
}

/// `a` with each viewport it is tied to swapped for `f` of it.
pub(crate) fn with_ports(mut a: SheetAnnotation, f: &dyn Fn(PortId) -> PortId) -> SheetAnnotation {
    match &mut a {
        SheetAnnotation::Note { leaders, .. } => {
            for port in leaders.iter_mut().filter_map(|l| l.port.as_mut()) {
                *port = f(*port);
            }
        }
        SheetAnnotation::Dimension { port, .. } => *port = f(*port),
    }
    a
}

impl Editor {
    /// Copies of `items` of `sheet` (`None` if none are there). Give a dimension that hasn't
    /// been placed its label where it is now, so its copy can be moved from there.
    pub fn copy_sheet_annotations(
        &self,
        sheet: SheetId,
        items: impl IntoIterator<Item = SheetAnnotation>,
    ) -> Option<SheetCopies> {
        let s = self.doc.sheet(sheet)?;
        let items: Vec<SheetAnnotation> = items.into_iter().collect();
        let mut ports: Vec<(PortId, ViewId)> = Vec::new();
        for id in items.iter().flat_map(SheetAnnotation::ports) {
            if let Some((_, p)) = s.port(id)
                && ports.iter().all(|(known, _)| *known != id)
            {
                ports.push((id, p.view));
            }
        }
        let tips = items
            .iter()
            .map(|a| match a {
                SheetAnnotation::Note { leaders, .. } => leaders
                    .iter()
                    .map(|l| self.doc.sheet_leader_tip(s, l))
                    .collect(),
                SheetAnnotation::Dimension { .. } => Vec::new(),
            })
            .collect();
        (!items.is_empty()).then_some(SheetCopies {
            from: sheet,
            items,
            ports,
            tips,
        })
    }

    /// `copies` as they would be on `sheet`, moved by `by` (paper mm). Each stays tied through
    /// the viewport it was tied through, or on another sheet through one of the same view. A
    /// dimension with neither is left out. A note's leader that comes to another view (or had
    /// its own view left behind) points at what is there instead: geometry within `reach`
    /// (paper mm) of its tip, else that spot.
    pub fn fit_sheet_copies(
        &self,
        copies: &SheetCopies,
        sheet: SheetId,
        by: DVec2,
        reach: f64,
    ) -> Option<FittedCopies> {
        let now = self.doc.sheet(sheet)?;
        let s = stand_in_ports(now);
        let mut map: Vec<(PortId, usize)> = Vec::new();
        for (id, view) in &copies.ports {
            let index = now
                .viewports
                .iter()
                .position(|p| sheet == copies.from && p.id == Some(*id) && p.view == *view)
                .or_else(|| now.viewports.iter().position(|p| p.view == *view));
            map.extend(index.map(|i| (*id, i)));
        }
        let doc = &self.doc;
        let place = |p: PortId| map.iter().find(|(from, _)| *from == p).map(|(_, i)| *i);
        let leader = |l: &SheetLeader, tip: Option<DVec2>| -> Option<SheetLeader> {
            let Some(port) = l.port else {
                return Some(*l);
            };
            let tip = tip.map(|t| t + by);
            let own = place(port).filter(|_| doc.anchor_pos(&l.leader.to).is_some());
            let lands = tip.and_then(|t| port_at(doc, &s, t)).map(|(i, _)| i);
            if let Some(i) = own
                && lands.is_none_or(|at| at == i)
            {
                return Some(SheetLeader {
                    port: s.viewports[i].id,
                    ..*l
                });
            }
            let to = self.sheet_spot(&s, tip?, reach, true).leader(&s);
            let mut l = *l;
            l.port = to.port;
            l.leader.to = to.leader.to;
            Some(l)
        };
        let items: Vec<SheetAnnotation> = copies
            .items
            .iter()
            .zip(&copies.tips)
            .filter_map(|(a, tips)| match a {
                SheetAnnotation::Dimension { port, measure, .. } => {
                    let to = s.viewports[place(*port)?].id?;
                    measure
                        .entities()
                        .all(|e| doc.contains(e))
                        .then(|| moved_whole(&with_ports(a.clone(), &|_| to), by, None))
                }
                SheetAnnotation::Note { .. } => {
                    // (Moved first: a leader re-attached to the paper is where it goes already.)
                    let mut a = moved_whole(a, by, None);
                    if let SheetAnnotation::Note { leaders, .. } = &mut a {
                        *leaders = leaders
                            .iter()
                            .zip(tips)
                            .filter_map(|(l, tip)| leader(l, *tip))
                            .collect();
                    }
                    Some(a)
                }
            })
            .collect();
        let left = copies.items.len() - items.len();
        Some(FittedCopies {
            sheet: s,
            items,
            left,
        })
    }

    /// Put `copies` on `sheet`, moved by `by` (paper mm; `reach` as in
    /// [`Self::fit_sheet_copies`]), as one undoable step named `label`. Returns what was made
    /// (no step if nothing was).
    pub fn add_sheet_copies(
        &mut self,
        sheet: SheetId,
        copies: &SheetCopies,
        by: DVec2,
        reach: f64,
        label: &str,
    ) -> Result<Vec<SheetAnnotationId>, EditError> {
        let fitted = self
            .fit_sheet_copies(copies, sheet, by, reach)
            .ok_or_else(|| EditError::Invalid("the sheet is gone".into()))?;
        self.doc.begin();
        let mut made = Vec::new();
        for a in &fitted.items {
            let a = self.tie_stand_ins(sheet, &fitted.sheet, a.clone());
            // (One whose geometry changed kind since it was copied is left out.)
            if let Ok(id) = self.doc.add_sheet_annotation(sheet, a) {
                made.push(id);
            }
        }
        if made.is_empty() {
            self.doc.rollback();
            self.sync();
        } else {
            self.commit(label);
        }
        Ok(made)
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Bounds, Constraint, Document, SheetLeader, View, Viewport};

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// A line in a view on two sheets, and a third sheet without it; a dimension and a note
    /// with one tied and one paper leader on the first.
    fn setup() -> (Editor, [SheetId; 3], [SheetAnnotationId; 2]) {
        let mut doc = Document::new();
        let a = doc.add_point(V(0.0, 0.0));
        let b = doc.add_point(V(1000.0, 0.0));
        doc.add_line(a, b).unwrap();
        let bounds = Bounds {
            min: V(-100.0, -100.0),
            max: V(1100.0, 100.0),
        };
        let view = doc.add_view(View::new("Plan", bounds, 10.0));
        let sheets = [true, true, false].map(|shows| {
            let mut s = Sheet::new("S");
            if shows {
                s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
            }
            doc.add_sheet(s)
        });
        let port = doc.tie_viewport(sheets[0], 0).unwrap();
        let measure = Constraint::Distance { a, b, value: 1.0 };
        let dim = SheetAnnotation::dimension(port, measure, Some(V(0.0, -8.0)));
        let mut note = SheetAnnotation::note("SEE", V(100.0, 60.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut note {
            leaders.push(SheetLeader::through(port, Anchor::Point(a)));
            leaders.push(SheetLeader::on_paper(V(90.0, 50.0)));
        }
        let ids = [dim, note].map(|x| doc.add_sheet_annotation(sheets[0], x).unwrap());
        (Editor::new(doc), sheets, ids)
    }

    fn copies(ed: &Editor, sheet: SheetId, ids: &[SheetAnnotationId]) -> SheetCopies {
        let items = ids
            .iter()
            .map(|id| ed.doc.sheet_annotation(sheet, *id).unwrap().clone());
        ed.copy_sheet_annotations(sheet, items).unwrap()
    }

    #[test]
    fn copies_on_the_same_sheet_keep_their_ties_and_are_one_step() {
        let (mut ed, sheets, ids) = setup();
        let c = copies(&ed, sheets[0], &ids);
        let depth = ed.history.undo_depth();
        let made = ed
            .add_sheet_copies(sheets[0], &c, V(5.0, 7.0), 1.0, "Paste")
            .unwrap();
        assert_eq!(made.len(), 2);
        assert_eq!(ed.history.undo_depth(), depth + 1);
        let was = ed.doc.sheet_annotation(sheets[0], ids[0]).unwrap().clone();
        let SheetAnnotation::Dimension { port, label, .. } =
            ed.doc.sheet_annotation(sheets[0], made[0]).unwrap()
        else {
            panic!("a dimension")
        };
        assert_eq!(vec![*port], was.ports());
        assert_eq!(*label, Some(V(5.0, -1.0)));
        let SheetAnnotation::Note { at, leaders, .. } =
            ed.doc.sheet_annotation(sheets[0], made[1]).unwrap()
        else {
            panic!("a note")
        };
        assert_eq!(*at, V(105.0, 67.0));
        assert!(matches!(leaders[0].leader.to, Anchor::Point(_)));
        assert_eq!(leaders[1].leader.to, Anchor::Free(V(95.0, 57.0)));
        ed.undo();
        assert_eq!(ed.doc.sheet(sheets[0]).unwrap().annotations.len(), 2);
    }

    #[test]
    fn copies_tie_to_the_same_view_on_another_sheet() {
        let (mut ed, sheets, ids) = setup();
        let c = copies(&ed, sheets[0], &ids);
        let made = ed
            .add_sheet_copies(sheets[1], &c, DVec2::ZERO, 1.0, "Paste")
            .unwrap();
        assert_eq!(made.len(), 2);
        let s = ed.doc.sheet(sheets[1]).unwrap();
        let id = s.viewports[0].id.expect("tied now");
        assert!(id.0 < u32::MAX - 100, "a real id, not the stand-in");
        assert_eq!(s.annotations[&made[0]].ports(), vec![id]);
    }

    #[test]
    fn without_the_view_dimensions_are_left_out_and_a_tied_leader_is_the_papers() {
        let (mut ed, sheets, ids) = setup();
        let c = copies(&ed, sheets[0], &ids);
        assert_eq!(
            ed.fit_sheet_copies(&c, sheets[2], DVec2::ZERO, 1.0)
                .unwrap()
                .left,
            1
        );
        let made = ed
            .add_sheet_copies(sheets[2], &c, DVec2::ZERO, 1.0, "Paste")
            .unwrap();
        assert_eq!(made.len(), 1);
        let SheetAnnotation::Note { leaders, .. } =
            ed.doc.sheet_annotation(sheets[2], made[0]).unwrap()
        else {
            panic!("a note")
        };
        assert_eq!(leaders.len(), 2);
        assert_eq!(leaders[0].port, None);
        assert_eq!(leaders[0].leader.to, Anchor::Free(V(150.0, 150.0)));
        // Dimensions alone: nothing made, no step.
        let depth = ed.history.undo_depth();
        let c = copies(&ed, sheets[0], &ids[..1]);
        assert!(
            ed.add_sheet_copies(sheets[2], &c, DVec2::ZERO, 1.0, "Paste")
                .unwrap()
                .is_empty()
        );
        assert_eq!(ed.history.undo_depth(), depth);
    }

    #[test]
    fn a_leader_that_comes_to_another_view_points_at_what_is_there() {
        let (mut ed, sheets, ids) = setup();
        // A second view of another line, 100 mm under the first on the same sheet.
        let a = ed.doc.add_point(V(0.0, -5000.0));
        let b = ed.doc.add_point(V(1000.0, -5000.0));
        ed.doc.add_line(a, b).unwrap();
        let bounds = Bounds {
            min: V(-100.0, -5100.0),
            max: V(1100.0, -4900.0),
        };
        let view = ed.doc.add_view(View::new("Other", bounds, 10.0));
        let mut s = ed.doc.sheet(sheets[0]).unwrap().clone();
        s.viewports.push(Viewport::new(view, V(200.0, 50.0)));
        ed.doc.set_sheet(sheets[0], s);
        ed.sync();
        let c = copies(&ed, sheets[0], &ids[1..]);
        let put = |ed: &mut Editor, by| {
            let made = ed
                .add_sheet_copies(sheets[0], &c, by, 1.0, "Paste")
                .unwrap();
            let s = ed.doc.sheet(sheets[0]).unwrap();
            let SheetAnnotation::Note { leaders, .. } = &s.annotations[&made[0]] else {
                panic!("a note")
            };
            (leaders[0], s.viewports[1].id)
        };
        // Onto the other line's end: tied to it, through its view.
        let (l, port) = put(&mut ed, V(0.0, -100.0));
        assert!(port.is_some_and(|p| p.0 < u32::MAX - 100));
        assert_eq!(l.port, port);
        assert_eq!(l.leader.to, Anchor::Point(a));
        // Clear of it: that spot of the model.
        let (l, port) = put(&mut ed, V(0.0, -95.0));
        assert_eq!(l.port, port);
        let Anchor::Free(p) = l.leader.to else {
            panic!("{l:?}")
        };
        assert!(p.distance(V(0.0, -4950.0)) < 1e-6, "{p}");
    }
}
