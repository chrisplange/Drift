use super::*;

#[cfg(test)]
mod editing {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A unit square drawn as a closed chain sharing its corners.
    fn square(doc: &mut Document) -> ([EntityId; 4], [EntityId; 4]) {
        let p = [v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)].map(|at| doc.add_point(at));
        let l = [0, 1, 2, 3].map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap());
        (p, l)
    }

    /// A part's locked geometry found among it alone (#373) is the drawing's locked geometry
    /// in it: a line on a locked layer locks its points even where they are on an open layer,
    /// a lone point on a locked layer is locked, and a part with nothing locked has none.
    #[test]
    fn locked_entities_among_a_closed_part_are_the_drawings_in_it() {
        let mut doc = Document::new();
        let layer = doc.add_layer(crate::Layer {
            locked: true,
            ..crate::Layer::new("Locked")
        });
        let (sq_points, sq_lines) = square(&mut doc);
        doc.set_entity_layer(sq_lines[0], layer).unwrap();
        let lone = doc.add_point(v(5.0, 5.0));
        doc.set_entity_layer(lone, layer).unwrap();
        let (free_points, free_lines) = {
            let a = doc.add_point(v(10.0, 0.0));
            let b = doc.add_point(v(11.0, 0.0));
            ([a, b], [doc.add_line(a, b).unwrap()])
        };
        let whole = doc.locked_entities();
        let parts: [Vec<EntityId>; 3] = [
            sq_points.iter().chain(&sq_lines).copied().collect(),
            vec![lone],
            free_points.iter().chain(&free_lines).copied().collect(),
        ];
        for part in parts {
            let ids: std::collections::HashSet<EntityId> = part.iter().copied().collect();
            let in_part: BTreeSet<EntityId> = whole
                .iter()
                .copied()
                .filter(|id| ids.contains(id))
                .collect();
            assert_eq!(doc.locked_entities_in(&ids), in_part);
        }
        // (The square's locked line and both its ends; the lone point.)
        let square_ids: std::collections::HashSet<EntityId> =
            sq_points.iter().chain(&sq_lines).copied().collect();
        assert_eq!(
            doc.locked_entities_in(&square_ids),
            [sq_lines[0], sq_points[0], sq_points[1]]
                .into_iter()
                .collect()
        );
    }

    #[test]
    fn views_are_shared_by_sheets_and_follow_their_crop() {
        use crate::sheets::{View, Viewport};
        let mut doc = Document::new();
        let mut history = History::default();
        let crop = crate::Bounds {
            min: v(0.0, 0.0),
            max: v(1000.0, 500.0),
        };
        doc.begin();
        let plan = doc.add_view(View::new("Plan", crop, 50.0));
        let mut a = Sheet::new("A-101");
        a.viewports.push(Viewport::new(plan, v(200.0, 150.0)));
        let a = doc.add_sheet(a);
        let mut b = Sheet::new("A-102");
        b.viewports.push(Viewport::new(plan, v(100.0, 100.0)));
        let b = doc.add_sheet(b);
        history.push(doc.commit("Set up"));
        assert_eq!(doc.sheets_showing(plan), [a, b]);
        let placed = doc.placed_views(doc.sheet(a).unwrap());
        assert_eq!(placed[0].frame.size, v(20.0, 10.0), "the crop at 1:50");
        assert_eq!(doc.sheet_scale_text(doc.sheet(a).unwrap()), "1:50");

        // Cropping it on one sheet reframes the view: the other sheet follows.
        let mut wider = placed[0].clone();
        wider.frame.size = v(30.0, 10.0);
        wider.frame.at = v(205.0, 150.0);
        doc.begin();
        doc.set_placed_view(a, 0, &wider);
        history.push(doc.commit("Crop"));
        assert_eq!(doc.view(plan).unwrap().size, v(1500.0, 500.0));
        let on_b = doc.placed_views(doc.sheet(b).unwrap());
        assert_eq!(on_b[0].frame.size, v(30.0, 10.0));
        assert_eq!(
            on_b[0].frame.at,
            v(100.0, 100.0),
            "only its own sheet's place moved"
        );

        // Deleting the view takes it off both sheets; undo brings it all back.
        let before = doc.clone();
        doc.begin();
        doc.remove_view(plan);
        history.push(doc.commit("Delete view"));
        assert!(doc.view(plan).is_none());
        assert!(doc.sheets().all(|(_, s)| s.viewports.is_empty()));
        assert_eq!(doc.sheet_scale_text(doc.sheet(a).unwrap()), "-");
        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);
        assert!(history.undo(&mut doc));
        assert_eq!(doc.view(plan).unwrap().size, v(1000.0, 500.0));
    }

    /// Three views of their own on one sheet, with titles: the sheet and the views.
    fn three_views(doc: &mut Document) -> (SheetId, [ViewId; 3]) {
        use crate::sheets::{View, Viewport};
        let crop = crate::Bounds {
            min: v(0.0, 0.0),
            max: v(1000.0, 500.0),
        };
        let views = ["Plan", "Section", "Detail"].map(|n| doc.add_view(View::new(n, crop, 50.0)));
        let mut sheet = Sheet::new("A-101");
        for (i, view) in views.iter().enumerate() {
            sheet
                .viewports
                .push(Viewport::new(*view, v(100.0 + 100.0 * i as f64, 150.0)));
        }
        (doc.add_sheet(sheet), views)
    }

    fn numbers(doc: &Document, sheet: SheetId) -> Vec<String> {
        doc.sheet(sheet).unwrap().view_numbers()
    }

    /// A view's number is its own: putting the sheet's views in another order, in one undo
    /// step, leaves every view's number, in its title and in the marks that point at it,
    /// and what a sheet's annotations name it by.
    #[test]
    fn a_views_number_stays_when_views_are_reordered() {
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        let (sheet, [plan, section, detail]) = three_views(&mut doc);
        history.push(doc.commit("Set up"));
        assert_eq!(numbers(&doc, sheet), ["1", "2", "3"]);
        let ports: Vec<_> = doc.sheet(sheet).unwrap().viewports.clone();
        assert!(
            ports.iter().all(|p| p.id.is_some() && p.number.is_some()),
            "each placed with an id and its number: {ports:?}"
        );
        let reference = |doc: &Document, view| doc.view_reference(view).map(|(n, _)| n);
        assert_eq!(reference(&doc, section).as_deref(), Some("2"));

        // The plan to the front: drawn last.
        let before = doc.clone();
        let mut s = doc.sheet(sheet).unwrap().clone();
        s.reorder_views(&[1, 2, 0]);
        doc.begin();
        doc.set_sheet(sheet, s);
        history.push(doc.commit("View to front"));
        assert_eq!(history.undo_depth(), 2, "one step");
        let now = doc.sheet(sheet).unwrap();
        let order: Vec<ViewId> = now.viewports.iter().map(|p| p.view).collect();
        assert_eq!(order, [section, detail, plan]);
        assert_eq!(numbers(&doc, sheet), ["2", "3", "1"]);
        for (view, n) in [(plan, "1"), (section, "2"), (detail, "3")] {
            assert_eq!(reference(&doc, view).as_deref(), Some(n));
            let i = order.iter().position(|o| *o == view).unwrap();
            assert_eq!(doc.placed_views(now)[i].number, n);
        }
        let id_of = |s: &Sheet, view| s.viewports.iter().find(|p| p.view == view).unwrap().id;
        for view in [plan, section, detail] {
            assert_eq!(id_of(now, view), id_of(before.sheet(sheet).unwrap(), view));
        }
        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);

        // An order that isn't one (a view named twice, one left out) changes nothing.
        let mut s = doc.sheet(sheet).unwrap().clone();
        s.reorder_views(&[0, 0, 1]);
        s.reorder_views(&[1, 0]);
        assert_eq!(s, *doc.sheet(sheet).unwrap());
    }

    /// Taking a view off a sheet renumbers none of the others, and the next view placed
    /// takes the lowest number that is free, wherever in the order it is put.
    #[test]
    fn a_placed_view_takes_the_lowest_free_number() {
        use crate::sheets::Viewport;
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        let (sheet, [plan, section, detail]) = three_views(&mut doc);
        history.push(doc.commit("Set up"));
        let mut s = doc.sheet(sheet).unwrap().clone();
        s.viewports.remove(0);
        doc.begin();
        doc.set_sheet(sheet, s);
        history.push(doc.commit("Remove view from sheet"));
        assert_eq!(numbers(&doc, sheet), ["2", "3"]);
        assert_eq!(doc.view_reference(section).unwrap().0, "2");
        assert_eq!(doc.view_reference(plan), None);

        // Placed again, under the others.
        let mut s = doc.sheet(sheet).unwrap().clone();
        s.viewports.insert(0, Viewport::new(plan, v(60.0, 60.0)));
        doc.begin();
        doc.set_sheet(sheet, s);
        history.push(doc.commit("Place view"));
        assert_eq!(history.undo_depth(), 3);
        assert_eq!(numbers(&doc, sheet), ["1", "2", "3"]);
        let placed = &doc.sheet(sheet).unwrap().viewports;
        assert!(placed[0].id.is_some(), "an id at once");
        let ids: BTreeSet<_> = placed.iter().filter_map(|p| p.id).collect();
        assert_eq!(ids.len(), 3, "each its own");
        // And a fourth, the same view a second time: 4.
        let mut s = doc.sheet(sheet).unwrap().clone();
        s.viewports.push(Viewport::new(detail, v(300.0, 60.0)));
        doc.begin();
        doc.set_sheet(sheet, s);
        history.push(doc.commit("Place view"));
        assert_eq!(numbers(&doc, sheet), ["1", "2", "3", "4"]);
        assert_eq!(doc.view_reference(detail).unwrap().0, "3", "its first");
    }

    /// A number typed for a view is kept, the others stay, and one another view on the sheet
    /// has is refused: nothing changes.
    #[test]
    fn a_typed_view_number_is_kept_unless_another_view_has_it() {
        use crate::sheets::ViewNumberError;
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        let (sheet, [plan, section, _]) = three_views(&mut doc);
        history.push(doc.commit("Set up"));
        let mut typed = doc.placed_views(doc.sheet(sheet).unwrap())[0].clone();
        typed.number = " A1 ".into();
        doc.begin();
        doc.set_placed_view(sheet, 0, &typed);
        history.push(doc.commit("View number"));
        assert_eq!(history.undo_depth(), 2);
        assert_eq!(numbers(&doc, sheet), ["A1", "2", "3"]);
        assert_eq!(doc.view_reference(plan).unwrap().0, "A1");
        assert_eq!(doc.view_reference(section).unwrap().0, "2");

        let s = doc.sheet(sheet).unwrap().clone();
        assert_eq!(s.checked_view_number(1, "A1"), Err(ViewNumberError::Taken));
        assert_eq!(s.checked_view_number(1, "3"), Err(ViewNumberError::Taken));
        assert_eq!(s.checked_view_number(1, "  "), Err(ViewNumberError::Blank));
        assert_eq!(
            s.checked_view_number(1, "1234567"),
            Err(ViewNumberError::Long)
        );
        assert_eq!(s.checked_view_number(1, "2").as_deref(), Ok("2"), "its own");
        // Written back with a number that is taken, the view keeps its own.
        let before = doc.clone();
        let mut taken = doc.placed_views(&s)[1].clone();
        taken.number = "3".into();
        doc.begin();
        doc.set_placed_view(sheet, 1, &taken);
        assert!(doc.commit("View number").is_empty());
        assert_eq!(doc, before);
    }

    /// A sheet as a file from before numbers were kept has it (no ids, no numbers) is
    /// numbered by place and stays as it is while its views only move; from the first time
    /// one is taken off, the others keep the numbers they had. A number an older Drift
    /// left on two views is the first one's.
    #[test]
    fn an_older_sheets_views_keep_their_numbers_from_the_first_change() {
        use crate::sheets::{View, Viewport};
        let mut doc = Document::new();
        let crop = crate::Bounds {
            min: v(0.0, 0.0),
            max: v(1000.0, 500.0),
        };
        let views = ["Plan", "Section", "Detail"].map(|n| doc.add_view(View::new(n, crop, 50.0)));
        let mut old = Sheet::new("A-101");
        for view in views {
            old.viewports.push(Viewport::new(view, v(100.0, 150.0)));
        }
        let sheet = SheetId(900);
        doc.insert_sheet(sheet, old.clone());
        assert_eq!(*doc.sheet(sheet).unwrap(), old, "read as it was written");
        assert_eq!(numbers(&doc, sheet), ["1", "2", "3"]);

        let mut moved = old.clone();
        moved.viewports[1].at = v(250.0, 150.0);
        doc.set_sheet(sheet, moved.clone());
        assert_eq!(*doc.sheet(sheet).unwrap(), moved, "still by place");

        let mut fewer = moved.clone();
        fewer.viewports.remove(0);
        doc.set_sheet(sheet, fewer);
        assert_eq!(numbers(&doc, sheet), ["2", "3"]);
        let kept = doc.sheet(sheet).unwrap();
        assert!(kept.viewports.iter().all(|p| p.id.is_some()));
        // A copy of the sheet from before that, written back, loses none of it.
        let mut stale = kept.clone();
        for p in &mut stale.viewports {
            (p.id, p.number) = (None, None);
        }
        stale.name = "A-102".into();
        let was = kept.viewports.clone();
        doc.set_sheet(sheet, stale);
        assert_eq!(doc.sheet(sheet).unwrap().viewports, was);

        // A number on two views (an older Drift's edit) is the first one's; the other is
        // numbered by place, past the numbers that are kept.
        let mut twice = Sheet::new("A-103");
        for (view, n) in views.into_iter().zip([Some("1"), None, Some("1")]) {
            let mut port = Viewport::new(view, v(100.0, 150.0));
            port.number = n.map(str::to_owned);
            twice.viewports.push(port);
        }
        assert_eq!(twice.view_numbers(), ["1", "2", "3"]);
        let other = SheetId(901);
        doc.insert_sheet(other, twice);
        let read = doc.sheet(other).unwrap();
        assert_eq!(read.viewports[2].number, None, "let go");
        assert_eq!(read.view_numbers(), ["1", "2", "3"]);
    }

    /// A sheet from an older file showing one view twice, and another: taking the first
    /// placement off leaves the second its number (it is the one still at its spot on the
    /// paper), whichever place in the order it has now.
    #[test]
    fn a_view_shown_twice_on_an_older_sheet_keeps_its_number_when_the_other_goes() {
        use crate::sheets::{View, Viewport};
        let mut doc = Document::new();
        let crop = crate::Bounds {
            min: v(0.0, 0.0),
            max: v(1000.0, 500.0),
        };
        let [plan, section] = ["Plan", "Section"].map(|n| doc.add_view(View::new(n, crop, 50.0)));
        let mut old = Sheet::new("A-101");
        for (view, x) in [(plan, 100.0), (plan, 200.0), (section, 300.0)] {
            old.viewports.push(Viewport::new(view, v(x, 150.0)));
        }
        let sheet = SheetId(900);
        doc.insert_sheet(sheet, old.clone());
        assert_eq!(numbers(&doc, sheet), ["1", "2", "3"]);

        let mut fewer = old.clone();
        fewer.viewports.remove(0);
        doc.set_sheet(sheet, fewer);
        assert_eq!(numbers(&doc, sheet), ["2", "3"]);
        let kept = doc.sheet(sheet).unwrap();
        assert_eq!(kept.viewports[0].at, v(200.0, 150.0));

        // The same with the second taken off: the first is still 1.
        let other = SheetId(901);
        doc.insert_sheet(other, old.clone());
        let mut fewer = old.clone();
        fewer.viewports.remove(1);
        doc.set_sheet(other, fewer);
        assert_eq!(numbers(&doc, other), ["1", "3"]);

        // And moved in the same step as the first goes, it is told by its place in the
        // order, as before.
        let third = SheetId(902);
        doc.insert_sheet(third, old.clone());
        let mut fewer = old;
        fewer.viewports.remove(0);
        fewer.viewports[0].at = v(250.0, 150.0);
        doc.set_sheet(third, fewer);
        assert_eq!(numbers(&doc, third), ["1", "3"]);
    }

    /// A number typed on a sheet from an older file is kept with every other view's, and
    /// from then every viewport of the sheet has an id: in one undo step, which takes both
    /// back.
    #[test]
    fn a_number_typed_on_an_older_sheet_gives_every_viewport_an_id() {
        use crate::sheets::{View, Viewport};
        let mut doc = Document::new();
        let mut history = History::default();
        let crop = crate::Bounds {
            min: v(0.0, 0.0),
            max: v(1000.0, 500.0),
        };
        let views = ["Plan", "Section"].map(|n| doc.add_view(View::new(n, crop, 50.0)));
        let mut old = Sheet::new("A-101");
        for view in views {
            old.viewports.push(Viewport::new(view, v(100.0, 150.0)));
        }
        let sheet = SheetId(900);
        doc.insert_sheet(sheet, old.clone());
        let before = doc.clone();

        let mut typed = old.clone();
        typed.set_view_number(1, "7").unwrap();
        doc.begin();
        doc.set_sheet(sheet, typed);
        history.push(doc.commit("View number"));
        let kept = doc.sheet(sheet).unwrap();
        assert_eq!(kept.view_numbers(), ["1", "7"]);
        let stored: Vec<_> = kept.viewports.iter().map(|p| p.number.as_deref()).collect();
        assert_eq!(stored, [Some("1"), Some("7")]);
        let ids: BTreeSet<_> = kept.viewports.iter().filter_map(|p| p.id).collect();
        assert_eq!(
            ids.len(),
            2,
            "each has an id of its own: {:?}",
            kept.viewports
        );
        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);

        // A number that is too long, or not plain text, is never kept: by place again.
        let mut odd = old;
        odd.viewports[0].number = Some("SECTION-THROUGH-STAIR".into());
        odd.viewports[1].number = Some("2\u{7}".into());
        let other = SheetId(901);
        doc.insert_sheet(other, odd);
        let read = doc.sheet(other).unwrap();
        assert!(read.viewports.iter().all(|p| p.number.is_none()));
        assert_eq!(read.view_numbers(), ["1", "2"]);
        assert_eq!(
            read.checked_view_number(0, " A\u{7}1 ").as_deref(),
            Ok("A1")
        );
    }

    /// A label dragged off its line (#780) is one undo step, and goes with its dimension.
    #[test]
    fn a_label_spot_undoes_and_goes_with_its_dimension() {
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        let (p, _) = square(&mut doc);
        let id = doc
            .add_constraint(Constraint::Distance {
                a: p[0],
                b: p[1],
                value: 1.0,
            })
            .unwrap();
        history.push(doc.commit("Dimension"));
        let on_line = doc.clone();
        let spot = LabelSpot {
            at: v(3.0, -7.0),
            leader: true,
        };
        doc.begin();
        doc.set_label_spot(id, Some(spot)).unwrap();
        history.push(doc.commit("Move label"));
        assert_eq!(doc.label_spot(id), Some(spot));
        assert!(history.undo(&mut doc));
        assert_eq!(doc, on_line);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.label_spot(id), Some(spot));
        assert!(
            doc.set_label_spot(
                id,
                Some(LabelSpot {
                    at: v(f64::NAN, 0.0),
                    leader: true
                })
            )
            .is_err()
        );
        doc.begin();
        doc.remove_constraint(id);
        history.push(doc.commit("Delete"));
        assert_eq!(doc.label_spot(id), None);
    }

    #[test]
    fn undo_redo_round_trip() {
        let mut doc = Document::new();
        let mut history = History::default();
        let empty = doc.clone();

        doc.begin();
        square(&mut doc);
        history.push(doc.commit("Rectangle"));
        let drawn = doc.clone();
        assert_eq!(doc.len(), 8);

        assert!(history.undo(&mut doc));
        assert_eq!(doc, empty);
        assert!(history.redo(&mut doc));
        assert_eq!(doc, drawn);
        assert_eq!(history.undo_label(), Some("Rectangle"));
    }

    /// A step undone and then forgotten can't be redone, and earlier redo steps stay (#264:
    /// a Duplicate taken back must not return on Redo).
    #[test]
    fn a_forgotten_redo_step_cannot_be_redone() {
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        doc.add_point(DVec2::ZERO);
        history.push(doc.commit("Point"));
        doc.begin();
        square(&mut doc);
        history.push(doc.commit("Duplicate"));
        let recorded = history.recorded();
        assert!(history.undo(&mut doc));
        assert!(history.forget_redo());
        assert_eq!(history.recorded(), recorded - 1);
        assert!(!history.can_redo());
        assert!(!history.redo(&mut doc));
        assert_eq!(doc.len(), 1, "only the point");
        assert!(history.undo(&mut doc));
        assert_eq!(
            history.redo_label(),
            Some("Point"),
            "the step before is still there"
        );
    }

    #[test]
    fn a_dimension_sets_its_own_style_over_the_drawings() {
        use crate::{AnnotationRef, ArrowStyle, StyleOverride};
        let mut doc = Document::new();
        let mut history = History::default();
        let (p, _) = square(&mut doc);
        let dim = doc
            .add_constraint(Constraint::Distance {
                a: p[0],
                b: p[1],
                value: 1.0,
            })
            .unwrap();
        let r = AnnotationRef::Dimension(dim);
        assert_eq!(doc.draft_style_for(r), doc.draft_style());
        doc.begin();
        doc.set_style_override(
            r,
            StyleOverride {
                text_height: Some(5.0),
                arrow: Some(ArrowStyle::Tick),
                ..Default::default()
            },
        );
        history.push(doc.commit("Annotation style"));
        let own = doc.draft_style_for(r);
        assert_eq!((own.text_height, own.arrow), (5.0, ArrowStyle::Tick));
        // Everything else, and what the drawing changes later, still comes from the drawing.
        let mut drawing = doc.draft_style();
        drawing.extension_gap = 2.5;
        drawing.text_height = 7.0;
        doc.set_draft_style(drawing);
        let own = doc.draft_style_for(r);
        assert_eq!((own.extension_gap, own.text_height), (2.5, 5.0));
        assert_eq!(doc.style_overrides().count(), 1);
        // Undone, it follows the drawing again; nothing overridden is not kept.
        assert!(history.undo(&mut doc));
        assert_eq!(doc.draft_style_for(r).text_height, 7.0);
        doc.set_style_override(r, StyleOverride::default());
        assert_eq!(doc.style_overrides().count(), 0);
    }

    #[test]
    fn translate_moves_shared_points_once_and_stretches_neighbours() {
        let mut doc = Document::new();
        let (p, l) = square(&mut doc);
        doc.translate([l[2]], v(0.0, 1.0)); // the top edge
        assert_eq!(doc.point(p[2]).unwrap(), v(1.0, 2.0));
        assert_eq!(doc.point(p[3]).unwrap(), v(0.0, 2.0));
        assert_eq!(doc.point(p[0]).unwrap(), v(0.0, 0.0));
    }

    #[test]
    fn deleting_a_line_keeps_shared_points_and_drops_orphans() {
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(1.0, 0.0));
        let c = doc.add_point(v(2.0, 0.0));
        let l1 = doc.add_line(a, b).unwrap();
        let l2 = doc.add_line(b, c).unwrap();
        doc.delete([l1]);
        assert!(!doc.contains(a), "orphaned start point removed");
        assert!(doc.contains(b), "shared point kept");
        assert!(doc.contains(l2));
    }

    #[test]
    fn deleting_a_point_deletes_its_curves() {
        let mut doc = Document::new();
        let (p, _) = square(&mut doc);
        doc.delete([p[0]]);
        // Two lines used p0; the other two lines and their three points remain.
        assert_eq!(doc.iter().filter(|(_, e)| !e.kind.is_point()).count(), 2);
        assert_eq!(doc.iter().filter(|(_, e)| e.kind.is_point()).count(), 3);
    }

    #[test]
    fn arc_end_stays_on_circle() {
        let mut doc = Document::new();
        let c = doc.add_point(v(0.0, 0.0));
        let s = doc.add_point(v(2.0, 0.0));
        let e = doc.add_point(v(0.0, 5.0));
        let arc = doc.add_arc(c, s, e).unwrap();
        assert_eq!(doc.point(e).unwrap(), v(0.0, 2.0));

        // Moving the start changes the radius; the end follows.
        doc.translate([s], v(1.0, 0.0));
        let end = doc.point(e).unwrap();
        assert!((end.length() - 3.0).abs() < 1e-12);
        let Some(Shape::Arc { radius, sweep, .. }) = doc.shape(arc) else {
            panic!()
        };
        assert!((radius - 3.0).abs() < 1e-12);
        assert!((sweep - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }

    #[test]
    fn merge_points_connects_lines_and_refuses_collapse() {
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(1.0, 0.0));
        let c = doc.add_point(v(1.0, 0.0));
        let d = doc.add_point(v(1.0, 1.0));
        let l1 = doc.add_line(a, b).unwrap();
        let l2 = doc.add_line(c, d).unwrap();
        doc.merge_points(c, b).unwrap();
        assert!(!doc.contains(c));
        assert_eq!(doc.get(l2).unwrap().kind, EntityKind::Line { a: b, b: d });
        // Merging a line's two ends would collapse it.
        assert_eq!(
            doc.merge_points(a, b),
            Err(DocumentError::Degenerate("merge"))
        );
        assert!(doc.contains(l1) && doc.contains(a));
    }

    #[test]
    fn joining_a_point_onto_its_curves_end_drops_the_point_on_curve() {
        // Regression: the relation survived the join, was saved, and the file then refused
        // to open ("degenerate point on its own curve").
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(10.0, 0.0));
        let p = doc.add_point(v(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        doc.add_constraint(Constraint::PointOnCurve {
            point: p,
            curve: line,
        })
        .unwrap();
        doc.merge_points(p, b).unwrap();
        assert_eq!(doc.constraints().count(), 0);
        // And a document holding one anyway is opened without it.
        let entities: Vec<_> = doc.iter().map(|(id, e)| (id, *e)).collect();
        let bad = Constraint::PointOnCurve {
            point: b,
            curve: line,
        };
        assert!(Document::from_parts(entities.clone(), [(ConstraintId(4), bad)]).is_err());
        let (doc, dropped) =
            Document::from_parts_dropping_degenerate(entities, [(ConstraintId(4), bad)]).unwrap();
        assert_eq!(dropped, [(ConstraintId(4), "point on its own curve")]);
        assert_eq!(doc.constraints().count(), 0);
    }

    #[test]
    fn copies_stay_apart_through_edits_undo_and_merged_steps() {
        let mut doc = Document::new();
        let mut history = History::default();
        let (pts, lines) = square(&mut doc);
        doc.begin();
        doc.set_custom_patterns(
            "*A, a
0, 0,0, 0,1
"
            .into(),
        );
        history.push(doc.commit("Patterns"));
        let copy = doc.clone();
        assert_eq!(copy, doc);
        doc.begin();
        doc.translate([lines[0]], v(5.0, 5.0));
        history.push(doc.commit("Move"));
        // A second change folded into the same step.
        doc.begin();
        doc.set_point(pts[2], v(40.0, 40.0)).unwrap();
        let tx = doc.commit("Move");
        history.merge_into_last(tx);
        assert_ne!(copy, doc);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, copy, "one undo takes back both merged changes");
        assert!(history.redo(&mut doc));
        assert_eq!(doc.point(pts[2]).unwrap(), v(40.0, 40.0));
        // Undoing past the copy changes the document, never the copy.
        assert!(history.undo(&mut doc));
        assert!(history.undo(&mut doc));
        assert_eq!(doc.custom_patterns(), "");
        assert!(copy.custom_patterns().starts_with("*A"));
    }

    #[test]
    fn structure_survives_moves_but_not_edits() {
        let mut doc = Document::new();
        let (p, l) = square(&mut doc);
        let c = doc.add_point(v(50.0, 50.0));
        let circle = doc.add_circle(c, 3.0).unwrap();
        let s = doc.structure();
        doc.begin();
        doc.translate([l[0]], v(5.0, 5.0));
        doc.set_point(p[2], v(1.0, 2.0)).unwrap();
        doc.set_radius(circle, 4.0).unwrap();
        doc.set_entity_kind(
            circle,
            EntityKind::Circle {
                center: c,
                radius: 5.0,
            },
        )
        .unwrap();
        assert_eq!(doc.structure(), s, "moving geometry keeps the structure");
        doc.set_style(l[1], LineKind::Construction);
        let restyled = doc.structure();
        assert_ne!(restyled, s);
        doc.delete([l[2]]);
        assert_ne!(doc.structure(), restyled);
        doc.rollback();
        assert_ne!(doc.structure(), s, "a rollback is a change too");
        assert_ne!(Document::new().structure(), Document::new().structure());
    }

    /// `edit` moves both the structure and the make-up.
    fn moves_the_make_up(doc: &mut Document, what: &str, edit: impl FnOnce(&mut Document)) {
        let (s, m) = (doc.structure(), doc.make_up());
        edit(doc);
        assert_ne!(doc.structure(), s, "{what}: the structure");
        assert_ne!(doc.make_up(), m, "{what}: the make-up");
    }

    #[test]
    fn an_edit_that_only_moves_is_told_from_one_that_does_more() {
        let mut doc = Document::new();
        let [a, b, c] = [0.0, 10.0, 20.0].map(|x| doc.add_point(DVec2::new(x, 0.0)));
        let l = doc.add_line(a, b).unwrap();
        let circle = doc.add_circle(c, 2.0).unwrap();
        let mut only = |edit: &dyn Fn(&mut Document)| {
            doc.begin();
            doc.set_point(a, DVec2::new(1.0, 1.0)).unwrap();
            doc.set_radius(circle, 3.0).unwrap();
            edit(&mut doc);
            let only = doc.only_moved_in_transaction();
            doc.rollback();
            only
        };
        assert!(only(&|_| ()));
        assert!(!only(&|d| d.delete([l])));
        assert!(!only(&|d| {
            d.add_point(DVec2::ZERO);
        }));
        assert!(!only(&|d| {
            d.add_constraint(Constraint::Horizontal { line: l })
                .unwrap();
        }));
        assert!(!doc.only_moved_in_transaction(), "no edit is open");
    }

    #[test]
    fn the_make_up_changes_as_the_structure_does_but_not_with_fills() {
        let mut doc = Document::new();
        let (_, l) = square(&mut doc);
        let fill = doc.add_fill(crate::Fill::new(
            l.to_vec(),
            v(0.5, 0.5),
            crate::FillKind::Solid,
        ));
        // A fill changed alone, and geometry moved: the structure moves, the make-up doesn't.
        let (s, m) = (doc.structure(), doc.make_up());
        doc.begin();
        let mut f = doc.fill(fill).unwrap().clone();
        f.seed = v(0.25, 0.5);
        f.opacity = 0.5;
        doc.set_fill(fill, f);
        doc.translate([l[0]], v(5.0, 5.0));
        assert_ne!(
            doc.structure(),
            s,
            "a fill changed is a change of structure"
        );
        assert_eq!(doc.make_up(), m, "fills and moves keep the make-up");
        let filled = doc.commit("Fill");
        // Everything else that moves the structure moves the make-up too.
        doc.begin();
        moves_the_make_up(&mut doc, "a restyle", |d| {
            d.set_style(l[1], LineKind::Construction)
        });
        moves_the_make_up(&mut doc, "a delete", |d| d.delete([l[2]]));
        moves_the_make_up(&mut doc, "a layer", |d| {
            d.add_layer(crate::Layer::new("Other"));
        });
        moves_the_make_up(&mut doc, "a rollback", |d| d.rollback());
        doc.begin();
        moves_the_make_up(&mut doc, "a relation", |d| {
            d.add_constraint(crate::Constraint::Horizontal { line: l[0] })
                .unwrap();
        });
        let related = doc.commit("Relation");
        let mut history = History::default();
        history.push(filled);
        history.push(related.clone());
        moves_the_make_up(&mut doc, "an undo", |d| assert!(history.undo(d)));
        moves_the_make_up(&mut doc, "a redo", |d| assert!(history.redo(d)));
        moves_the_make_up(&mut doc, "an undo of a fill's step", |d| {
            assert!(history.undo(d));
            assert!(history.undo(d));
        });
        moves_the_make_up(&mut doc, "a replay", |d| {
            d.begin();
            d.replay(&related);
            d.commit("Again");
        });
        assert_ne!(Document::new().make_up(), Document::new().make_up());
    }

    #[test]
    fn rollback_restores_everything() {
        let mut doc = Document::new();
        let (_, l) = square(&mut doc);
        let before = doc.clone();
        doc.begin();
        doc.translate([l[0]], v(5.0, 5.0));
        doc.delete([l[1]]);
        doc.rollback();
        assert_eq!(doc, before);
    }

    #[test]
    fn constraints_are_validated_undoable_and_cascade_on_delete() {
        let mut doc = Document::new();
        let mut history = History::default();
        let (p, l) = square(&mut doc);

        assert_eq!(
            doc.add_constraint(Constraint::Horizontal { line: p[0] }),
            Err(DocumentError::WrongKind {
                id: p[0],
                expected: "a line"
            })
        );
        assert_eq!(
            doc.add_constraint(Constraint::Distance {
                a: p[0],
                b: p[1],
                value: -1.0
            }),
            Err(DocumentError::InvalidValue)
        );

        doc.begin();
        let h = doc
            .add_constraint(Constraint::Horizontal { line: l[0] })
            .unwrap();
        let d = doc
            .add_constraint(Constraint::Distance {
                a: p[0],
                b: p[1],
                value: 1.0,
            })
            .unwrap();
        history.push(doc.commit("Constrain"));
        assert_eq!(h, ConstraintId(1));
        assert_eq!(doc.constraints_on(l[0]).collect::<Vec<_>>(), vec![h]);

        // Deleting the line removes its relation; the distance on its (still used) points stays.
        doc.begin();
        doc.delete([l[0]]);
        history.push(doc.commit("Delete"));
        assert!(doc.constraint(h).is_none());
        assert!(doc.constraint(d).is_some());

        assert!(history.undo(&mut doc));
        assert!(doc.constraint(h).is_some());
        assert!(history.undo(&mut doc));
        assert_eq!(doc.constraint_count(), 0);
    }

    #[test]
    fn merging_points_redirects_constraints_and_drops_implied_ones() {
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(1.0, 0.0));
        let c = doc.add_point(v(1.0, 0.0));
        let d = doc.add_point(v(1.0, 2.0));
        doc.add_line(a, b).unwrap();
        doc.add_line(c, d).unwrap();
        let coincident = doc
            .add_constraint(Constraint::Coincident { a: b, b: c })
            .unwrap();
        let dist = doc
            .add_constraint(Constraint::Distance {
                a: c,
                b: d,
                value: 2.0,
            })
            .unwrap();
        doc.merge_points(c, b).unwrap();
        assert!(doc.constraint(coincident).is_none());
        assert_eq!(
            doc.constraint(dist),
            Some(&Constraint::Distance {
                a: b,
                b: d,
                value: 2.0
            })
        );
    }

    #[test]
    fn rejects_bad_references_and_degenerate_geometry() {
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(0.0, 0.0));
        assert_eq!(doc.add_line(a, b), Err(DocumentError::Degenerate("line")));
        assert_eq!(
            doc.add_circle(a, 0.0),
            Err(DocumentError::Degenerate("circle"))
        );
        let line_like = EntityId(999);
        assert_eq!(
            doc.add_circle(line_like, 1.0),
            Err(DocumentError::Missing(line_like))
        );
    }
}

