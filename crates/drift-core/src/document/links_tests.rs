//! Linked views' records in the document: undo, and what deletes, merges and marks do to them.

use super::*;
use crate::links::{GuideMade, Link, LinkSource, ViewPlace, ViewRange};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn view() -> LinkedView {
    LinkedView {
        from: ViewPlace::new(v(0.0, 0.0), DVec2::X).unwrap(),
        to: ViewPlace::new(v(0.0, -100.0), DVec2::X).unwrap(),
        reach: [0.0, 50.0],
        mark: None,
        range: ViewRange {
            near: 0.0,
            depth: 100.0,
            crop: [-10.0, 90.0],
        },
        auto: true,
    }
}

fn guide(doc: &mut Document, x: f64) -> GuideMade {
    let (a, b) = (doc.add_point(v(x, -100.0)), doc.add_point(v(x, -50.0)));
    let line = doc.add_line(a, b).unwrap();
    GuideMade { line, a, b }
}

/// A view with a link from a point at (5, 5), and its guide.
fn linked() -> (Document, LinkedViewId, LinkId, EntityId, GuideMade) {
    let mut doc = Document::new();
    let p = doc.add_point(v(5.0, 5.0));
    let z = doc.add_linked_view(view()).unwrap();
    let made = guide(&mut doc, 5.0);
    let y = doc
        .add_link(Link {
            made: Some(made),
            ..Link::new(z, LinkSource::Point(p))
        })
        .unwrap();
    (doc, z, y, p, made)
}

fn step(doc: &mut Document, history: &mut History, f: impl FnOnce(&mut Document)) -> usize {
    doc.begin();
    f(doc);
    let tx = doc.commit("Step");
    let changes = tx.changes().len();
    history.push(tx);
    changes
}

#[test]
fn a_range_change_is_an_undo_step_of_its_own() {
    let (mut doc, z, ..) = linked();
    let was = doc.clone();
    let mut history = History::default();
    let range = ViewRange {
        depth: 250.0,
        ..view().range
    };
    let changes = step(&mut doc, &mut history, |doc| {
        let v = *doc.linked_view(z).unwrap();
        doc.set_linked_view(z, LinkedView { range, ..v }).unwrap();
    });
    assert_eq!(changes, 1);
    assert_eq!(doc.linked_view(z).unwrap().range, range);
    history.undo(&mut doc);
    assert_eq!(doc, was);
    history.redo(&mut doc);
    assert_eq!(doc.linked_view(z).unwrap().range, range);
    // The same again is no change.
    assert_eq!(
        step(&mut doc, &mut history, |doc| {
            let v = *doc.linked_view(z).unwrap();
            doc.set_linked_view(z, v).unwrap();
        }),
        0
    );
}

/// The guides are constants as long as their links are there, through undo, redo and
/// rollback, with nothing to call.
#[test]
fn guides_are_constants_while_their_links_are_there() {
    let (mut doc, _, y, p, made) = linked();
    let held: BTreeSet<EntityId> = [made.line, made.a, made.b].into();
    let all = doc.iter().map(|(id, _)| id).collect();
    assert_eq!(doc.constants(), held);
    assert_eq!(doc.constants_in(&all), held);
    assert!(doc.is_constant(made.a) && !doc.is_constant(p));
    assert_eq!(doc.link_of_guide(made.line), Some(y));
    assert_eq!(doc.merge_points(made.a, p), Err(DocumentError::Constant));

    let mut history = History::default();
    let make_up = doc.make_up();
    step(&mut doc, &mut history, |doc| doc.delete([made.line]));
    assert_eq!(doc.link(y), None, "a deleted guide takes its link");
    assert!(doc.constants().is_empty() && !doc.is_constant(made.a));
    assert_ne!(doc.make_up(), make_up, "caches of the constants are stale");
    history.undo(&mut doc);
    assert_eq!(doc.constants(), held);
    history.redo(&mut doc);
    assert!(doc.constants().is_empty());
    history.undo(&mut doc);

    doc.begin();
    doc.remove_link(y);
    assert!(doc.constants().is_empty());
    assert!(doc.contains(made.line), "the line stays");
    doc.rollback();
    assert_eq!(doc.constants(), held);
}

/// Two links that swapped guides in one step have their own again after undo and redo,
/// whichever is put back first.
#[test]
fn swapped_guides_undo() {
    let (mut doc, z, y, p, made) = linked();
    let other = guide(&mut doc, 9.0);
    let y2 = doc
        .add_link(Link {
            made: Some(other),
            ..Link::new(z, LinkSource::Point(p))
        })
        .unwrap();
    let mut history = History::default();
    step(&mut doc, &mut history, |doc| {
        let (a, b) = (*doc.link(y).unwrap(), *doc.link(y2).unwrap());
        doc.set_link(y, Link { made: None, ..a }).unwrap();
        doc.set_link(y2, Link { made: a.made, ..b }).unwrap();
        doc.set_link(y, Link { made: b.made, ..a }).unwrap();
    });
    let owners = |doc: &Document| [made, other].map(|g| doc.link_of_guide(g.line));
    assert_eq!(owners(&doc), [Some(y2), Some(y)]);
    history.undo(&mut doc);
    assert_eq!(owners(&doc), [Some(y), Some(y2)]);
    history.redo(&mut doc);
    assert_eq!(owners(&doc), [Some(y2), Some(y)]);
}

