//! Turning views on a sheet by quarter turns: the frame, and what on the paper goes round with it.

use std::collections::BTreeSet;

use drift_core::{
    Bounds, DVec2, Document, LeaderShape, PaperSymbol, PlacedView, QuarterTurn, Sheet,
    SheetAnnotation, SheetAnnotationId, SheetId, SheetItem,
};
use drift_draft::sheet::{drawing_area, fills_drawing_area};

use crate::editor::Editor;
use crate::sheet_leaders::port_at;

/// What a turn did, for the status bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turned {
    pub views: usize,
    /// North arrows that turned with their view.
    pub arrows: usize,
    /// There is one it can't tell whose it is, or that is locked: it stayed.
    pub check_arrow: bool,
    /// A frame runs past the drawing area.
    pub over: bool,
    /// A view that fills the drawing area takes in another part of the model.
    pub other_part: bool,
    /// It has its own crop and scale for that, not to change the sheets it is on too.
    pub own: bool,
}

/// The view whose north an arrow at `at` on `sheet` shows, as its viewport's index: the one it
/// stands in, or on the paper beside them the only one that isn't a detail.
pub fn arrow_view(doc: &Document, sheet: &Sheet, at: DVec2) -> Option<usize> {
    if let Some((i, _)) = port_at(doc, sheet, at) {
        return Some(i);
    }
    let whole = |i: &usize| {
        let view = sheet.viewports.get(*i).and_then(|p| doc.view(p.view));
        view.is_some_and(|v| v.detail.is_none())
    };
    let mut plans = (0..sheet.viewports.len()).filter(whole);
    plans.next().filter(|_| plans.next().is_none())
}

/// How far `placed` may move to be inside `area` again: a frame larger than it keeps to its lower
/// side.
fn back_in(frame: Bounds, area: Bounds) -> DVec2 {
    let mut by = DVec2::ZERO;
    for k in 0..2 {
        let (lo, hi) = (area.min[k] - frame.min[k], area.max[k] - frame.max[k]);
        by[k] = if lo <= hi { 0.0_f64.clamp(lo, hi) } else { lo };
    }
    by
}

/// How far what is `half` big (half of it) at `to` goes to be in `area`, if it was at `was`.
fn kept_in(was: DVec2, to: DVec2, half: DVec2, area: Bounds) -> DVec2 {
    let around = |at| Bounds::from_center_half_size(at, half);
    if area.contains(&around(was)) {
        back_in(around(to), area)
    } else {
        DVec2::ZERO
    }
}

/// Where what is `d` from the middle of something `half` big goes as that is turned by `turn`: round
/// with it, but itself level, so that a text `text` big (half of it) that stood clear of a side
/// stands as far clear of it still.
fn round(d: DVec2, turn: QuarterTurn, half: DVec2, text: DVec2) -> DVec2 {
    let mut out = turn.apply(d);
    for k in 0..2 {
        if d[k].abs() >= half[k] + text[k] {
            let to = if turn.is_sideways() { 1 - k } else { k };
            out[to] = out[to].signum() * (d[k].abs() - text[k] + text[to]);
        }
    }
    out
}