#[cfg(test)]
mod sheet_order_tests {
    use super::*;

    #[test]
    fn sheets_move_between_ids_in_one_undoable_step() {
        let mut doc = Document::new();
        doc.begin();
        let ids: Vec<SheetId> = ["A", "B", "C"]
            .map(|n| doc.add_sheet(Sheet::new(n)))
            .to_vec();
        doc.commit("Setup");
        let names =
            |doc: &Document| -> Vec<String> { doc.sheets().map(|(_, s)| s.name.clone()).collect() };
        doc.begin();
        let went = doc.move_sheet(ids[2], 0);
        let mut history = History::default();
        history.push(doc.commit("Move sheet"));
        assert_eq!(names(&doc), ["C", "A", "B"]);
        assert_eq!(went[&ids[2]], ids[0], "C is now first");
        assert_eq!(went[&ids[0]], ids[1]);
        assert_eq!(doc.sheet(went[&ids[1]]).unwrap().name, "B");
        assert!(history.undo(&mut doc));
        assert_eq!(names(&doc), ["A", "B", "C"]);
        // Past the end goes last; an unknown sheet moves nothing.
        doc.move_sheet(ids[0], 9);
        assert_eq!(names(&doc), ["B", "C", "A"]);
        assert!(doc.move_sheet(SheetId(999), 0).is_empty());
    }

