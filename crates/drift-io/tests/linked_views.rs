//! Linked views in files: a view and its links read back as they were, ids of sources that are
//! gone are never given to something else, and a file only a hand edit could make is refused.

use drift_core::{DVec2, Document, Link, LinkSource, LinkedView, ViewPlace, ViewRange};
use drift_io::{LoadError, Metadata, load, load_with_notes, save};

fn drawing() -> (Document, drift_core::EntityId) {
    let mut doc = Document::new();
    let p = doc.add_point(DVec2::new(0.1, 0.7));
    let q = doc.add_point(DVec2::new(300.3, 0.7));
    doc.add_line(p, q).unwrap();
    let view = LinkedView {
        from: ViewPlace::new(DVec2::new(0.1, 0.2), DVec2::new(3.0, 1.0)).unwrap(),
        to: ViewPlace::new(DVec2::new(0.0, -900.0), DVec2::new(1.0, -0.3)).unwrap(),
        reach: [-20.0, 310.1],
        mark: None,
        range: ViewRange {
            near: -5.0,
            depth: 400.0,
            crop: [-10.0, 310.0],
        },
        auto: false,
    };
    let z = doc.add_linked_view(view).unwrap();
    // (Last, so that nothing after it has a higher id once its guide is made.)
    doc.add_link(Link::new(z, LinkSource::Point(p))).unwrap();
    drift_geom::links::regenerate(&mut doc);
    let lone = doc.add_point(DVec2::new(50.0, 50.0));
    (doc, lone)
}

fn text(doc: &Document) -> String {
    save(doc, &Metadata::default())
}

#[test]
fn a_linked_view_reads_back_to_the_bit() {
    let (doc, _) = drawing();
    let file = text(&doc);
    let (again, _, notes) = load_with_notes(&file).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(again, doc);
    assert_eq!(text(&again), file);
    assert_eq!(again.constants(), doc.constants());
    assert_eq!(
        drift_geom::links::regenerate(&mut again.clone()),
        Default::default(),
        "its guides are in place"
    );
}

#[test]
fn a_drawing_without_links_writes_none() {
    let mut doc = Document::new();
    doc.add_point(DVec2::ZERO);
    let file = text(&doc);
    assert!(!file.contains("linked_views") && !file.contains("\"links\""));
}

/// The source had the drawing's highest id when it was deleted: opened again, the next thing
/// drawn must not get it, or the guide would follow that.
#[test]
fn a_deleted_sources_id_is_never_given_again() {
    let (mut doc, lone) = drawing();
    let (id, link) = doc.links().next().map(|(id, l)| (id, *l)).unwrap();
    let source = LinkSource::Point(lone);
    doc.set_link(id, Link { source, ..link }).unwrap();
    doc.delete([lone]);
    let (mut again, _) = load(&text(&doc)).unwrap();
    assert_eq!(again.link(id).unwrap().source, source);
    assert!(again.add_point(DVec2::ZERO) > lone);
    let report = drift_geom::links::regenerate(&mut again);
    assert_eq!(report.broken.len(), 1);
    assert_eq!(report.moved, 0);
}

/// A guide whose line is missing from the file is made again.
#[test]
fn a_missing_guide_is_made_again() {
    let (doc, _) = drawing();
    let (id, link) = doc.links().next().map(|(id, l)| (id, *l)).unwrap();
    let line = link.made.unwrap().line;
    let file: String = text(&doc)
        .lines()
        .filter(|l| !l.contains(&format!("\"id\":\"{line}\"")))
        .map(|l| format!("{l}\n"))
        .collect();
    let (mut again, _) = load(&file).unwrap();
    assert_eq!(again.link(id).unwrap().made, None);
    assert_eq!(drift_geom::links::regenerate(&mut again).created, 1);
    assert!(again.link(id).unwrap().made.is_some());
}

/// A guide's line is the guide, whatever points the record says it has.
#[test]
fn a_guide_with_other_points_in_its_record_opens() {
    let (doc, lone) = drawing();
    let made = doc.links().next().unwrap().1.made.unwrap();
    let guide = |a| format!("[\"{}\",\"{a}\",\"{}\"]", made.line, made.b);
    let file = text(&doc);
    for other in [lone, made.b, made.line, drift_core::EntityId(999)] {
        let odd = file.replacen(&guide(made.a), &guide(other), 1);
        assert_ne!(odd, file);
        let (again, _) = load(&odd).unwrap();
        let got = again.links().next().unwrap().1.made.unwrap();
        let ends = std::collections::BTreeSet::from([got.a, got.b]);
        assert_eq!((got.line, ends), (made.line, [made.a, made.b].into()));
    }
}

#[test]
fn what_only_a_hand_edit_makes_is_refused() {
    let (doc, lone) = drawing();
    let file = text(&doc);
    let made = doc.links().next().unwrap().1.made.unwrap();
    let guide = format!("[\"{}\",\"{}\",\"{}\"]", made.line, made.a, made.b);
    let swaps = [
        ("\"depth\":400.0", "\"depth\":0.0".to_owned()),
        ("\"depth\":400.0", "\"depth\":-1e308".to_owned()),
        ("\"reach\":[-20.0,310.1]", "\"reach\":[1.0,1.0]".to_owned()),
        ("\"at\":[0.0,-900.0]", "\"at\":[0.0,-900.0,1.0]".to_owned()),
        ("\"near\":-5.0", "\"near\":-5.0,\"mark\":\"n7\"".to_owned()),
        ("\"source\":\"point:e1\"", "\"source\":\"e1\"".to_owned()),
        (
            "\"source\":\"point:e1\"",
            "\"source\":\"point:é\"".to_owned(),
        ),
        // A point for a guide's line, and a guide for a source.
        (
            guide.as_str(),
            guide.replacen(&made.line.to_string(), &lone.to_string(), 1),
        ),
        (
            "\"source\":\"point:e1\"",
            format!("\"source\":\"point:{}\"", made.a),
        ),
    ];
    for (from, to) in swaps {
        assert_eq!(file.matches(from).count(), 1, "{from}\n{file}");
        let bad = file.replacen(from, &to, 1);
        assert!(load(&bad).is_err(), "{to}");
    }
    // A link in no view, and the same link or view twice.
    let line = |has: &str| file.lines().find(|l| l.contains(has)).unwrap();
    let link = line("\"source\":");
    let bad = file.replacen(link, &link.replace("\"view\":\"z1\"", "\"view\":\"z9\""), 1);
    assert_ne!(bad, file);
    assert!(load(&bad).is_err());
    for twice in [link, line("\"reach\":")] {
        let bad = file.replacen(
            twice,
            &format!("{},\n{twice}", twice.trim_end_matches(',')),
            1,
        );
        assert!(
            matches!(load(&bad), Err(LoadError::DuplicateId(_))),
            "{:?}",
            load(&bad)
        );
    }
}