impl Editor {
    /// Turn the views `picked` of `sheet` (by their viewports' indices) by `by`, each about its
    /// middle, with what on the paper belongs to it: one undo step. `text` gives a note's text's box
    /// on the paper. What is locked stays.
    pub fn turn_views(
        &mut self,
        sheet: SheetId,
        picked: &BTreeSet<usize>,
        by: QuarterTurn,
        text: &dyn Fn(SheetAnnotationId) -> Option<Bounds>,
    ) -> Option<Turned> {
        let was = self.doc.sheet(sheet)?.clone();
        let area = drawing_area(&was);
        let views = self.doc.placed_views(&was);
        let stays = |doc: &Document, i: usize| {
            let item = was.view_item(i);
            item.is_some_and(|i| doc.stays_on_sheet(&was, i))
        };
        let picked: Vec<usize> = picked
            .iter()
            .copied()
            .filter(|i| *i < views.len() && !stays(&self.doc, *i))
            .collect();
        if picked.is_empty() || by == QuarterTurn::None {
            return None;
        }
        let mut done = Turned {
            views: picked.len(),
            ..Turned::default()
        };
        // Whose each north arrow is, and whether it stands on that view, before anything turns.
        let arrows: Vec<_> = (was.annotations.iter())
            .filter_map(|(id, a)| match a {
                SheetAnnotation::Symbol {
                    what: what @ PaperSymbol::NorthArrow { .. },
                    at,
                    angle,
                } => {
                    let on = port_at(&self.doc, &was, *at).is_some();
                    let of = arrow_view(&self.doc, &was, *at);
                    Some((*id, (*what, *at, *angle), of, on))
                }
                _ => None,
            })
            .collect();
        self.doc.begin();
        for i in &picked {
            let from = &views[*i];
            let to = self.turned(&was, *i, from, by, area, &mut done);
            self.doc.set_placed_view(sheet, *i, &to);
            self.turn_annotations(sheet, &was, *i, [from, &to], by, text);
        }
        for (id, (what, at, angle), of, on) in arrows {
            let item = SheetItem::Annotation(id);
            match of.filter(|i| picked.contains(i)) {
                Some(i) if !self.doc.stays_on_sheet(&was, item) => {
                    // One standing on the view goes round with it, if its frame does.
                    let now = self.doc.sheet(sheet).map(|s| self.doc.placed_views(s));
                    let now = now.and_then(|v| Some(v.get(i)?.frame.bounds()));
                    let frame = views[i].frame.bounds();
                    let half = match what {
                        PaperSymbol::NorthArrow { size } => DVec2::splat(size * 0.5),
                        _ => DVec2::ZERO,
                    };
                    let group = was.group_of(item);
                    let theirs = was.view_item(i).and_then(|v| was.group_of(v));
                    // (One that fills the sheet stays as it is.)
                    let goes = on
                        && (group.is_none() || group == theirs)
                        && !fills_drawing_area(&was, views[i].frame.bounds());
                    let to = now.filter(|_| goes);
                    let at = to.map_or(at, |f| {
                        let to = f.center() + by.apply(at - frame.center());
                        to + kept_in(at, to, half, area)
                    });
                    let arrow = SheetAnnotation::Symbol {
                        what,
                        at,
                        angle: (angle + by.degrees() + 180.0).rem_euclid(360.0) - 180.0,
                    };
                    let _ = self.doc.set_sheet_annotation(sheet, id, arrow);
                    done.arrows += 1;
                }
                Some(_) => done.check_arrow = true,
                None => done.check_arrow |= of.is_none(),
            }
        }
        self.commit(if done.views == 1 {
            "Turn view"
        } else {
            "Turn views"
        });
        Some(done)
    }

    /// View `i` of `sheet`, `from`, turned by `by`.
    fn turned(
        &self,
        sheet: &Sheet,
        i: usize,
        from: &PlacedView,
        by: QuarterTurn,
        area: Bounds,
        done: &mut Turned,
    ) -> PlacedView {
        let mut to = from.clone();
        to.turn = from.turn.then(by);
        let frame = from.frame.bounds();
        // One that fills the sheet still does, the drawing turned inside it.
        if fills_drawing_area(sheet, frame) {
            if by.is_sideways() {
                done.other_part = true;
                let elsewhere = self.doc.sheets().flat_map(|(_, s)| &s.viewports);
                let more = elsewhere.filter(|p| p.view == from.id).count() > 1;
                done.own |= more && !from.own;
                to.own |= more;
            }
            return to;
        }
        to.frame.size = by.sides(from.frame.size);
        let grouped = sheet
            .view_item(i)
            .is_some_and(|v| sheet.group_of(v).is_some());
        if area.contains(&frame) && !grouped {
            to.frame.at += back_in(to.frame.bounds(), area);
        }
        done.over |= !area.contains(&to.frame.bounds());
        to
    }