    /// Sheets as "group:name", in order.
    fn set(doc: &Document) -> Vec<String> {
        doc.sheets()
            .map(|(_, s)| format!("{}:{}", s.set_group, s.name))
            .collect()
    }

    fn grouped() -> (Document, impl Fn(&Document, &str) -> SheetId) {
        let mut doc = Document::new();
        for (g, n) in [("A", "1"), ("A", "2"), ("B", "3"), ("B", "4"), ("", "5")] {
            let mut s = Sheet::new(n);
            s.set_group = g.into();
            doc.add_sheet(s);
        }
        let id = |doc: &Document, name: &str| {
            let mut sheets = doc.sheets();
            sheets.find(|(_, s)| s.name == name).unwrap().0
        };
        (doc, id)
    }

    #[test]
    fn a_groups_sheets_stay_together_through_moves() {
        let (mut doc, id) = grouped();
        let mut moved = |name: &str, to: usize| {
            let s = id(&doc, name);
            doc.move_sheet(s, to);
            set(&doc).join(" ")
        };
        // Within its group; to the edge of it; into another; to the very top.
        assert_eq!(moved("1", 1), "A:2 A:1 B:3 B:4 :5");
        assert_eq!(moved("3", 3), "A:2 A:1 B:4 B:3 :5");
        assert_eq!(moved("2", 2), "A:1 B:4 A:2 B:3 :5".replace("A:2", "B:2"));
        assert_eq!(moved("5", 0), ":5 A:1 B:4 B:2 B:3");
        assert_eq!(moved("3", 0), ":3 :5 A:1 B:4 B:2");
        // The only one of its group takes it along.
        assert_eq!(moved("1", 0), "A:1 :3 :5 B:4 B:2");
        // Between two of another it joins them.
        assert_eq!(moved("1", 3), ":3 :5 B:4 B:1 B:2");
    }

    #[test]
    fn a_group_moves_past_the_next_and_sheets_numbered_alike_are_found() {
        let (mut doc, id) = grouped();
        doc.move_sheet_group("B", false);
        assert_eq!(set(&doc), ["B:3", "B:4", "A:1", "A:2", ":5"]);
        doc.move_sheet_group("A", true);
        assert_eq!(set(&doc), ["B:3", "B:4", ":5", "A:1", "A:2"]);
        assert!(doc.move_sheet_group("A", true).is_empty());
        assert!(doc.move_sheet_group("B", false).is_empty());
        assert!(doc.move_sheet_group("C", false).is_empty());
        for (name, number) in [
            ("1", "A-1"),
            ("2", " a-1 "),
            ("3", "A-2"),
            ("4", " "),
            ("5", ""),
        ] {
            let s = id(&doc, name);
            let mut sheet = doc.sheet(s).unwrap().clone();
            sheet.fields.number = number.into();
            doc.set_sheet(s, sheet);
        }
        let alike = [id(&doc, "1"), id(&doc, "2")].into();
        assert_eq!(doc.sheets_numbered_alike(), alike);
    }

    #[test]
    fn a_sheet_is_put_in_a_group_and_among_its_sheets() {
        let (mut doc, id) = grouped();
        // At the edge of two groups the place is the same, and the group isn't.
        let three = id(&doc, "3");
        doc.place_sheet(three, 2, "A");
        assert_eq!(set(&doc), ["A:1", "A:2", "A:3", "B:4", ":5"]);
        // Several, wherever they are, go after the ones in it.
        let ids = [id(&doc, "5"), id(&doc, "1")];
        let went = doc.group_sheets(&ids, "B");
        assert_eq!(set(&doc), ["A:2", "A:3", "B:4", "B:1", "B:5"]);
        assert_eq!(doc.sheet(went[&ids[1]]).unwrap().name, "1");
        // A new group is where the first of them was.
        let ids = [id(&doc, "3"), id(&doc, "5")];
        doc.group_sheets(&ids, "C");
        assert_eq!(set(&doc), ["A:2", "C:3", "C:5", "B:4", "B:1"]);
        assert_eq!(doc.sheet_groups(), ["A", "C", "B"]);
        // (Put in the group they are in, nothing moves.)
        doc.begin();
        doc.group_sheets(&ids[..1], "C");
        assert!(doc.commit("Group").is_empty());
    }
}

#[cfg(test)]
mod reserved_ids {
    use super::*;
    use crate::Group;

    /// Ids something outside the drawing names (a newer Drift's data, carried through) are
    /// never handed out again: each kind of id steps over its own, and the drawing is equal to
    /// what it was.
    #[test]
    fn new_ids_step_over_reserved_ones_of_their_kind() {
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::X);
        let before = doc.clone();
        doc.reserve_ids([
            "e7",
            "c4",
            "l9",
            "g12",
            "x3",
            "e",
            "e1x",
            "e+9",
            "e4294967295",
        ]);
        assert_eq!(doc, before, "reserving isn't part of the drawing");
        assert_eq!(doc.add_point(DVec2::Y), EntityId(8));
        assert!(doc.holds_id("e8") && !doc.holds_id("e7") && !doc.holds_id("x8"));
        let line = doc.add_line(a, b).unwrap();
        assert_eq!(line, EntityId(9));
        let c = doc.add_constraint(Constraint::Horizontal { line }).unwrap();
        assert_eq!(c, ConstraintId(5));
        assert_eq!(doc.add_layer(crate::Layer::new("A")), LayerId(10));
        let group = Group {
            name: "G".into(),
            members: [a].into_iter().collect(),
        };
        assert_eq!(doc.add_group(group).unwrap(), crate::GroupId(13));
        assert!(doc.holds_id("g13") && doc.holds_id("l10") && doc.holds_id("c5"));
        // Lower ids than the counters already hand out change nothing.
        doc.reserve_ids(["e2"]);
        assert_eq!(doc.add_point(DVec2::Y), EntityId(10));
    }
}

#[cfg(test)]
mod change_log {
    use super::*;

    /// A copy has a lineage of its own, so it starts an empty log (copying the entries made
    /// every copy of a big drawing cost a megabyte), yet still answers for changes after it.
    #[test]
    fn a_copy_starts_its_own_log_and_still_answers_for_later_changes() {
        let mut doc = Document::new();
        let points: Vec<EntityId> = (0..100)
            .map(|i| doc.add_point(DVec2::new(i as f64, 0.0)))
            .collect();
        assert_eq!(doc.changes.entries.len(), 100);
        let mut copy = doc.clone();
        assert!(copy.changes.entries.is_empty());
        assert_ne!(copy.lineage(), doc.lineage());
        let at = copy.revision();
        assert_eq!(
            copy.changes_since(copy.lineage(), at),
            Some(Changes::default())
        );
        assert_eq!(copy.changes_since(doc.lineage(), at), None);
        copy.set_point(points[7], DVec2::new(7.0, 1.0)).unwrap();
        let changes = copy.changes_since(copy.lineage(), at).unwrap();
        assert_eq!(changes.entities, vec![points[7]]);
        // The original keeps its own log.
        assert_eq!(
            doc.changes_since(doc.lineage(), 0).unwrap().entities.len(),
            100
        );
        // Every change is noted before the revision moves on (an edit committed, one rolled
        // back), so a copy's floor is never past its revision.
        doc.begin();
        doc.set_point(points[3], DVec2::new(3.0, 2.0)).unwrap();
        doc.commit("Move");
        doc.begin();
        doc.set_point(points[4], DVec2::new(4.0, 2.0)).unwrap();
        doc.rollback();
        let copy = doc.clone();
        assert!(copy.changes.floor <= copy.revision());
        let at = copy.revision();
        assert_eq!(
            copy.changes_since(copy.lineage(), at),
            Some(Changes::default())
        );
    }