#[test]
fn a_deleted_source_leaves_its_link_and_a_merged_one_becomes_the_point_kept() {
    let (mut doc, _, y, p, _) = linked();
    let kept = doc.add_point(v(5.0, 5.0));
    doc.merge_points(p, kept).unwrap();
    assert_eq!(doc.link(y).unwrap().source, LinkSource::Point(kept));
    doc.delete([kept]);
    assert_eq!(doc.link(y).unwrap().source, LinkSource::Point(kept));
}

#[test]
fn a_deleted_mark_leaves_its_view_unmarked() {
    let (mut doc, z, ..) = linked();
    let mark = doc
        .add_annotation(Annotation::Elevation {
            set: Default::default(),
            at: v(0.0, 0.0),
            angle: 90.0,
            more: Default::default(),
            label: String::new(),
            sheet: String::new(),
            view: None,
        })
        .unwrap();
    let marked = LinkedView {
        mark: Some(mark),
        ..view()
    };
    doc.set_linked_view(z, marked).unwrap();
    let mut history = History::default();
    step(&mut doc, &mut history, |doc| doc.remove_annotation(mark));
    assert_eq!(doc.linked_view(z), Some(&view()));
    history.undo(&mut doc);
    assert_eq!(doc.linked_view(z), Some(&marked));
}

#[test]
fn a_removed_view_takes_its_links_and_leaves_their_lines() {
    let (mut doc, z, y, _, made) = linked();
    doc.remove_linked_view(z);
    assert_eq!((doc.linked_view(z), doc.link(y)), (None, None));
    assert!(doc.contains(made.line) && !doc.is_constant(made.line));
}

#[test]
fn records_that_cant_be_are_refused() {
    let (mut doc, z, _, p, made) = linked();
    let nowhere = ViewPlace {
        at: v(0.0, 0.0),
        along: v(0.0, 0.0),
    };
    let mut flat = view();
    flat.range.depth = 0.0;
    let mut gone = view();
    gone.mark = Some(AnnotationId(9));
    let bad_views = [
        LinkedView {
            from: nowhere,
            ..view()
        },
        LinkedView {
            to: ViewPlace {
                at: v(f64::NAN, 0.0),
                ..view().to
            },
            ..view()
        },
        LinkedView {
            reach: [5.0, 5.0],
            ..view()
        },
        flat,
        gone,
    ];
    for bad in bad_views {
        assert!(doc.set_linked_view(z, bad).is_err(), "{bad:?}");
        assert!(doc.add_linked_view(bad).is_err(), "{bad:?}");
    }
    let link = Link::new(z, LinkSource::Point(p));
    let with = |made| Link {
        made: Some(made),
        ..link
    };
    let bad_links = [
        Link::new(LinkedViewId(99), link.source),
        with(made),
        with(GuideMade { line: p, ..made }),
        with(GuideMade { a: p, ..made }),
    ];
    for bad in bad_links {
        assert!(doc.add_link(bad).is_err(), "{bad:?}");
    }
    assert_eq!(doc.links().count(), 1);
}

/// A guide's line given another end, or turned round, takes its record along; made something
/// other than a line, it is a guide no more.
#[test]
fn a_guides_record_goes_with_its_line() {
    let (mut doc, _, y, _, made) = linked();
    let twin = doc.add_point(v(5.0, -100.0));
    let mut history = History::default();
    step(&mut doc, &mut history, |doc| {
        let kind = EntityKind::Line { a: made.b, b: twin };
        doc.set_entity_kind(made.line, kind).unwrap();
    });
    let now = GuideMade { a: twin, ..made };
    assert_eq!(doc.link(y).unwrap().made, Some(now));
    assert!(doc.is_constant(twin) && !doc.is_constant(made.a));
    history.undo(&mut doc);
    assert_eq!(doc.link(y).unwrap().made, Some(made));

    let centre = doc.add_point(v(4.0, -75.0));
    let arc = EntityKind::Arc {
        center: centre,
        start: made.a,
        end: made.b,
    };
    doc.set_entity_kind_exact(made.line, arc).unwrap();
    assert_eq!(doc.link(y), None);
}

/// Nothing makes a link follow a guide, its own or another's.
#[test]
fn a_guide_is_never_a_source() {
    let (mut doc, z, y, p, made) = linked();
    let was = doc.clone();
    assert_eq!(doc.merge_points(p, made.a), Err(DocumentError::Constant));
    assert_eq!(doc.join_points(made.a, p), Err(DocumentError::Constant));
    assert!(doc == was);
    let on_guide = Link::new(z, LinkSource::Point(made.a));
    assert!(doc.add_link(on_guide).is_err());
    let own = Link {
        made: Some(made),
        ..on_guide
    };
    assert!(doc.set_link(y, own).is_err());
}