    /// Take what of `was` belongs to its view `i` round as that goes from one place to the other.
    /// (A dimension's label, and what a cloud is round, are kept in the model's own axes.)
    fn turn_annotations(
        &mut self,
        sheet: SheetId,
        was: &Sheet,
        i: usize,
        [from, to]: [&PlacedView; 2],
        by: QuarterTurn,
        text: &dyn Fn(SheetAnnotationId) -> Option<Bounds>,
    ) {
        let half = from.frame.size * 0.5;
        let area = drawing_area(was);
        for id in crate::sheet_copies::annotations_of_views(was, &[i]) {
            let locked = self.doc.stays_on_sheet(was, SheetItem::Annotation(id));
            let Some(mut a) = was.annotations.get(&id).filter(|_| !locked).cloned() else {
                continue;
            };
            // (With things the view isn't grouped with: it goes where they do, as in a drag.)
            let group = was.group_of(SheetItem::Annotation(id));
            let view = was.view_item(i);
            let grouped = group.is_some() && group != view.and_then(|v| was.group_of(v));
            match &mut a {
                SheetAnnotation::Note { at, leaders, .. } => {
                    let size = text(id).map_or(DVec2::ZERO, |b| b.size() * 0.5);
                    let stood = *at;
                    let d = *at - from.frame.at;
                    let clear = (d.abs() - half - size).max_element() >= 0.0;
                    let tip = leaders.first().filter(|_| !clear);
                    let tip = tip.and_then(|l| self.doc.sheet_leader_tip(was, l));
                    // Beside the view it keeps off its frame; over it, off what it points at.
                    *at = match tip {
                        Some(tip) => {
                            let on = to.frame.at + by.apply(tip - from.frame.at);
                            on + round(*at - tip, by, DVec2::ZERO, size)
                        }
                        None => to.frame.at + round(d, by, half, size),
                    };
                    // (Never off the sheet; and one in a group stays with it.)
                    *at += kept_in(stood, *at, size, area);
                    if grouped {
                        *at = stood;
                    }
                    for l in leaders {
                        if let LeaderShape::Bent(b) = &mut l.leader.shape {
                            *b = by.apply(*b);
                        }
                    }
                }
                SheetAnnotation::Cloud(c) => c.tag = c.tag.map(|t| by.apply(t)),
                SheetAnnotation::Symbol { at, .. } if !grouped => {
                    *at += to.frame.bounds().min - from.frame.bounds().min;
                }
                SheetAnnotation::Dimension { .. }
                | SheetAnnotation::Symbol { .. }
                | SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Table(_) => continue,
            }
            let _ = self.doc.set_sheet_annotation(sheet, id, a);
        }
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{
        Anchor, Constraint, EntityId, Leader, LeaderEnd, SheetLeader, View, ViewId, Viewport,
    };

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;
    const LEFT: QuarterTurn = QuarterTurn::Left;

    struct Plan {
        ed: Editor,
        ends: [EntityId; 2],
        view: ViewId,
        sheet: SheetId,
    }

    /// A 1000 mm line in a 1:10 view whose frame is 200 x 100 round (200, 150), on A3.
    fn plan() -> Plan {
        let mut doc = Document::new();
        let ends = [V(0.0, 0.0), V(1000.0, 0.0)].map(|p| doc.add_point(p));
        doc.add_line(ends[0], ends[1]).unwrap();
        let crop = Bounds {
            min: V(-500.0, -500.0),
            max: V(1500.0, 500.0),
        };
        let view = doc.add_view(View::new("Plan", crop, 10.0));
        let mut s = Sheet::new("A-101");
        s.title_block = drift_core::TitleBlock::None;
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let sheet = doc.add_sheet(s);
        doc.tie_viewport(sheet, 0).unwrap();
        Plan {
            ed: Editor::new(doc),
            ends,
            view,
            sheet,
        }
    }

    impl Plan {
        fn sheet(&self) -> &Sheet {
            self.ed.doc.sheet(self.sheet).unwrap()
        }

        fn add(&mut self, a: SheetAnnotation) -> SheetAnnotationId {
            self.ed.doc.add_sheet_annotation(self.sheet, a).unwrap()
        }

        /// A note at `at` pointing at the line's first end through view `i`.
        fn note(&mut self, i: usize, at: DVec2) -> SheetAnnotationId {
            let port = self.ed.doc.tie_viewport(self.sheet, i).unwrap();
            let mut a = SheetAnnotation::note("Note", at);
            if let SheetAnnotation::Note { leaders, .. } = &mut a {
                let mut l = SheetLeader::through(port, Anchor::Point(self.ends[0]));
                l.leader = Leader {
                    end: LeaderEnd::Arrow,
                    shape: LeaderShape::Bent(V(5.0, 0.0)),
                    ..l.leader
                };
                leaders.push(l);
            }
            self.add(a)
        }

        fn arrow(&mut self, at: DVec2) -> SheetAnnotationId {
            self.add(SheetAnnotation::Symbol {
                what: PaperSymbol::NorthArrow { size: 10.0 },
                at,
                angle: 0.0,
            })
        }

        fn at(&self, id: SheetAnnotationId) -> (DVec2, f64) {
            match self.ed.doc.sheet_annotation(self.sheet, id).unwrap() {
                SheetAnnotation::Note { at, .. } => (*at, 0.0),
                SheetAnnotation::Symbol { at, angle, .. } => (*at, *angle),
                other => panic!("{other:?}"),
            }
        }

        /// Turn view `i`, every note's text 20 x 4.
        fn turn(&mut self, i: usize, by: QuarterTurn) -> Turned {
            let s = self.sheet().clone();
            let text = move |id| match s.annotations.get(&id)? {
                SheetAnnotation::Note { at, .. } => {
                    Some(Bounds::from_center_half_size(*at, V(10.0, 2.0)))
                }
                _ => None,
            };
            let did = self.ed.turn_views(self.sheet, &[i].into(), by, &text);
            did.expect("turned")
        }

        fn frame(&self, i: usize) -> Bounds {
            self.ed.doc.placed_views(self.sheet())[i].frame.bounds()
        }
    }

    fn near(a: DVec2, b: DVec2) -> bool {
        a.distance(b) < 1e-9
    }

    #[test]
    fn a_note_keeps_its_gap_from_the_view_or_from_what_it_points_at() {
        let mut p = plan();
        // Above the frame (100..300, 100..200): its text 18 clear of it, then as far left of it.
        let above = p.note(0, V(200.0, 220.0));
        // In it: 8 clear above the line's end at (150, 150), a wide tag over a door.
        let tag = p.note(0, V(150.0, 160.0));
        p.turn(0, LEFT);
        assert_eq!(p.frame(0).size(), V(100.0, 200.0));
        assert!(
            near(p.at(above).0, V(150.0 - 18.0 - 10.0, 150.0)),
            "{:?}",
            p.at(above)
        );
        // The line's end is at (200, 100) now.
        assert!(
            near(p.at(tag).0, V(200.0 - 8.0 - 10.0, 100.0)),
            "{:?}",
            p.at(tag)
        );
        let Some(SheetAnnotation::Note { leaders, .. }) = p.ed.doc.sheet_annotation(p.sheet, tag)
        else {
            panic!("a note");
        };
        assert_eq!(leaders[0].leader.shape, LeaderShape::Bent(V(0.0, 5.0)));
        // Back, all is as it was; and so with Undo.
        p.turn(0, QuarterTurn::Right);
        assert!(near(p.at(above).0, V(200.0, 220.0)) && near(p.at(tag).0, V(150.0, 160.0)));
        p.ed.undo();
        p.ed.undo();
        assert_eq!(p.sheet().viewports[0].turn, QuarterTurn::None);
        assert_eq!(p.at(tag).0, V(150.0, 160.0));
    }

    #[test]
    fn a_dimensions_label_stays_in_the_models_axes() {
        let mut p = plan();
        let port = p.ed.doc.tie_viewport(p.sheet, 0).unwrap();
        let c = Constraint::Distance {
            a: p.ends[0],
            b: p.ends[1],
            value: 1.0,
        };
        let a = SheetAnnotation::dimension(port, c, Some(V(0.0, -10.0)));
        let id = p.add(a.clone());
        p.turn(0, LEFT);
        assert_eq!(p.ed.doc.sheet_annotation(p.sheet, id), Some(&a));
    }

    #[test]
    fn a_north_arrow_turns_when_it_is_clearly_this_views() {
        let mut p = plan();
        let beside = p.arrow(V(380.0, 40.0));
        let on = p.arrow(V(290.0, 150.0));
        let did = p.turn(0, LEFT);
        assert_eq!((did.arrows, did.check_arrow), (2, false));
        assert_eq!(p.at(beside), (V(380.0, 40.0), 90.0));
        assert_eq!(p.at(on), (V(200.0, 240.0), 90.0));
        // A locked one stays, and is said.
        p.ed.undo();
        let mut s = p.sheet().clone();
        s.locked.insert(SheetItem::Annotation(beside));
        p.ed.doc.set_sheet(p.sheet, s);
        let did = p.turn(0, LEFT);
        assert_eq!((did.arrows, did.check_arrow), (1, true));
        assert_eq!(p.at(beside).1, 0.0);
    }

    #[test]
    fn turning_a_detail_leaves_the_plans_north_arrow() {
        let mut p = plan();
        let beside = p.arrow(V(380.0, 40.0));
        let crop = Bounds::from_center_half_size(V(0.0, 0.0), V(100.0, 50.0));
        let mut v = View::new("Detail A", crop, 5.0);
        v.detail = Some(drift_core::Detail::new(p.view, "A"));
        let v = p.ed.doc.add_view(v);
        let mut s = p.sheet().clone();
        s.viewports.push(Viewport::new(v, V(380.0, 80.0)));
        p.ed.doc.set_sheet(p.sheet, s);
        let did = p.turn(1, LEFT);
        assert_eq!((did.arrows, did.check_arrow), (0, false));
        assert_eq!(p.at(beside).1, 0.0);
        // Two plans: there is no telling whose it is.
        let v = p.ed.doc.add_view(View::new("Plan 2", crop, 5.0));
        let mut s = p.sheet().clone();
        s.viewports.push(Viewport::new(v, V(50.0, 50.0)));
        p.ed.doc.set_sheet(p.sheet, s);
        let did = p.turn(0, LEFT);
        assert_eq!((did.arrows, did.check_arrow), (0, true));
    }

    #[test]
    fn an_arrow_on_a_view_that_fills_the_sheet_turns_where_it_stands() {
        let mut p = plan();
        let area = drawing_area(p.sheet());
        let mut v = p.ed.doc.placed_views(p.sheet())[0].clone();
        (v.frame.at, v.frame.size) = (area.center(), area.size());
        p.ed.doc.set_placed_view(p.sheet, 0, &v);
        // Another plan on it, so that where the arrow stands is all there is to go by.
        let crop = Bounds::from_center_half_size(V(0.0, 0.0), V(100.0, 50.0));
        let v = p.ed.doc.add_view(View::new("Key plan", crop, 10.0));
        let mut s = p.sheet().clone();
        s.viewports.push(Viewport::new(v, V(50.0, 50.0)));
        p.ed.doc.set_sheet(p.sheet, s);
        let at = V(area.max.x - 10.0, area.max.y - 40.0);
        let id = p.arrow(at);
        let did = p.turn(0, LEFT);
        assert_eq!((did.arrows, did.check_arrow), (1, false));
        assert_eq!(p.at(id), (at, 90.0));
    }

    #[test]
    fn an_arrow_goes_round_at_a_half_turn_and_with_its_views_group() {
        let mut p = plan();
        let id = p.arrow(V(290.0, 150.0));
        p.turn(0, QuarterTurn::Half);
        assert_eq!(p.at(id).0, V(110.0, 150.0));
        let mut p = plan();
        let id = p.arrow(V(290.0, 150.0));
        let mut s = p.sheet().clone();
        s.group([SheetItem::Annotation(id), s.view_item(0).unwrap()].into());
        p.ed.doc.set_sheet(p.sheet, s);
        p.turn(0, LEFT);
        assert_eq!(p.at(id), (V(200.0, 240.0), 90.0));
    }

    #[test]
    fn a_note_stays_on_the_sheet_and_with_its_group() {
        let mut p = plan();
        let area = drawing_area(p.sheet());
        // In the right margin, whose way round leads off the top.
        let far = p.note(0, V(380.0, 150.0));
        let held = p.note(0, V(330.0, 150.0));
        let line = p.arrow(V(330.0, 20.0));
        let mut s = p.sheet().clone();
        s.group([held, line].map(SheetItem::Annotation).into());
        p.ed.doc.set_sheet(p.sheet, s);
        p.turn(0, LEFT);
        let text = Bounds::from_center_half_size(p.at(far).0, V(10.0, 2.0));
        assert!(area.contains(&text), "{text:?} in {area:?}");
        assert_eq!(p.at(held).0, V(330.0, 150.0));
        assert_eq!(p.at(line), (V(330.0, 20.0), 90.0));
    }

    #[test]
    fn a_turned_frame_comes_back_in_and_is_never_cropped() {
        let mut p = plan();
        let area = drawing_area(p.sheet());
        let mut v = p.ed.doc.placed_views(p.sheet())[0].clone();
        v.frame.at.y = area.max.y - 50.0;
        p.ed.doc.set_placed_view(p.sheet, 0, &v);
        let did = p.turn(0, LEFT);
        assert!(!did.over && area.contains(&p.frame(0)));
        assert_eq!(p.frame(0).size(), V(100.0, 200.0));
        assert!((p.frame(0).max.y - area.max.y).abs() < 1e-9);
        // Too tall for the sheet: it is said, and it keeps its size.
        let mut v = p.ed.doc.placed_views(p.sheet())[0].clone();
        v.turn = QuarterTurn::None;
        v.frame.size = V(380.0, 100.0);
        v.frame.at = area.center();
        p.ed.doc.set_placed_view(p.sheet, 0, &v);
        assert!(p.turn(0, LEFT).over);
        assert_eq!(p.frame(0).size(), V(100.0, 380.0));
    }

    #[test]
    fn a_turned_view_that_fills_the_sheet_still_fills_it_and_its_other_sheet_is_as_it_was() {
        let mut p = plan();
        let area = drawing_area(p.sheet());
        let mut v = p.ed.doc.placed_views(p.sheet())[0].clone();
        v.frame = drift_core::ViewFrame {
            at: area.center(),
            size: area.size(),
        };
        p.ed.doc.set_placed_view(p.sheet, 0, &v);
        let mut other = Sheet::new("A-102");
        other.viewports.push(Viewport::new(p.view, V(200.0, 150.0)));
        let other = p.ed.doc.add_sheet(other);
        let seen = |p: &Plan| p.ed.doc.placed_views(p.ed.doc.sheet(other).unwrap());
        let before = seen(&p);
        let did = p.turn(0, LEFT);
        assert!(did.other_part && did.own && !did.over);
        assert!(fills_drawing_area(p.sheet(), p.frame(0)));
        let now = &p.ed.doc.placed_views(p.sheet())[0];
        assert!(near(now.crop().size(), LEFT.sides(area.size()) * 10.0));
        assert_eq!(seen(&p), before);
    }
}