    /// #371: a log past its size keeps each entity's latest change and still answers every
    /// question as the whole log would: frames of a drag moving every point, over many times
    /// the log's least size, asked from every revision on the way (a few each frame).
    #[test]
    fn a_full_log_still_answers_exactly() {
        let mut doc = Document::new();
        let points: Vec<EntityId> = (0..6000)
            .map(|i| doc.add_point(DVec2::new(i as f64, 0.0)))
            .collect();
        let lineage = doc.lineage();
        // Every change, as a log that never let any go: (revision, entity).
        let mut all: Vec<(u64, EntityId)> = Vec::new();
        let mut seed: u64 = 0x0371_c4a9_e10a_5eed;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut asked = Vec::new();
        for frame in 0..60 {
            asked.push(doc.revision());
            // A frame of a drag: every point, or a random handful.
            let moved: Vec<EntityId> = if frame % 2 == 0 {
                points.clone()
            } else {
                (0..200).map(|_| points[rnd(points.len())]).collect()
            };
            for id in moved {
                all.push((doc.revision(), id));
                let at = doc.point(id).unwrap();
                doc.set_point(id, at + DVec2::new(1.0, 0.0)).unwrap();
            }
        }
        assert!(all.len() > 2 * ChangeLog::LIMIT, "{}", all.len());
        for at in asked {
            let mut want: Vec<EntityId> = all
                .iter()
                .filter(|(r, _)| *r >= at)
                .map(|(_, id)| *id)
                .collect();
            want.sort_unstable();
            want.dedup();
            let got = doc.changes_since(lineage, at).expect("still answers");
            assert_eq!(got.entities, want, "since {at}");
        }
    }

    /// #371 review: when a tidy leaves more ids than the log keeps (most of the drawing
    /// deleted, so the limit, which follows the drawing's size, shrank under the log), the
    /// older half goes. A question from before what is left is refused (the cache starts
    /// over); every later one is still answered exactly.
    #[test]
    fn a_log_of_mostly_deleted_ids_lets_the_older_half_go() {
        let mut doc = Document::new();
        let lineage = doc.lineage();
        // Every change, as a log that never let any go: (revision before the change, id).
        let mut all: Vec<(u64, EntityId)> = Vec::new();
        let mut asked = Vec::new();
        let mut points = Vec::new();
        for i in 0..60_000 {
            if i % 1000 == 0 {
                asked.push(doc.revision());
            }
            all.push((doc.revision(), EntityId(u32::MAX)));
            let id = doc.add_point(DVec2::new(i as f64, 0.0));
            all.last_mut().unwrap().1 = id;
            points.push(id);
        }
        // A mass delete: the drawing drops to 1,000 points, so the log's limit to its least.
        // (Asked only between calls, so each change's revision can be the call's first.)
        asked.push(doc.revision());
        all.extend(points[1000..].iter().map(|&id| (doc.revision(), id)));
        doc.delete(points[1000..].iter().copied());
        // Then more changes, through and past the tidy.
        for frame in 0..40 {
            asked.push(doc.revision());
            for &id in &points[..1000] {
                if frame % 4 == 0 || id.0 % 7 == 0 {
                    all.push((doc.revision(), id));
                    let at = doc.point(id).unwrap();
                    doc.set_point(id, at + DVec2::new(1.0, 0.0)).unwrap();
                }
            }
        }
        asked.push(doc.revision());
        assert_eq!(doc.len(), 1000);
        assert!(doc.changes.floor > 0, "the older half went");
        let mut refused = 0;
        for at in asked {
            let Some(got) = doc.changes_since(lineage, at) else {
                assert!(at < doc.changes.floor, "refused since {at}");
                refused += 1;
                continue;
            };
            let mut want: Vec<EntityId> = all
                .iter()
                .filter(|(r, _)| *r >= at)
                .map(|(_, id)| *id)
                .collect();
            want.sort_unstable();
            want.dedup();
            assert_eq!(got.entities, want, "since {at}");
        }
        assert!(refused > 0);
        // What is left is bounded by the drawing's size, not by every id it ever had.
        assert!(doc.changes.entries.len() <= 2 * ChangeLog::LIMIT);
    }

    /// Perf baseline (#371 review): frames of a drag moving every point of a big drawing
    /// (140k points, the 70k-line sample's size). The log keeps each point's latest change
    /// as it goes, so no frame pays for tidying it all at once: the slowest frame stays
    /// near the typical one. Run with `cargo test --release -p drift-core -- --ignored`.
    #[test]
    #[ignore]
    fn perf_change_log_whole_drag() {
        let mut doc = Document::new();
        let points: Vec<EntityId> = (0..140_000)
            .map(|i| doc.add_point(DVec2::new(i as f64, 0.0)))
            .collect();
        let mut frames = Vec::new();
        for _ in 0..40 {
            let start = std::time::Instant::now();
            for &id in &points {
                let at = doc.point(id).unwrap();
                doc.set_point(id, at + DVec2::new(1.0, 0.0)).unwrap();
            }
            frames.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        let mut sorted = frames.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        let max = sorted[sorted.len() - 1];
        println!(
            "whole drag, 140k points, 40 frames: median {median:.1} ms, max {max:.1} ms, \
             log {} entries",
            doc.changes.entries.len()
        );
        // The first frames grow the log's buffers; the rest must not spike.
        let steady = frames[4..].iter().copied().fold(0.0, f64::max);
        assert!(
            steady <= 1.5 * median + 3.0,
            "a frame took {steady:.1} ms, median {median:.1} ms: {frames:.1?}"
        );
    }
}

/// [`Document::reopen`] keeps the step it reopens as the journal's lower layer: an edit
/// reopened and edited again comes out as the step it did when the reopen copied the step's
/// befores into the journal (a transaction begun over the drawing as it was, the step made
/// again in it), and every journal query mid-edit answers as that one's would.
#[cfg(test)]
mod reopened {
    use super::*;
    use crate::{Fill, FillKind, LineKind, Offset, Opening, Path, Wall};

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A drawing with lines, a fill, a wall on a path, an opening in it and an offset.
    fn drawing() -> Document {
        let mut doc = Document::new();
        let p: Vec<EntityId> = (0..8)
            .map(|k| doc.add_point(v(k as f64 * 10.0, (k % 3) as f64)))
            .collect();
        let lines: Vec<EntityId> = (0..7)
            .map(|k| doc.add_line(p[k], p[k + 1]).unwrap())
            .collect();
        doc.add_fill(Fill::new(lines[..3].to_vec(), v(5.0, 0.5), FillKind::Solid));
        let path = doc
            .add_path(Path {
                curves: vec![lines[4]],
                closed: false,
            })
            .unwrap();
        let wall = doc
            .add_wall(Wall::new(path, 2.0, crate::LayerId::DEFAULT))
            .unwrap();
        doc.add_opening(Opening::new(wall, 0, 3.0)).unwrap();
        doc.add_offset(Offset::new(vec![lines[6]], crate::Side::Left, 1.5))
            .unwrap();
        let block = doc.add_block(swept_block(true));
        let mut sweep = crate::Sweep::new(vec![lines[5], lines[6]], crate::Side::Left, block);
        sweep.set = 1;
        doc.add_sweep(sweep).unwrap();
        doc
    }

    /// A block to sweep, with a type (1) or without.
    fn swept_block(typed: bool) -> crate::Block {
        let mut block = crate::Block {
            name: "Casing".into(),
            ..Default::default()
        };
        if typed {
            let wide = crate::blocks::ValueSet {
                name: "Wide".into(),
                ..Default::default()
            };
            block.sets.insert(1, wide);
        }
        block
    }

    /// Whatever every journal query says of `doc` now.
    fn queries(doc: &Document) -> String {
        let touched = doc.entities_touched_in_transaction().into_iter();
        let before: Vec<_> = touched
            .map(|id| (id, doc.entity_before_transaction(id)))
            .collect();
        let in_one = doc.entities_before_in_transaction().into_iter();
        let in_one: Vec<_> = in_one.map(|(id, e)| (id, e.copied())).collect();
        assert_eq!(in_one, before, "every entity's before in one pass");
        let mut out = format!(
            "touched {:?}\ncreated {:?}\nwalls/paths {:?}\nopenings {:?}\noffsets {:?}\ninstances {:?}\ntexts {:?}\n",
            doc.entities_touched_in_transaction(),
            doc.created_in_transaction(),
            doc.walls_and_paths_touched_in_transaction(),
            doc.openings_touched_in_transaction(),
            (
                doc.offsets_touched_in_transaction(),
                doc.sweeps_touched_in_transaction()
            ),
            doc.instances_created_in_transaction(),
            doc.texts_created_in_transaction(),
        );
        for id in (1..40).map(EntityId) {
            out += &format!(
                "{id:?} {} {} {:?}\n",
                doc.touched_in_transaction(id),
                doc.reshaped_in_transaction(id),
                doc.entity_before_transaction(id)
            );
        }
        for n in 1..12 {
            out += &format!(
                "f{n} {:?} {}\nw{n} {:?}\np{n} {:?} {}\no{n} {:?}\nx{n} {:?}\nS{n} {:?}\n",
                doc.fill_before_transaction(crate::FillId(n)),
                doc.fill_created_in_transaction(crate::FillId(n)),
                doc.wall_before_transaction(crate::WallId(n)),
                doc.path_before_transaction(crate::PathId(n)),
                doc.path_created_in_transaction(crate::PathId(n)),
                doc.opening_before_transaction(crate::OpeningId(n)),
                doc.offset_before_transaction(crate::OffsetId(n)),
                doc.sweep_before_transaction(crate::SweepId(n)),
            );
        }
        out
    }

    /// One edit, chosen by `k`: moves, restyles, deletes and new curves, points set back to
    /// where they were, fills changed, removed and put back under their id, walls, openings
    /// and offsets changed or removed.
    fn edit(doc: &mut Document, k: usize, was: &Document) {
        let ids: Vec<EntityId> = doc.iter().map(|(id, _)| id).collect();
        let pick = ids[(k / 16) % ids.len()];
        let n = (k / 1024) % 5;
        match k % 15 {
            0 | 1 => {
                if let Ok(at) = doc.point(pick) {
                    let _ = doc.set_point(pick, at + v(n as f64 - 2.0, 0.25));
                }
            }
            2 => {
                // Back where it was before everything.
                if let Ok(at) = was.point(pick) {
                    let _ = doc.set_point(pick, at);
                }
            }
            3 => doc.set_style(pick, LineKind::Construction),
            4 => {
                if doc.get(pick).is_some_and(|e| !e.kind.is_point()) {
                    doc.delete([pick]);
                }
            }
            5 => {
                let a = doc.add_point(v(n as f64 * 9.0, 9.0));
                let b = doc.add_point(v(n as f64 * 7.0, 19.0));
                let _ = doc.add_line(a, b);
            }
            6 => {
                let found = doc.fills().next().map(|(id, f)| (id, f.clone()));
                if let Some((id, mut f)) = found {
                    f.opacity = n as f64 / 10.0;
                    doc.set_fill(id, f);
                }
            }
            7 => {
                // A fill removed, and maybe put back under its id.
                let found = doc.fills().next().map(|(id, f)| (id, f.clone()));
                if let Some((id, f)) = found {
                    doc.remove_fill(id);
                    if n.is_multiple_of(2) {
                        doc.insert_fill(id, f).unwrap();
                    }
                } else if let Some((id, f)) = was.fills().next() {
                    doc.insert_fill(id, f.clone()).unwrap();
                }
            }
            8 => {
                let found = doc.walls().next().map(|(id, w)| (id, w.clone()));
                if let Some((id, mut w)) = found {
                    w.thickness = 1.0 + n as f64;
                    let _ = doc.set_wall(id, w);
                }
            }
            9 => {
                let found = doc.openings().next().map(|(id, o)| (id, o.clone()));
                if let Some((id, mut o)) = found {
                    if n == 0 {
                        doc.remove_opening(id);
                    } else {
                        o.width = 1.0 + n as f64;
                        let _ = doc.set_opening(id, o);
                    }
                }
            }
            10 => {
                let found = doc.offsets().next().map(|(id, o)| (id, o.clone()));
                if let Some((id, mut o)) = found {
                    o.distance = 0.5 + n as f64;
                    let _ = doc.set_offset(id, o);
                }
            }
            12 => {
                let found = doc.sweeps().next().map(|(id, s)| (id, s.clone()));
                if let Some((id, mut s)) = found {
                    s.reveal.value = n as f64;
                    let _ = doc.set_sweep(id, s);
                }
            }
            13 => {
                // Its type goes or comes back, or its block goes and takes it along.
                let found = doc.blocks().next().map(|(id, _)| id);
                match found {
                    Some(id) if n == 0 => doc.remove_block(id),
                    Some(id) => doc.set_block(id, swept_block(n.is_multiple_of(2))),
                    None => {}
                }
            }
            11 => {
                // Deleted, and a curve made again under the same ids is not possible: a
                // point set back instead after being moved twice.
                if let (Ok(at), Ok(_)) = (was.point(pick), doc.point(pick)) {
                    let _ = doc.set_point(pick, at + v(1.0, 1.0));
                    let _ = doc.set_point(pick, at);
                }
            }
            _ => {
                // A fill set back to what it was before everything.
                if let Some((id, f)) = was.fills().next()
                    && doc.fill(id).is_some()
                {
                    doc.set_fill(id, f.clone());
                }
            }
        }
    }

    #[test]
    fn a_reopened_step_comes_out_as_one_transaction_over_both() {
        let mut seed: u64 = 0x0dd5_eed5_1234_5678;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n.max(1) as u64) as usize
        };
        let mut rolled_back = 0;
        for case in 0..400 {
            let start = drawing();
            let mut reopened = start.clone();
            reopened.begin();
            for _ in 0..1 + rnd(8) {
                let k = rnd(1 << 24);
                edit(&mut reopened, k, &start);
            }
            let tx = reopened.commit("Edit");
            // What reopening did before the lower layer: the step undone, a transaction begun
            // over the drawing as it was, the step made again in it (each change recorded with
            // its before), its ids still taken.
            let mut one = reopened.clone();
            let mut back = History::default();
            back.put_back(tx.clone());
            assert!(back.undo(&mut one));
            one.begin();
            one.replay(&tx);
            reopened.reopen(tx);
            assert_eq!(queries(&reopened), queries(&one), "case {case}: reopened");
            for step in 0..rnd(8) {
                let k = rnd(1 << 24);
                edit(&mut reopened, k, &start);
                edit(&mut one, k, &start);
                assert_eq!(
                    queries(&reopened),
                    queries(&one),
                    "case {case}, edit {step} after the reopen"
                );
            }
            if rnd(4) == 0 {
                // Rolled back: the whole edit undone, as one transaction's rollback.
                rolled_back += 1;
                reopened.rollback();
                one.rollback();
                for (id, e) in start.iter() {
                    assert_eq!(reopened.get(id), Some(e), "case {case}: rolled back");
                }
                assert_eq!(reopened.len(), start.len(), "case {case}: rolled back");
                assert_eq!(
                    format!("{:?}", reopened.fills().collect::<Vec<_>>()),
                    format!("{:?}", start.fills().collect::<Vec<_>>()),
                    "case {case}: rolled back"
                );
                continue;
            }
            let a = reopened.commit("Edit");
            let b = one.commit("Edit");
            assert_eq!(a, b, "case {case}: the steps differ");
        }
        assert!(rolled_back > 30);
    }

    /// #372: a commit's changes, sorted by key alone and kept in boxes, come out exactly as
    /// the full walk made them (each change sorted where it was), over random edits, whole
    /// moves and reopened steps.
    #[test]
    fn a_commit_matches_the_full_journal_walk() {
        let mut seed: u64 = 0x372c_0331_7fa1_5eed;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n.max(1) as u64) as usize
        };
        let commit_both = |doc: &mut Document, case: usize| {
            let mut walk = doc.clone();
            if !walk.restored {
                walk.figure_new_curves();
            }
            let want = walk.changes_by_full_walk();
            let got = doc.commit("Edit");
            assert_eq!(got.changes(), want.as_slice(), "case {case}");
            got
        };
        let mut moved_all = 0;
        let mut reopened = 0;
        for case in 0..400 {
            let start = drawing();
            let mut doc = start.clone();
            doc.begin();
            for _ in 0..rnd(8) {
                let k = rnd(1 << 24);
                edit(&mut doc, k, &start);
            }
            if rnd(3) == 0 {
                // A whole move: every entity, as a big release has it.
                moved_all += 1;
                let all: Vec<EntityId> = doc.iter().map(|(id, _)| id).collect();
                doc.translate(all, v(rnd(5) as f64 - 2.0, 0.5));
            }
            let tx = commit_both(&mut doc, case);
            if rnd(2) == 0 {
                reopened += 1;
                doc.reopen(tx);
                for _ in 0..rnd(6) {
                    let k = rnd(1 << 24);
                    edit(&mut doc, k, &start);
                }
                if rnd(2) == 0 {
                    let some: Vec<EntityId> =
                        doc.iter().map(|(id, _)| id).step_by(1 + rnd(3)).collect();
                    doc.translate(some, v(0.0, rnd(3) as f64 - 1.0));
                }
                commit_both(&mut doc, case);
            }
        }
        assert!(moved_all > 80 && reopened > 150, "{moved_all} {reopened}");
    }
}

/// Layer 0 is a DWG / DXF requirement, not something a Drift drawing starts with (#423).
#[cfg(test)]
mod first_layer {
    use super::*;

    #[test]
    fn a_new_drawing_has_one_layer_named_layer_1_and_no_layer_0() {
        let doc = Document::new();
        let names: Vec<&str> = doc.layers().map(|(_, l)| l.name.as_str()).collect();
        assert_eq!(names, ["Layer 1"]);
        assert_eq!(doc.layer(doc.current_layer()).unwrap().name, "Layer 1");
        // What is drawn goes on it.
        let mut doc = doc;
        let p = doc.add_point(DVec2::new(1.0, 2.0));
        assert_eq!(doc.layer_of(p).name, "Layer 1");
    }

    /// `layer_of` relies on the first layer always being there (#442).
    #[test]
    fn the_first_layer_cannot_be_removed_so_layer_of_always_answers() {
        let mut doc = Document::new();
        assert!(doc.remove_layer(LayerId::DEFAULT).is_err());
        let other = doc.add_layer(Layer::new("Walls"));
        doc.set_current_layer(other).unwrap();
        let p = doc.add_point(DVec2::new(1.0, 2.0));
        assert_eq!(doc.layer_of(p).name, "Walls");
        doc.remove_layer(other).unwrap();
        assert_eq!(doc.layer_of(p).name, "Layer 1");
        // An id the drawing doesn't have falls back to the first layer.
        assert_eq!(doc.layer_of(EntityId(9_999_999)).name, "Layer 1");
    }
}

/// `set_entity_kind_exact` hands anything but an arc to `set_entity_kind` (#442).
#[cfg(test)]
mod exact_kind {
    use super::*;

    #[test]
    fn a_line_goes_through_set_entity_kind_and_its_checks() {
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(10.0, 0.0));
        let c = doc.add_point(DVec2::new(0.0, 10.0));
        let line = doc.add_line(a, b).unwrap();
        doc.set_entity_kind_exact(line, EntityKind::Line { a, b: c })
            .unwrap();
        assert!(matches!(
            doc.get(line).map(|e| e.kind),
            Some(EntityKind::Line { a: x, b: y }) if x == a && y == c
        ));
        assert!(matches!(
            doc.set_entity_kind_exact(line, EntityKind::Line { a, b: a }),
            Err(DocumentError::Degenerate("line"))
        ));
    }
}

/// The document never holds a text a file can't: no size, bad spacing or wrap (#568).
#[cfg(test)]
mod text_height {
    use super::*;
    use crate::SketchText;

    #[test]
    fn a_new_text_with_no_size_takes_the_drawing_text_height() {
        let mut doc = Document::new();
        let usual = doc.draft_style().text_world_height();
        for h in [0.0, -3.0, f64::NAN, f64::INFINITY] {
            let mut text = SketchText::new("A", DVec2::ZERO, h);
            text.spacing = 0.0;
            text.wrap = Some(-1.0);
            let id = doc.add_text(text.clone());
            let t = doc.text(id).unwrap();
            assert_eq!(t.height, usual, "{h}");
            assert_eq!((t.spacing, t.wrap), (SketchText::SPACING, None));
            doc.insert_text(TextId(900), text);
            assert_eq!(doc.text(TextId(900)).unwrap().height, usual, "{h}");
        }
    }

    #[test]
    fn changing_a_text_to_no_size_keeps_its_height() {
        let mut doc = Document::new();
        let id = doc.add_text(SketchText::new("A", DVec2::ZERO, 4.0));
        for h in [0.0, -3.0, f64::NAN, f64::NEG_INFINITY] {
            let mut text = doc.text(id).unwrap().clone();
            text.height = h;
            text.text = format!("{h}");
            doc.set_text(id, text);
            let t = doc.text(id).unwrap();
            assert_eq!((t.height, t.text.as_str()), (4.0, format!("{h}").as_str()));
        }
        let mut text = doc.text(id).unwrap().clone();
        text.height = 6.0;
        doc.set_text(id, text);
        assert_eq!(doc.text(id).unwrap().height, 6.0);
    }
}

/// [`Document::move_points`] (a drag's whole move, #253) leaves the document, its revision,
/// its change log and the step committed as [`Document::set_point`] one point at a time
/// does: in a fresh transaction, in one reopened on the step before, and outside one, with
/// points already in place, ids that aren't points and places that aren't finite.
#[cfg(test)]
mod move_points {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn one_by_one(doc: &mut Document, points: &[(EntityId, DVec2)], offset: DVec2) {
        for &(id, p) in points {
            let at = p + offset;
            if doc.point(id).ok() != Some(at) {
                let _ = doc.set_point(id, at);
            }
        }
    }

    /// Both ways from the same document, compared.
    fn same(doc: &Document, points: &[(EntityId, DVec2)], offset: DVec2, what: &str) {
        let (mut a, mut b) = (doc.clone(), doc.clone());
        let (from_a, from_b) = (a.revision(), b.revision());
        one_by_one(&mut a, points, offset);
        b.move_points(points, offset);
        assert!(a == b, "{what}: the drawing");
        assert_eq!(a.revision(), b.revision(), "{what}: revision");
        assert_eq!(
            a.geometry() == doc.geometry(),
            b.geometry() == doc.geometry(),
            "{what}"
        );
        let changes = |d: &Document, from| d.changes_since(d.lineage(), from).map(|c| c.entities);
        assert_eq!(changes(&a, from_a), changes(&b, from_b), "{what}: changes");
        if a.in_transaction() {
            assert_eq!(a.commit("Move"), b.commit("Move"), "{what}: the step");
        }
    }

    #[test]
    fn move_points_is_set_point_one_by_one() {
        let mut doc = Document::new();
        let p: Vec<EntityId> = (0..12)
            .map(|i| doc.add_point(v(i as f64 * 3.0, (i % 4) as f64)))
            .collect();
        let line = doc.add_line(p[0], p[1]).unwrap();
        let c = doc.add_point(v(50.0, 50.0));
        let s = doc.add_point(v(60.0, 50.0));
        let e = doc.add_point(v(50.0, 60.0));
        doc.add_arc(c, s, e).unwrap();
        let circle = doc.add_circle(p[5], 2.0).unwrap();
        let at = |doc: &Document, ids: &[EntityId]| -> Vec<(EntityId, DVec2)> {
            ids.iter()
                .map(|&id| (id, doc.point(id).unwrap_or(DVec2::ZERO)))
                .collect()
        };
        // Points in no id order, one twice, a line and a circle (not points), an id that
        // isn't there; one point already where it goes.
        let mut ids = vec![
            p[7],
            p[2],
            c,
            s,
            e,
            p[2],
            p[0],
            line,
            circle,
            EntityId(9_999),
        ];
        ids.extend(p[8..].iter().copied());
        let mut points = at(&doc, &ids);
        let offset = v(1.5, -2.25);
        points[1].1 = doc.point(p[2]).unwrap() - offset;
        same(&doc, &points, offset, "outside a transaction");
        same(&doc, &points, DVec2::ZERO, "no offset");
        let mut nan = points.clone();
        nan[0].1 = v(f64::NAN, 0.0);
        same(&doc, &nan, offset, "a place not finite");

        doc.begin();
        same(&doc, &points, offset, "a fresh transaction");
        // Frames of a drag: the same points again, further each time.
        let mut frames = doc.clone();
        for k in 1..4 {
            same(&frames, &points, offset * k as f64, &format!("frame {k}"));
            frames.move_points(&points, offset * k as f64);
        }
        same(&frames, &points, offset, "back to the first frame");

        // Reopened on a step that moved some of them: those touched again, and new ones.
        one_by_one(&mut doc, &points[..4], v(9.0, 9.0));
        let step = doc.commit("Earlier");
        doc.reopen(step);
        same(&doc, &points, offset, "reopened");
    }
}

/// A view's title can name the sheets that refer to it: those that show a mark pointing at it
/// or the view it is a detail of, by the numbers they have now.
#[test]
fn a_views_references_are_the_sheets_that_show_its_marks() {
    use crate::{Detail, View, Viewport};
    let mut doc = Document::new();
    let crop = |x: f64| crate::Bounds {
        min: DVec2::new(x, 0.0),
        max: DVec2::new(x + 100.0, 100.0),
    };
    let plan = doc.add_view(View::new("Plan", crop(0.0), 10.0));
    let far = doc.add_view(View::new("Yard", crop(1000.0), 10.0));
    let section = doc.add_view(View::new("Section", crop(2000.0), 10.0));
    let mut detail = View::new("Detail", crop(0.0), 5.0);
    detail.detail = Some(Detail::new(plan, "1"));
    let detail = doc.add_view(detail);
    let mark = doc
        .add_annotation(crate::Annotation::Section {
            set: Default::default(),
            a: DVec2::new(-20.0, 50.0),
            b: DVec2::new(120.0, 50.0),
            via: Vec::new(),
            label: "A".into(),
            sheet: String::new(),
            flip: false,
            view: Some(section),
        })
        .unwrap();
    let mut ids = Vec::new();
    for (number, view) in [
        ("A-101", plan),
        ("A-102", far),
        ("A-301", section),
        ("", plan),
    ] {
        let mut s = crate::Sheet::new("Spare");
        s.fields.number = number.into();
        let mut port = Viewport::new(view, DVec2::splat(100.0));
        port.title = true;
        port.caption.references = true;
        s.viewports.push(port);
        ids.push(doc.add_sheet(s));
    }
    // Not the sheet it is on, nor one whose view doesn't reach the mark; a sheet without a
    // number goes by its name.
    assert_eq!(doc.view_referenced_on(section), ["A-101", "Spare"]);
    assert_eq!(doc.view_referenced_on(detail), ["A-101", "Spare"]);
    assert!(doc.view_referenced_on(plan).is_empty());
    let on = |doc: &Document| {
        let s = doc.sheet(ids[2]).unwrap();
        doc.placed_views(s)[0].referenced_on.clone()
    };
    assert_eq!(on(&doc), ["A-101", "Spare"]);
    // A detail moved off its view's crop is outlined nowhere, and two sheets of one number
    // are named once.
    let was = doc.view(detail).unwrap().clone();
    let mut away = was.clone();
    away.center = DVec2::new(5000.0, 0.0);
    doc.set_view(detail, away);
    assert!(doc.view_referenced_on(detail).is_empty());
    doc.set_view(detail, was);
    let spare = doc.sheet(ids[3]).unwrap().clone();
    let mut twin = spare.clone();
    twin.fields.number = "A-101".into();
    doc.set_sheet(ids[3], twin);
    assert_eq!(doc.view_referenced_on(section), ["A-101"]);
    doc.set_sheet(ids[3], spare);
    // A round view hides a mark in the corners of the square round it.
    let was = doc.view(far).unwrap().clone();
    let mut round = was.clone();
    round.detail = Some(Detail::new(plan, "2"));
    round.size = DVec2::splat(100.0);
    round.center = DVec2::new(165.0, 95.0);
    doc.set_view(far, round.clone());
    assert!(
        !doc.view_referenced_on(section)
            .contains(&"A-102".to_owned())
    );
    round.center = DVec2::new(150.0, 60.0);
    doc.set_view(far, round);
    assert!(
        doc.view_referenced_on(section)
            .contains(&"A-102".to_owned())
    );
    doc.set_view(far, was);
    // Renumbered, it follows; with the mark off sheets, or notes off in the view, it goes.
    let mut s = doc.sheet(ids[0]).unwrap().clone();
    s.fields.number = "A-111".into();
    doc.set_sheet(ids[0], s);
    assert_eq!(on(&doc), ["A-111", "Spare"]);
    let r = crate::AnnotationRef::Annotation(mark);
    let mut shown = doc.shown(r);
    shown.sheets = false;
    doc.set_shown(r, shown);
    assert!(on(&doc).is_empty());
    shown.sheets = true;
    doc.set_shown(r, shown);
    let mut quiet = doc.view(plan).unwrap().clone();
    quiet.notes = false;
    doc.set_view(plan, quiet);
    assert!(on(&doc).is_empty());
    // It is worked out only where the title asks for it.
    let mut s = doc.sheet(ids[2]).unwrap().clone();
    s.viewports[0].caption.references = false;
    doc.set_sheet(ids[2], s);
    assert!(on(&doc).is_empty());
}

/// A view's looks for layers (#805) go with it into a copy, are let go of with their layer, and
/// come back with it; one that sets nothing isn't kept.
#[test]
fn a_views_layer_looks_follow_their_layers() {
    use crate::{LayerLook, PlacedView, View, Viewport};
    let mut doc = Document::new();
    let mut history = History::default();
    let layer = doc.add_layer(crate::Layer::new("Walls"));
    let crop = crate::Bounds {
        min: DVec2::ZERO,
        max: DVec2::splat(100.0),
    };
    let mut view = View::new("Plan", crop, 10.0);
    let look = LayerLook {
        halftone: true,
        ..Default::default()
    };
    view.layer_looks.insert(layer, look);
    let id = doc.add_view(view.clone());
    let mut sheet = crate::Sheet::new("A-101");
    sheet.viewports.push(Viewport::new(id, DVec2::splat(100.0)));
    let sheet = doc.add_sheet(sheet);
    doc.begin();
    doc.remove_layer(layer).unwrap();
    history.push(doc.commit("Delete layer"));
    assert!(doc.view(id).unwrap().layer_looks.is_empty());
    assert!(history.undo(&mut doc));
    assert_eq!(doc.view(id).unwrap(), &view);
    // Set through the sheet, with one that sets nothing among them.
    let mut placed: PlacedView = doc.placed_views(doc.sheet(sheet).unwrap()).remove(0);
    assert_eq!(placed.layer_looks, view.layer_looks);
    placed
        .layer_looks
        .insert(crate::LayerId::DEFAULT, LayerLook::default());
    (placed.fills, placed.texts) = (false, false);
    doc.set_placed_view(sheet, 0, &placed);
    let now = doc.view(id).unwrap();
    assert_eq!(now.layer_looks, view.layer_looks);
    assert_eq!((now.fills, now.texts), (false, false));
}

/// A plan at 1:50 (the annotation scale) on two sheets, once each: the drawing, the view and
/// the sheets.
fn plan_on_two_sheets() -> (Document, crate::ViewId, [crate::SheetId; 2]) {
    use crate::{View, Viewport};
    let mut doc = Document::new();
    let mut style = doc.draft_style();
    style.scale = 50.0;
    doc.set_draft_style(style);
    let crop = crate::Bounds {
        min: DVec2::ZERO,
        max: DVec2::new(1000.0, 500.0),
    };
    let plan = doc.add_view(View::new("Plan", crop, 50.0).annotated_for(50.0));
    let sheets = ["A-101", "A-102"].map(|name| {
        let mut s = crate::Sheet::new(name);
        s.fields.number = name.into();
        s.viewports
            .push(Viewport::new(plan, DVec2::new(200.0, 150.0)));
        doc.add_sheet(s)
    });
    (doc, plan, sheets)
}

/// Viewport `k` of `sheet`, as it is placed.
fn placed_at(doc: &Document, sheet: crate::SheetId, k: usize) -> crate::PlacedView {
    doc.placed_views(doc.sheet(sheet).unwrap()).remove(k)
}

/// A template that sets the fills, and leaves out layer `hidden`.
fn bare(hidden: crate::LayerId) -> crate::ViewTemplate {
    crate::ViewTemplate {
        name: "Bare".into(),
        fills: Some(false),
        hidden_layers: Some([hidden].into()),
        ..Default::default()
    }
}

#[test]
fn editing_a_template_changes_every_view_that_uses_it_and_leaves_their_own_settings() {
    let (mut doc, plan, _) = plan_on_two_sheets();
    let mut history = History::default();
    let [walls, notes] = ["Walls", "Notes"].map(|n| doc.add_layer(crate::Layer::new(n)));
    let mut other = doc.view(plan).unwrap().clone();
    (other.name, other.texts, other.scale) = ("Section".into(), false, 20.0);
    let other = doc.add_view(other);
    let mut third = doc.view(plan).unwrap().clone();
    third.construction = true;
    let third = doc.add_view(third);
    let id = doc.add_view_template(bare(walls)).unwrap();
    for v in [plan, other] {
        let mut view = doc.view(v).unwrap().clone();
        view.template = Some(id);
        doc.set_view(v, view);
        let now = doc.view(v).unwrap();
        assert!(!now.fills && now.hidden_layers == [walls].into());
    }
    assert_eq!(doc.view_template_uses(id), 2);
    let before = doc.clone();
    let mut t = doc.view_template(id).unwrap().clone();
    (t.fills, t.hidden_layers) = (Some(true), Some([notes].into()));
    t.name = " Notes off ".into();
    doc.begin();
    doc.set_view_template(id, t.clone()).unwrap();
    history.push(doc.commit("Change view template"));
    for v in [plan, other] {
        let (now, was) = (doc.view(v).unwrap(), before.view(v).unwrap());
        assert!(now.fills && now.hidden_layers == [notes].into());
        let rest = crate::View {
            fills: was.fills,
            hidden_layers: was.hidden_layers.clone(),
            ..now.clone()
        };
        assert_eq!(rest, *was, "the rest is its own");
    }
    assert_eq!(doc.view(third), before.view(third));
    assert_eq!(doc.view_template(id).unwrap().name, "Notes off");
    let after = doc.clone();
    assert!(history.undo(&mut doc));
    assert_eq!(doc, before);
    assert!(history.redo(&mut doc));
    assert_eq!(doc, after);
    // What it no longer sets is each view's own, as it was.
    t.name = "Notes off".into();
    t.fills = None;
    doc.set_view_template(id, t.clone()).unwrap();
    let mut view = doc.view(plan).unwrap().clone();
    assert!(view.fills);
    view.fills = false;
    doc.set_view(plan, view);
    assert!(!doc.view(plan).unwrap().fills && doc.view(other).unwrap().fills);
    // No two have a name, and none is without.
    use crate::ViewTemplateError::{Blank, Taken};
    assert_eq!(doc.add_view_template(t.clone()), Err(Taken));
    t.name = "  ".into();
    assert_eq!(doc.set_view_template(id, t), Err(Blank));
    assert_eq!(doc.free_view_template_name("Notes off"), "Notes off 2");
}

#[test]
fn a_template_holds_against_what_would_change_its_settings() {
    let (mut doc, plan, [a, _]) = plan_on_two_sheets();
    let walls = doc.add_layer(crate::Layer::new("Walls"));
    let mut t = bare(walls);
    t.dimensions = Some(true);
    let id = doc.add_view_template(t).unwrap();
    let stale = placed_at(&doc, a, 0);
    let mut view = doc.view(plan).unwrap().clone();
    view.template = Some(id);
    doc.set_view(plan, view);
    // Written from the sheet by something that saw it as it was: moved, and still the
    // template's.
    let mut moved = stale;
    moved.frame.at.x += 10.0;
    moved.texts = false;
    doc.set_placed_view(a, 0, &moved);
    let now = doc.view(plan).unwrap();
    assert!(!now.fills && !now.texts && now.hidden_layers == [walls].into());
    assert_eq!(now.template, Some(id));
    assert_eq!(placed_at(&doc, a, 0).frame.at, moved.frame.at);
    // Its Notes go by the scale still, and its Dimensions don't: another scale for the view,
    // then for the drawing.
    let mut view = now.clone();
    view.scale = 20.0;
    doc.set_view(plan, view);
    let switches = |doc: &Document| {
        let v = doc.view(plan).unwrap();
        (v.dimensions, v.notes)
    };
    assert_eq!(switches(&doc), (true, false));
    let mut style = doc.draft_style();
    style.scale = 20.0;
    doc.set_draft_style(style);
    assert_eq!(switches(&doc), (true, true));
    // One made of it leaves both to each view, unless they were set by hand.
    let mut view = doc.view(plan).unwrap().clone();
    let made = crate::ViewTemplate::of("Plans", &view, 20.0);
    assert_eq!((made.dimensions, made.notes), (None, None));
    assert!(made.fits(&view));
    view.notes = false;
    let made = crate::ViewTemplate::of("Plans", &view, 20.0);
    assert_eq!((made.dimensions, made.notes), (None, Some(false)));
    // (Given to a view at another scale, its Dimensions stay off, as they were.)
    let mut far = doc.view(plan).unwrap().clone();
    (far.template, far.scale) = (None, 100.0);
    far = far.annotated_for(20.0);
    made.give(&mut far);
    assert_eq!((far.dimensions, far.notes), (false, false));
}

#[test]
fn a_deleted_template_or_layer_leaves_views_as_they_look() {
    let (mut doc, plan, _) = plan_on_two_sheets();
    let mut history = History::default();
    let walls = doc.add_layer(crate::Layer::new("Walls"));
    let id = doc.add_view_template(bare(walls)).unwrap();
    let mut view = doc.view(plan).unwrap().clone();
    view.template = Some(id);
    doc.set_view(plan, view);
    let before = doc.clone();
    doc.begin();
    doc.remove_layer(walls).unwrap();
    history.push(doc.commit("Delete layer"));
    let t = doc.view_template(id).unwrap();
    assert_eq!(t.hidden_layers, Some(BTreeSet::new()));
    assert!(t.fits(doc.view(plan).unwrap()));
    assert!(history.undo(&mut doc));
    assert_eq!(doc, before);
    doc.begin();
    doc.remove_view_template(id);
    history.push(doc.commit("Delete view template"));
    let now = doc.view(plan).unwrap();
    assert!(!now.fills && now.hidden_layers == [walls].into() && now.template.is_none());
    assert!(history.undo(&mut doc));
    assert_eq!(doc, before);
    // One that isn't there is followed by none.
    let mut view = doc.view(plan).unwrap().clone();
    view.template = Some(crate::ViewTemplateId(999));
    doc.set_view(plan, view);
    assert_eq!(doc.view(plan).unwrap().template, None);
}

/// A placement's own Dimensions and Notes aren't the view's, nor its template's.
#[test]
fn a_placements_own_switches_are_not_the_templates() {
    let (mut doc, plan, [a, b]) = plan_on_two_sheets();
    let mut own = placed_at(&doc, a, 0);
    (own.own, own.notes) = (true, true);
    doc.set_placed_view(a, 0, &own);
    let t = crate::ViewTemplate {
        name: "Quiet".into(),
        notes: Some(false),
        opening_marks: Some(true),
        ..Default::default()
    };
    let id = doc.add_view_template(t).unwrap();
    let mut view = doc.view(plan).unwrap().clone();
    view.template = Some(id);
    doc.set_view(plan, view);
    assert!(placed_at(&doc, a, 0).notes && !placed_at(&doc, b, 0).notes);
    assert!(placed_at(&doc, a, 0).opening_marks);
}

/// A placement with a crop and scale of its own (#805) is framed alone: its view and the
/// view's other placement stay as they are, whatever is done to it, and it as it is, whatever
/// is done to them.
#[test]
fn cropping_one_placement_leaves_the_views_other_placement_alone() {
    let (mut doc, plan, [a, b]) = plan_on_two_sheets();
    let mut history = History::default();
    let (view, on_b) = (doc.view(plan).unwrap().clone(), placed_at(&doc, b, 0));
    // Turned on, nothing moves.
    let shared = placed_at(&doc, a, 0);
    let mut own = shared.clone();
    own.own = true;
    doc.begin();
    doc.set_placed_view(a, 0, &own);
    history.push(doc.commit("Own crop"));
    let now = placed_at(&doc, a, 0);
    assert!(now.own && !shared.own);
    assert_eq!(
        (now.scale, now.center, now.frame),
        (shared.scale, shared.center, shared.frame)
    );
    assert_eq!((now.dimensions, now.notes), (true, true));
    // Framed at another scale and place, it alone changes; its switches follow its scale.
    let mut own = now;
    own.scale = 20.0;
    own.center = DVec2::new(300.0, 200.0);
    own.frame.size = DVec2::new(20.0, 15.0);
    doc.set_placed_view(a, 0, &own);
    let now = placed_at(&doc, a, 0);
    assert_eq!((now.dimensions, now.notes), (false, false));
    assert_eq!(now.crop().size(), DVec2::new(400.0, 300.0));
    assert_eq!(doc.view(plan).unwrap(), &view);
    assert_eq!(placed_at(&doc, b, 0), on_b);
    assert_eq!(doc.sheet_scale_text(doc.sheet(a).unwrap()), "1:20");
    assert_eq!(doc.sheet_scale_text(doc.sheet(b).unwrap()), "1:50");
    assert_eq!(doc.sheets_shared_scale(), None);
    // Switched on by hand they stay so at another scale.
    let mut own = now;
    own.notes = true;
    doc.set_placed_view(a, 0, &own);
    own.scale = 25.0;
    doc.set_placed_view(a, 0, &own);
    let kept = placed_at(&doc, a, 0);
    assert_eq!((kept.dimensions, kept.notes), (false, true));
    // The view changed through its other sheet: this one keeps its frame, and takes the rest.
    let mut other = on_b.clone();
    other.scale = 100.0;
    other.construction = true;
    other.name = "Ground floor".into();
    doc.set_placed_view(b, 0, &other);
    let now = placed_at(&doc, a, 0);
    assert_eq!(
        (now.scale, now.center, now.frame),
        (kept.scale, kept.center, kept.frame)
    );
    assert_eq!((now.dimensions, now.notes), (false, true));
    assert_eq!(
        (now.name.as_str(), now.construction),
        ("Ground floor", true)
    );
    // Turned off, it is as its view is, and the view as it was.
    let view = doc.view(plan).unwrap().clone();
    let mut off = now;
    off.own = false;
    doc.set_placed_view(a, 0, &off);
    assert_eq!(doc.view(plan).unwrap(), &view);
    let now = placed_at(&doc, a, 0);
    assert_eq!(
        (now.scale, now.center, now.crop()),
        (view.scale, view.center, view.crop())
    );
    assert!(!now.own);
    assert_eq!(doc.sheet(a).unwrap().viewports[0].framing, None);
}

/// A new annotation scale brings along a placement's own switches, as it does a view's (#426),
/// and what can't be drawn is never kept.
#[test]
fn a_placements_own_switches_follow_the_annotation_scale() {
    let (mut doc, _, [a, _]) = plan_on_two_sheets();
    let mut own = placed_at(&doc, a, 0);
    (own.own, own.scale) = (true, 20.0);
    doc.set_placed_view(a, 0, &own);
    // (Turned on and rescaled in one go, the switches are still as they were typed.)
    own.dimensions = false;
    own.notes = false;
    doc.set_placed_view(a, 0, &own);
    let mut style = doc.draft_style();
    style.scale = 20.0;
    let before = doc.clone();
    let mut history = History::default();
    doc.begin();
    doc.set_draft_style(style);
    history.push(doc.commit("Scale"));
    let now = placed_at(&doc, a, 0);
    assert_eq!((now.dimensions, now.notes), (true, true));
    assert!(history.undo(&mut doc));
    assert_eq!(doc, before);
    for bad in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        let mut sheet = doc.sheet(a).unwrap().clone();
        sheet.viewports[0].framing.as_mut().unwrap().scale = bad;
        doc.set_sheet(a, sheet);
        assert_eq!(doc.sheet(a).unwrap().viewports[0].framing, None, "{bad}");
        assert!(history.undo(&mut doc) || doc.sheet(a).is_some());
        doc = before.clone();
    }
}

/// "Referenced on", and a detail's outline on its parent, go by the crop of each placement.
#[test]
fn what_refers_to_a_view_is_seen_in_each_placements_own_crop() {
    use crate::{Detail, DetailShape, View, Viewport};
    let (mut doc, plan, [a, b]) = plan_on_two_sheets();
    let crop = crate::Bounds {
        min: DVec2::new(800.0, 300.0),
        max: DVec2::new(900.0, 400.0),
    };
    let mut detail = View::new("Detail A", crop, 10.0);
    detail.detail = Some(Detail {
        bubble: None,
        set: Default::default(),
        parent: Some(plan),
        label: "A".into(),
        shape: DetailShape::Rectangle,
        angle: 0.0,
    });
    let detail = doc.add_view(detail);
    let mut sheet = doc.sheet(b).unwrap().clone();
    sheet
        .viewports
        .push(Viewport::new(detail, DVec2::new(100.0, 60.0)));
    doc.set_sheet(b, sheet);
    assert_eq!(doc.view_referenced_on(detail), ["A-101", "A-102"]);
    // On A-101 the plan is cropped to its left half, where the detail isn't.
    let mut own = placed_at(&doc, a, 0);
    own.own = true;
    own.center = DVec2::new(250.0, 250.0);
    own.frame.size = DVec2::new(10.0, 10.0);
    doc.set_placed_view(a, 0, &own);
    assert_eq!(doc.view_referenced_on(detail), ["A-102"]);
    let outlines = |doc: &Document, s| {
        let sheet = doc.sheet(s).unwrap();
        doc.detail_callouts(sheet, &placed_at(doc, s, 0)).len()
    };
    assert_eq!([outlines(&doc, a), outlines(&doc, b)], [0, 1]);
}

/// A detail made round is as wide as its rectangle was long on every sheet, whether a
/// placement has a crop of its own or not, and whichever it was done through.
#[test]
fn a_detail_made_round_is_widened_in_every_crop() {
    use crate::{Detail, DetailShape};
    for through in [0, 1] {
        let (mut doc, plan, sheets) = plan_on_two_sheets();
        let mut view = doc.view(plan).unwrap().clone();
        view.detail = Some(Detail {
            bubble: None,
            set: Default::default(),
            parent: None,
            label: "A".into(),
            shape: DetailShape::Rectangle,
            angle: 0.0,
        });
        doc.set_view(plan, view);
        let mut own = placed_at(&doc, sheets[0], 0);
        own.own = true;
        own.frame.size = DVec2::new(8.0, 4.0);
        doc.set_placed_view(sheets[0], 0, &own);
        // As the Inspector does it.
        let mut round = placed_at(&doc, sheets[through], 0);
        round.detail.as_mut().unwrap().shape = DetailShape::Circle;
        round.frame.size = DVec2::splat(round.frame.size.max_element());
        doc.set_placed_view(sheets[through], 0, &round);
        assert_eq!(doc.view(plan).unwrap().size, DVec2::splat(1000.0));
        let sizes = sheets.map(|s| placed_at(&doc, s, 0).crop().size());
        assert_eq!(
            sizes,
            [DVec2::splat(400.0), DVec2::splat(1000.0)],
            "{through}"
        );
    }
}

/// What is locked and grouped on a sheet (#805) goes with it into a copy, under the copy's
/// ids; what is taken off is let go of, a group of one goes, and undo brings it back.
#[test]
fn locks_and_groups_follow_what_is_on_the_sheet() {
    use crate::{SheetAnnotation, SheetItem};
    let (mut doc, _, [a, _]) = plan_on_two_sheets();
    let mut history = History::default();
    let port = doc.tie_viewport(a, 0).unwrap();
    let note = |x: f64| SheetAnnotation::note("NOTE", DVec2::new(x, 40.0));
    let notes = [30.0, 60.0, 90.0].map(|x| doc.add_sheet_annotation(a, note(x)).unwrap());
    let view = SheetItem::View(port);
    let [one, two, three] = notes.map(SheetItem::Annotation);
    let mut sheet = doc.sheet(a).unwrap().clone();
    sheet.group([view, one].into());
    sheet.group([two, three].into());
    sheet.locked.insert(one);
    // (Grouped again, it is in the new group alone; one left on its own is in none.)
    sheet.group([two, view, one].into());
    assert_eq!(sheet.groups, [[view, one, two].into()]);
    doc.set_sheet(a, sheet);
    let sheet = doc.sheet(a).unwrap().clone();
    assert!(
        [view, one, two]
            .iter()
            .all(|i| doc.stays_on_sheet(&sheet, *i))
    );
    assert!(!doc.stays_on_sheet(&sheet, three));
    // A copy of the sheet has its own.
    let copy = doc.add_sheet(sheet.clone());
    let c = doc.sheet(copy).unwrap();
    assert_eq!(
        (c.groups.len(), c.groups[0].len(), c.locked.len()),
        (1, 3, 1)
    );
    let its = c.groups[0].iter().chain(&c.locked);
    assert!(its.clone().all(|i| c.has_item(*i) && !sheet.has_item(*i)));
    // Its view and a note taken off: nothing is left of the group, and undo has it back.
    doc.begin();
    let mut off = sheet.clone();
    off.viewports.clear();
    doc.set_sheet(a, off);
    assert_eq!(doc.sheet(a).unwrap().groups, [[one, two].into()]);
    doc.remove_sheet_annotation(a, notes[0]);
    let now = doc.sheet(a).unwrap();
    assert!(now.groups.is_empty() && now.locked.is_empty());
    history.push(doc.commit("Take off"));
    assert!(history.undo(&mut doc));
    assert_eq!(doc.sheet(a).unwrap(), &sheet);
}

/// Two details of the plan of [`plan_on_two_sheets`], a section and a two-way elevation in it
/// that point at the first: the drawing, the plan, the detail, the marks and the sheets.
fn marked_plan() -> (
    Document,
    [crate::ViewId; 2],
    [crate::AnnotationId; 2],
    [crate::SheetId; 2],
) {
    use crate::{Annotation, Arm, Detail, View, Viewport};
    let (mut doc, plan, sheets) = plan_on_two_sheets();
    let crop = crate::Bounds {
        min: DVec2::new(400.0, 200.0),
        max: DVec2::new(500.0, 300.0),
    };
    let mut view = View::new("Detail A", crop, 10.0);
    view.detail = Some(Detail::new(plan, "A"));
    let detail = doc.add_view(view);
    // (Placed twice on the second sheet.)
    let mut s = doc.sheet(sheets[1]).unwrap().clone();
    for x in [60.0, 90.0] {
        s.viewports.push(Viewport::new(detail, DVec2::new(x, 60.0)));
    }
    doc.set_sheet(sheets[1], s);
    let section = Annotation::Section {
        a: DVec2::new(100.0, 100.0),
        b: DVec2::new(900.0, 100.0),
        via: Vec::new(),
        label: "A".into(),
        sheet: String::new(),
        flip: false,
        view: Some(detail),
        set: Default::default(),
    };
    let arm = Arm {
        angle: 90.0,
        label: "2".into(),
        sheet: String::new(),
        view: Some(detail),
        port: None,
    };
    let elevation = Annotation::Elevation {
        at: DVec2::new(200.0, 200.0),
        angle: 0.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: vec![arm],
        set: Default::default(),
    };
    let marks = [section, elevation].map(|a| doc.add_annotation(a).unwrap());
    (doc, [plan, detail], marks, sheets)
}

#[test]
fn a_mark_is_left_out_of_a_view_coarser_than_its_scale() {
    let (mut doc, [plan, detail], [section, elevation], [a, _]) = marked_plan();
    // The first sheet shows the plan at a scale of its own, notes and all.
    let mut own = placed_at(&doc, a, 0);
    (own.own, own.scale) = (true, 100.0);
    doc.set_placed_view(a, 0, &own);
    let mut own = placed_at(&doc, a, 0);
    (own.notes, own.scale) = (true, 100.0);
    doc.set_placed_view(a, 0, &own);
    doc.remove_annotation(elevation);
    let on = |doc: &Document| doc.view_referenced_on(detail);
    assert_eq!(on(&doc), ["A-101", "A-102"]);
    let r = crate::AnnotationRef::Annotation(section);
    let limit = |doc: &mut Document, n: Option<f64>| {
        let mut mark = doc.annotation(section).unwrap().clone();
        mark.set_mut().unwrap().coarsest = n;
        doc.set_annotation(section, mark).unwrap();
        let mut v = doc.view(detail).unwrap().clone();
        v.detail.as_mut().unwrap().set.coarsest = n;
        doc.set_view(detail, v);
    };
    let callouts = |doc: &Document| {
        let on = |s| doc.detail_callouts(doc.sheet(s).unwrap(), &placed_at(doc, s, 0));
        doc.sheets().map(|(s, _)| on(s).len()).collect::<Vec<_>>()
    };
    assert_eq!(callouts(&doc), [1, 1]);
    // Exactly the limit still shows it.
    limit(&mut doc, Some(50.0));
    assert!(doc.mark_in_view(r, plan, 50.0) && !doc.mark_in_view(r, plan, 100.0));
    assert!(doc.mark_in_view(r, plan, 20.0));
    assert_eq!(callouts(&doc), [0, 1]);
    assert_eq!(on(&doc), ["A-102"]);
    limit(&mut doc, Some(20.0));
    assert_eq!(callouts(&doc), [0, 0]);
    assert!(on(&doc).is_empty());
    // One that is no scale isn't kept.
    let mut mark = doc.annotation(section).unwrap().clone();
    mark.set_mut().unwrap().coarsest = Some(f64::NAN);
    assert!(doc.set_annotation(section, mark).is_err());
    limit(&mut doc, None);
    assert_eq!(on(&doc), ["A-101", "A-102"]);
}

#[test]
fn a_mark_reads_the_placement_it_names() {
    let (mut doc, [plan, detail], [section, elevation], [a, b]) = marked_plan();
    let mut history = History::default();
    let reads = |doc: &Document, mark, way: usize| {
        let (view, port) = doc.annotation(mark).unwrap().links()[way];
        doc.view_reference_at(view.unwrap(), port).unwrap()
    };
    let said = |n: &str, s: &str| (n.to_owned(), s.to_owned());
    assert_eq!(reads(&doc, section, 0), said("2", "A-102"));
    // The second of the two is named by the section, by the elevation's second way and by the
    // detail's own callout, and by a note.
    doc.begin();
    let port = doc.tie_viewport(b, 2).unwrap();
    for (mark, way) in [(section, 0), (elevation, 1)] {
        let mut x = doc.annotation(mark).unwrap().clone();
        *x.links_mut().remove(way).1 = Some(port);
        doc.set_annotation(mark, x).unwrap();
    }
    let mut v = doc.view(detail).unwrap().clone();
    let d = v.detail.as_mut().unwrap();
    (d.bubble, d.set.port, d.set.note) = (Some(8.0), Some(port), " SIM".into());
    doc.set_view(detail, v);
    let mut note = SheetAnnotation::note("{view_number}", DVec2::new(20.0, 20.0));
    if let SheetAnnotation::Note { reads, .. } = &mut note {
        let port = Some(port);
        *reads = Some(crate::ViewRef { view: detail, port });
    }
    let note = doc.add_sheet_annotation(a, note).unwrap();
    history.push(doc.commit("Name"));
    let bubble = |doc: &Document, s| {
        let on = doc.detail_callouts(doc.sheet(s).unwrap(), &placed_at(doc, s, 0));
        let b = on[0].bubble.clone().unwrap();
        assert_eq!((b.leader, b.note.as_str()), (8.0, "SIM"));
        (b.number, b.sheet)
    };
    let all = |doc: &Document| {
        [
            reads(doc, section, 0),
            reads(doc, elevation, 1),
            bubble(doc, a),
            bubble(doc, b),
        ]
    };
    assert_eq!(all(&doc), [(); 4].map(|_| said("3", "A-102")));
    // Only that one is said to be referenced.
    let on = |doc: &Document, k: usize| {
        let mut s = doc.sheet(b).unwrap().clone();
        s.viewports[k].title = true;
        s.viewports[k].caption.references = true;
        doc.placed_views(&s).remove(k).referenced_on
    };
    assert_eq!(on(&doc, 2), ["A-101", "A-102"]);
    assert!(on(&doc, 1).is_empty());
    // Sheets put in another order take it along.
    doc.begin();
    doc.move_sheet(b, 0);
    let tx = doc.commit("Move sheet");
    assert_eq!(reads(&doc, section, 0), said("3", "A-102"));
    history.push(tx);
    assert!(history.undo(&mut doc));
    // The placement gone, each reads the first again, and names none; undone, it does.
    let before = doc.clone();
    doc.begin();
    let mut s = doc.sheet(b).unwrap().clone();
    s.viewports.truncate(2);
    doc.set_sheet(b, s);
    history.push(doc.commit("Remove"));
    assert_eq!(all(&doc), [(); 4].map(|_| said("2", "A-102")));
    let named = |doc: &Document| {
        let Some(SheetAnnotation::Note { reads, .. }) = doc.sheet_annotation(a, note) else {
            panic!("the note")
        };
        let marks = [section, elevation].map(|m| doc.annotation(m).unwrap().links());
        let marks = marks.iter().flatten().any(|(_, port)| port.is_some());
        let d = doc.view(detail).unwrap().detail.clone().unwrap();
        (marks, d.set.port.is_some(), reads.map(|r| r.port.is_some()))
    };
    assert_eq!(named(&doc), (false, false, Some(false)));
    assert!(history.undo(&mut doc));
    assert_eq!(doc, before);
    assert_eq!(named(&doc), (true, true, Some(true)));
    // Showing another view, it isn't a placement of this one.
    doc.begin();
    let mut s = doc.sheet(b).unwrap().clone();
    s.viewports[2].view = plan;
    doc.set_sheet(b, s);
    doc.commit("Swap");
    assert_eq!(named(&doc), (false, false, Some(false)));
    // The view gone, so is all that named it.
    doc.remove_view(detail);
    assert_eq!(doc.annotation(section).unwrap().links(), [(None, None)]);
    assert!(matches!(
        doc.sheet_annotation(a, note),
        Some(SheetAnnotation::Note { reads: None, .. })
    ));
}

/// In a drawing of an older Drift, whose viewports have no ids, naming a placement gives only
/// that one an id, and it stays the only one with it when the sheets are put in another order.
#[test]
fn a_placement_named_in_an_older_drawing_is_the_only_one() {
    let (mut doc, [plan, detail], [section, _], [a, b]) = marked_plan();
    let mut old = [a, b].map(|s| doc.sheet(s).unwrap().clone());
    old[1].viewports.truncate(2);
    old[0].viewports.push(old[1].viewports[1].clone());
    for (id, mut s) in [a, b].into_iter().zip(old) {
        for p in &mut s.viewports {
            (p.id, p.number) = (None, None);
            (p.title, p.caption.references) = (true, true);
        }
        doc.insert_sheet(id, s);
    }
    let port = doc.tie_viewport(a, 1).unwrap();
    let mut mark = doc.annotation(section).unwrap().clone();
    mark.set_mut().unwrap().port = Some(port);
    doc.set_annotation(section, mark).unwrap();
    assert_eq!(doc.sheet(b).unwrap().viewports[1].id, None);
    let reads = |doc: &Document| {
        let (view, port) = doc.annotation(section).unwrap().links()[0];
        doc.view_reference_at(view.unwrap(), port).unwrap().1
    };
    assert_eq!(reads(&doc), "A-101");
    // Named by the section, the other isn't referenced by it, though it has no id (the
    // elevation, which names none, still is by all).
    let elevation = doc.annotations().last().unwrap().0;
    doc.remove_annotation(elevation);
    let mut v = doc.view(detail).unwrap().clone();
    v.detail.as_mut().unwrap().parent = None;
    doc.set_view(detail, v);
    let on = |doc: &Document, s| placed_at(doc, s, 1).referenced_on;
    assert_eq!(on(&doc, a), ["A-101", "A-102"]);
    assert!(on(&doc, b).is_empty());
    doc.begin();
    doc.move_sheet(a, 1);
    doc.commit("Move sheet");
    assert_eq!(reads(&doc), "A-101");
    let ids: Vec<_> = doc.sheets().flat_map(|(_, s)| &s.viewports).collect();
    let named = ids.iter().filter(|p| p.id == Some(port));
    assert_eq!(named.count(), 1);
    assert_eq!(doc.placements(plan).count(), 2);
}

#[test]
fn a_view_hides_a_mark_and_views_made_later_still_show_it() {
    use crate::{AnnotationRef, View, ViewThing};
    let (mut doc, [plan, _], [section, _], _) = marked_plan();
    let mut history = History::default();
    let r = AnnotationRef::Annotation(section);
    doc.begin();
    doc.hide_thing(plan, ViewThing::Mark(r), true);
    history.push(doc.commit("Hide in view"));
    assert!(!doc.in_view(r, plan) && doc.shown(r).sheets);
    let mut view = doc.view(plan).unwrap().clone();
    view.hidden_things.clear();
    let later = doc.add_view(View {
        name: "Later".into(),
        ..view
    });
    assert!(doc.in_view(r, later));
    // Deleted, it is still named, so that undoing the delete leaves it hidden.
    doc.begin();
    doc.remove_annotation(section);
    history.push(doc.commit("Delete"));
    assert!(!doc.thing_exists(ViewThing::Mark(r)));
    assert!(history.undo(&mut doc));
    assert!(doc.thing_exists(ViewThing::Mark(r)) && !doc.in_view(r, plan));
    assert!(history.undo(&mut doc));
    assert!(doc.in_view(r, plan));
}

#[test]
fn what_a_hidden_line_leaves_out_is_its_own_points_alone() {
    use crate::ViewThing;
    let mut doc = Document::new();
    let layer = doc.add_layer(crate::Layer::new("Walls"));
    let p = [0.0, 100.0, 200.0, 300.0].map(|x| doc.add_point(DVec2::new(x, 0.0)));
    let free = doc.add_point(DVec2::new(0.0, 50.0));
    let l = [0, 1, 2].map(|k| doc.add_line(p[k], p[k + 1]).unwrap());
    doc.set_entity_layer(l[2], layer).unwrap();
    let text = doc.add_text(crate::SketchText::new("A", DVec2::ZERO, 3.0));
    let hidden = [layer].into();
    let out = |things: &[ViewThing]| doc.left_out_of(&hidden, &things.iter().copied().collect());
    // The first line: the end it shares with the second stays.
    let one = out(&[ViewThing::Curve(l[0])]);
    assert!(one.entity(&doc, l[0]) && one.entity(&doc, p[0]) && !one.entity(&doc, p[1]));
    // (Its layer is another matter: what is on that is asked by its own.)
    assert!(one.entity(&doc, l[2]) && !one.hides(l[2]) && !one.hides(p[3]));
    // The second: the end it shares with the first stays, and with one that is off goes.
    let two = out(&[ViewThing::Curve(l[1])]);
    assert!(!two.hides(p[1]) && two.hides(p[2]));
    // A text hidden takes no point with it, and none with no line on it.
    let words = out(&[ViewThing::Text(text)]);
    assert!(words.text(text) && !words.hides(free) && !words.hides(p[3]));
    assert!(words.all(&doc, &[l[2]]) && !words.all(&doc, &[]) && !words.all(&doc, &[free]));
}

/// What an array was as another kind is journaled like the rest, and is no part of the content.
#[test]
fn an_arrays_kinds_undo_redo_and_roll_back() {
    use crate::{Array, ArrayKind, ArrayKinds, ArrayLayout, ArrayWas};
    let mut doc = Document::new();
    let (a, b) = (
        doc.add_point(DVec2::ZERO),
        doc.add_point(DVec2::new(1.0, 0.0)),
    );
    let line = doc.add_line(a, b).unwrap();
    let ring = |count: f64| ArrayLayout::Circular {
        center: [5.0.into(), 0.0.into()],
        count: count.into(),
        angle: 360.0.into(),
    };
    let id = doc
        .add_array(Array {
            source: vec![line],
            blocks: Vec::new(),
            layout: ring(4.0),
            base: Default::default(),
            ties: Default::default(),
            skip: Default::default(),
            made: Default::default(),
        })
        .unwrap();
    let kinds = |count: f64| {
        let was = ArrayWas {
            layout: ring(count),
            ties: Default::default(),
            dims: Vec::new(),
            source_box: [DVec2::ZERO, DVec2::new(1.0, 0.0)],
        };
        ArrayKinds([(ArrayKind::Circular, was)].into())
    };
    let mut history = History::default();
    let set = |doc: &mut Document, history: &mut History, count: f64| {
        doc.begin();
        doc.set_array_kinds(id, kinds(count));
        history.push(doc.commit("Array"));
    };
    let bare = doc.clone();
    set(&mut doc, &mut history, 3.0);
    set(&mut doc, &mut history, 5.0);
    assert!(doc == bare, "not part of the content");
    doc.begin();
    doc.set_array_kinds(id, kinds(7.0));
    doc.rollback();
    assert_eq!(doc.array_kinds(id), Some(&kinds(5.0)));
    assert!(history.undo(&mut doc));
    assert_eq!(doc.array_kinds(id), Some(&kinds(3.0)));
    assert!(history.redo(&mut doc));
    history.squash_last(2, "Array");
    assert!(history.undo(&mut doc));
    assert_eq!(doc.array_kinds(id), None);
    assert!(history.redo(&mut doc));
    // It goes with the array, and comes back with it.
    doc.begin();
    doc.remove_array(id);
    history.push(doc.commit("Detach"));
    assert_eq!(doc.array_kinds(id), None);
    assert!(history.undo(&mut doc));
    assert_eq!(doc.array_kinds(id), Some(&kinds(5.0)));
}

#[cfg(test)]
mod sweeps {
    use super::*;
    use crate::blocks::{AS_DRAWN, ValueSet};
    use crate::{Block, LineKind, Offset, Side, Sweep, SweepPart};

    fn block() -> Block {
        let set = |name: &str| ValueSet {
            name: name.into(),
            ..Default::default()
        };
        Block {
            name: "Casing".into(),
            sets: [(1, set("Narrow")), (2, set("Wide"))].into(),
            ..Default::default()
        }
    }

    /// Two construction lines with a sweep along them that made one line of its own.
    fn drawing() -> (Document, crate::SweepId, [EntityId; 3]) {
        let mut doc = Document::new();
        let p = [(0.0, 0.0), (0.0, 9.0), (9.0, 9.0), (1.0, 1.0), (2.0, 2.0)]
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let path = [(0, 1), (1, 2)].map(|(a, b)| doc.add_line(p[a], p[b]).unwrap());
        for c in path {
            doc.set_style(c, LineKind::Construction);
        }
        let made = doc.add_line(p[3], p[4]).unwrap();
        let profile = doc.add_block(block());
        let mut s = Sweep::new(path.to_vec(), Side::Left, profile);
        s.set = 2;
        let part = SweepPart::Cap { last: false };
        s.made.curves.insert(part, made);
        let id = doc.add_sweep(s).unwrap();
        (doc, id, [path[0], path[1], made])
    }

    #[test]
    fn one_needs_a_path_a_block_and_a_type_it_has() {
        let (mut doc, id, [a, ..]) = drawing();
        let s = doc.sweep(id).unwrap().clone();
        let refused = |doc: &mut Document, s: Sweep| doc.add_sweep(s).is_err();
        assert!(refused(
            &mut doc,
            Sweep {
                source: vec![],
                ..s.clone()
            }
        ));
        assert!(refused(
            &mut doc,
            Sweep {
                profile: crate::BlockId(99),
                ..s.clone()
            }
        ));
        assert!(refused(
            &mut doc,
            Sweep {
                set: 7,
                ..s.clone()
            }
        ));
        assert!(refused(
            &mut doc,
            Sweep {
                reveal: f64::NAN.into(),
                ..s.clone()
            }
        ));
        assert!(doc.holds_id(&id.to_string()) && !doc.holds_id("S999"));
        assert!(doc.has_made() && doc.contains(a));
    }

    #[test]
    fn its_line_is_its_own_and_not_the_solvers() {
        let (doc, id, [path, _, made]) = drawing();
        let owners = doc.wall_owners();
        assert_eq!(owners.sweep(made), Some(id));
        assert!(owners.generated(made) && !owners.generated(path));
        assert!(doc.generated_entities().contains(&made));
    }

    #[test]
    fn a_block_deleted_leaves_its_sweeps_lines_plain() {
        let (mut doc, id, [.., made]) = drawing();
        let was = doc.clone();
        doc.begin();
        doc.remove_block(doc.sweep(id).unwrap().profile);
        let mut history = History::default();
        history.push(doc.commit("Delete block"));
        assert!(!doc.has_sweeps() && doc.contains(made));
        history.undo(&mut doc);
        assert!(doc == was);
    }

    #[test]
    fn a_type_that_goes_leaves_it_as_drawn_and_never_as_another() {
        let (mut doc, id, _) = drawing();
        let profile = doc.sweep(id).unwrap().profile;
        assert_eq!(doc.sets_swept(profile), [2].into());
        let mut b = block();
        b.sets.remove(&2);
        doc.set_block(profile, b);
        assert_eq!(doc.sweep(id).unwrap().set, AS_DRAWN);
        // (The next type made takes the number.)
        doc.set_block(profile, block());
        assert_eq!(doc.sweep(id).unwrap().set, AS_DRAWN);
    }

    #[test]
    fn it_goes_with_its_path_and_with_its_lines() {
        let (mut doc, id, [a, b, made]) = drawing();
        doc.delete([a]);
        assert!(doc.sweep(id).is_some(), "part of its path is left");
        doc.delete([b]);
        assert!(!doc.has_sweeps() && !doc.contains(made));

        // Its lines deleted: a path that was there stays, one drawn for it goes, but for
        // what something else follows.
        let (mut doc, _, [a, b, made]) = drawing();
        doc.delete([made]);
        assert!(!doc.has_sweeps() && doc.contains(a) && doc.contains(b));
        let (mut doc, id, [a, b, made]) = drawing();
        let s = doc.sweep(id).unwrap().clone();
        doc.set_sweep(
            id,
            Sweep {
                own_path: true,
                ..s
            },
        )
        .unwrap();
        doc.add_offset(Offset::new(vec![b], Side::Left, 1.0))
            .unwrap();
        doc.delete([made]);
        assert!(!doc.has_sweeps() && !doc.contains(a) && doc.contains(b));
    }

    #[test]
    fn a_variable_renamed_is_renamed_in_its_reveal() {
        let (mut doc, id, _) = drawing();
        let v = doc
            .add_variable(crate::Variable {
                name: "gap".into(),
                expr: "5".into(),
                kind: crate::Kind::Length,
            })
            .unwrap();
        let mut s = doc.sweep(id).unwrap().clone();
        s.reveal.expr = Some("gap * 2".into());
        doc.set_sweep(id, s).unwrap();
        assert_eq!(doc.users_of_variable(v), [format!("sweep {id}")]);
        doc.rename_variable(v, "set_back").unwrap();
        let expr = doc.sweep(id).unwrap().reveal.expr.clone();
        assert_eq!(expr.as_deref(), Some("set_back * 2"));
    }
}
