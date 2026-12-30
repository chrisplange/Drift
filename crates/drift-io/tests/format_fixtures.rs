//! Every `.drift` format version Drift has written still opens, keeps what it held, and saves
//! as the current version. See `docs/file-format.md` for the policy these tests guard.
//!
//! `tests/fixtures/vNN.drift` is one small drawing as Drift wrote it at format NN, and
//! `vNN.M.drift` the same drawing after the M-th addition made at NN (additions don't bump the
//! version from 42 on). The newest is made by [`write_current_fixture`]; those up to v41 were
//! written by the Drift builds of their day (each loaded the next newer fixture, with that
//! version's additions taken out, and saved it).

use std::path::PathBuf;

use drift_core::{
    Annotation, Constraint, DVec2, Document, DrawingRules, EntityId, Fill, FillKind, Hatch, Kind,
    Layer, LineWeight, Rgb, Variable, Variant,
};
use drift_io::{FORMAT_VERSION, Metadata, READER_VERSION, load_with_notes, save};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// A fixture: the version and addition its name gives (`v42.1.drift` is `(42, 1)`), its
/// name and its text.
struct Fixture {
    version: u32,
    addition: u32,
    name: String,
    text: String,
}

/// `vNN.drift` or `vNN.M.drift`, as `(NN, M)`.
fn parse_name(name: &str) -> Option<(u32, u32)> {
    let stem = name.strip_prefix('v')?.strip_suffix(".drift")?;
    match stem.split_once('.') {
        Some((v, m)) => Some((v.parse().ok()?, m.parse().ok().filter(|m| *m > 0)?)),
        None => Some((stem.parse().ok()?, 0)),
    }
}

/// Every fixture, oldest first.
fn fixtures() -> Vec<Fixture> {
    let mut out: Vec<Fixture> = std::fs::read_dir(fixtures_dir())
        .expect("tests/fixtures exists")
        .filter_map(|e| {
            let path = e.ok()?.path();
            let name = path.file_name()?.to_str()?.to_owned();
            let (version, addition) = parse_name(&name)?;
            let text = std::fs::read_to_string(&path).expect("fixture reads");
            Some(Fixture {
                version,
                addition,
                name,
                text,
            })
        })
        .collect();
    out.sort_by_key(|f| (f.version, f.addition));
    out
}

/// The fixture this build's writer must reproduce.
fn newest() -> Option<Fixture> {
    fixtures().pop()
}

#[test]
fn the_current_format_version_has_a_fixture() {
    let path = fixtures_dir().join(format!("v{FORMAT_VERSION}.drift"));
    assert!(
        path.exists(),
        "FORMAT_VERSION is {FORMAT_VERSION} but there is no {}.\n\
         Every format bump (a breaking change, which also raises READER_VERSION) needs a\n\
         fixture and a migration test (docs/file-format.md): extend `fixture_drawing` in this\n\
         file with what the new version changes, then run\n\
         `cargo test -p drift-io --test format_fixtures write_current_fixture -- --ignored`\n\
         and commit the new file. Leave the older fixtures as they are.",
        path.display()
    );
}

#[test]
fn the_reader_version_has_a_fixture() {
    // A breaking change raises `reader`; the drawing as written after it must be kept.
    let newest = newest().expect("there are fixtures");
    let value: serde_json::Value = serde_json::from_str(&newest.text).expect("fixture is JSON");
    assert_eq!(
        value["reader"], READER_VERSION,
        "READER_VERSION is {READER_VERSION} but the newest fixture, {}, says {}: a breaking \
         change bumps FORMAT_VERSION and READER_VERSION together and writes a fixture",
        newest.name, value["reader"]
    );
}

#[test]
fn every_fixture_says_the_version_its_name_does() {
    for f in fixtures() {
        let name = &f.name;
        let value: serde_json::Value = serde_json::from_str(&f.text).expect("fixture is JSON");
        assert_eq!(value["format"], "drift", "{name}");
        assert_eq!(value["version"], f.version, "{name}");
        assert!(
            f.version <= FORMAT_VERSION,
            "{name} is newer than this build"
        );
        // Files carry `reader` from 42 on, never above their version.
        match value["reader"].as_u64() {
            Some(reader) => {
                assert!(f.version >= 42, "{name} has a reader before 42");
                assert!(
                    reader <= u64::from(f.version),
                    "{name}'s reader is above its version"
                );
            }
            None => assert!(f.version < 42, "{name} has no reader"),
        }
    }
}

/// What every fixture holds, whatever its version (counts from [`fixture_drawing`]).
const ENTITIES: usize = 24;
const CONSTRAINTS: usize = 8;
const FILLS: usize = 2;
const LAYERS: usize = 3;
const VARIABLES: usize = 2;
const ANNOTATIONS: usize = 2;
const TEXTS: usize = 1;
const GROUPS: usize = 1;
const BLOCKS: usize = 1;
const INSTANCES: usize = 2;
const SHEETS: usize = 1;
const VIEWS: usize = 1;
const UNDERLAYS: usize = 1;
/// The photo the fixture's underlay keeps as a file (54.26): two pixels, red and blue.
const FIXTURE_JPEG: &[u8] = include_bytes!("fixtures/tiny.jpg");
const MEASUREMENTS: usize = 1;

#[test]
fn every_fixture_opens_keeps_its_contents_and_saves_as_current() {
    let all = fixtures();
    let newest_key = all
        .last()
        .filter(|f| f.version == FORMAT_VERSION)
        .map(|f| (f.version, f.addition));
    assert!(
        all.len() >= 4,
        "expected fixtures for several versions, found {}",
        all.len()
    );
    for Fixture {
        version,
        addition,
        name,
        text,
    } in all
    {
        let at = |what: &str| format!("{name}: {what}");
        let (doc, meta, notes) =
            load_with_notes(&text).unwrap_or_else(|e| panic!("v{version} doesn't open: {e}"));
        assert!(notes.is_empty(), "{}", at(&format!("notes {notes:?}")));
        assert_eq!(meta.title.as_deref(), Some("Fixture"), "{}", at("title"));
        // This build knows everything a fixture holds: nothing is carried through.
        assert!(!meta.carried.any(), "{}", at("unknown data"));

        // (What walls make and are drawn along is counted apart.)
        let walls = doc.wall_owners();
        let plain = doc
            .iter()
            .filter(|(id, _)| walls.get(*id).is_none())
            .count();
        // (From 44 a room corner is also kept as a fillet keeps one; from 44.1 the offsets'
        // sources, a rectangle and a circle, are plain too: 4 lines, 4 corners, a circle and
        // its centre.)
        let kept_corner = usize::from(version >= 44);
        let has_offsets = (version, addition) >= (44, 1);
        let offset_sources = if has_offsets { 10 } else { 0 };
        // (From 46 a collar round the column, its wall dimensioned.)
        let collar = usize::from(version >= 46);
        // (From 54 a linked view: five guides and a line drawn on one, with their ends.)
        let linked = usize::from(version >= 54);
        // (From 54.5 an array's source: a line, a circle and their three points.)
        let has_arrays = (version, addition) >= (54, 5);
        let array_sources = if has_arrays { 5 } else { 0 };
        // (From 54.17 what angles about a point are on: four points and a line. No arms.)
        let hinges = if (version, addition) >= (54, 17) {
            5
        } else {
            0
        };
        // (From 54.31 the path of a sweep: a jamb and an arc, with their four points.)
        let has_sweeps = (version, addition) >= (54, 31);
        let swept = if has_sweeps { 6 } else { 0 };
        assert_eq!(
            plain,
            ENTITIES
                + kept_corner
                + offset_sources
                + collar
                + 18 * linked
                + array_sources
                + hinges
                + swept,
            "{}",
            at("entities")
        );
        // (From 43 the door's hinge is held by its x and its y apart; from 44 the kept
        // corner, the rug's centre midway across the room and equal long sides.)
        let fixes = if version >= 43 { 2 } else { 0 };
        let sides = if version >= 44 { 3 } else { 0 };
        // (From 49 two dimensions on a chair.)
        // (From 50 two more: to its box's middle and its insertion point.)
        let on_chair = match version {
            ..49 => 0,
            49 => 2,
            _ => 4,
        };
        // (From 51.1 a dimension across the door's jambs, which holds its width: #777.)
        let door_width = usize::from((version, addition) >= (51, 1));
        // (From 54.17 two angles about a point.)
        let angles = if (version, addition) >= (54, 17) {
            2
        } else {
            0
        };
        assert_eq!(
            doc.constraint_count(),
            CONSTRAINTS + fixes + sides + collar + on_chair + door_width + linked + angles,
            "{}",
            at("constraints")
        );
        let side_relations = doc
            .constraints()
            .filter(|(_, c)| {
                matches!(
                    c,
                    Constraint::Corner { .. }
                        | Constraint::MidpointOf { .. }
                        | Constraint::EqualDistance { .. }
                )
            })
            .count();
        assert_eq!(
            side_relations,
            sides,
            "{}",
            at("corner, midpoint_of, equal_distance")
        );
        let split_fixes = doc
            .constraints()
            .filter(|(_, c)| matches!(c, Constraint::FixX { .. } | Constraint::FixY { .. }))
            .count();
        assert_eq!(split_fixes, fixes, "{}", at("fix_x and fix_y"));
        assert_eq!(doc.layers().count(), LAYERS, "{}", at("layers"));
        assert_eq!(doc.variables().count(), VARIABLES, "{}", at("variables"));
        let plain_fills = doc.fills().filter(|(id, _)| !walls.fills.contains_key(id));
        assert_eq!(plain_fills.count(), FILLS, "{}", at("fills"));
        // (54) The plan's looks and switches; before, and in the others, every view is plain.
        for (k, (_, v)) in doc.views().enumerate() {
            let set = version >= 54 && k == 0;
            let looks: Vec<_> = v.layer_looks.values().copied().collect();
            let want = if set {
                vec![fixture_layer_look()]
            } else {
                vec![]
            };
            assert_eq!(looks, want, "{}", at("a view's layer looks"));
            assert_eq!(
                (v.fills, v.texts, v.opening_marks),
                (true, !set, set),
                "{}",
                at("a view's switches")
            );
        }
        // (54) The detail's own crop and scale on the sheet; before, none has any.
        let framings: Vec<_> = doc
            .sheets()
            .flat_map(|(_, s)| s.viewports.iter().filter_map(|p| p.framing))
            .collect();
        let want = if version >= 54 {
            vec![fixture_framing()]
        } else {
            vec![]
        };
        assert_eq!(framings, want, "{}", at("a placement's own crop"));
        // (54.12) And it is turned on its side.
        let turns = doc.sheets().flat_map(|(_, s)| &s.viewports);
        let turns: Vec<_> = turns
            .filter(|p| p.turn != drift_core::QuarterTurn::None)
            .map(|p| (p.turn, p.framing.is_some()))
            .collect();
        let want = if (version, addition) >= (54, 12) {
            vec![(drift_core::QuarterTurn::Left, true)]
        } else {
            vec![]
        };
        assert_eq!(turns, want, "{}", at("a turned view"));
        // (54) On the first sheet the plan is locked, and grouped with a note; before, nothing.
        for (k, (_, s)) in doc.sheets().enumerate() {
            let set = version >= 54 && k == 0;
            let group = s.groups.first().map_or(0, |g| g.len());
            let seen = (s.locked.len(), s.groups.len(), group);
            let want = if set { (1, 1, 2) } else { (0, 0, 0) };
            assert_eq!(seen, want, "{}", at("what is locked and grouped"));
            let plan = s.view_item(0).filter(|_| set);
            assert_eq!(s.locked.first().copied(), plan, "{}", at("what is locked"));
        }
        // (54) The detail's plot style on the sheet; before, every view prints as its sheet.
        let styles: Vec<_> = doc
            .sheets()
            .flat_map(|(_, s)| s.viewports.iter().map(|p| (p.colours, p.halftone, p.clear)))
            .filter(|p| *p != (None, false, false))
            .collect();
        let greyscale = Some(drift_core::SheetColours::Greyscale);
        let want = if version >= 54 {
            vec![(greyscale, true, true)]
        } else {
            vec![]
        };
        assert_eq!(styles, want, "{}", at("a placement's plot style"));
        // (54) Its first sheet left out of exports, and its files' names; before, neither.
        let out: Vec<bool> = doc.sheets().map(|(_, s)| !s.exported).collect();
        let left = version >= 54;
        assert_eq!(
            out.iter().filter(|o| **o).count(),
            usize::from(left),
            "{}",
            at("exports")
        );
        assert_eq!(
            out.first().copied().unwrap_or(false),
            left,
            "{}",
            at("exports")
        );
        let names = if left { "{number}_{rev}" } else { "" };
        assert_eq!(doc.project().file_names, names, "{}", at("files' names"));
        // (54.6) What a view hides and has look its own way, thing by thing.
        let things = doc
            .views()
            .next()
            .map(|(_, v)| (&v.hidden_things, &v.thing_looks));
        if (version, addition) >= (54, 6) {
            let (hidden, looks) = fixture_things(&doc);
            assert_eq!(things, Some((&hidden, &looks)), "{}", at("a view's things"));
        } else {
            assert!(things.is_none_or(|(h, l)| h.is_empty() && l.is_empty()));
        }
        // (54.9) A note set every way there is, in the model and on the sheet, and a style.
        let model = doc.annotations().filter_map(|(_, a)| match a {
            Annotation::Note { style, text, .. } if text == RICH => Some(style.clone()),
            _ => None,
        });
        let on_sheet = doc.sheets().flat_map(|(_, s)| s.annotations.values());
        let on_sheet = on_sheet.filter_map(|a| match a {
            drift_core::SheetAnnotation::Note { style, text, .. } if text == RICH => {
                Some(style.clone())
            }
            _ => None,
        });
        let rich: Vec<_> = model.chain(on_sheet).collect();
        let want = if (version, addition) >= (54, 9) {
            vec![fixture_rich(); 2]
        } else {
            vec![]
        };
        assert_eq!(rich, want, "{}", at("a note set every way"));
        // (54.8) How the drawing's dimensions are drawn, and text over one's line.
        let style = doc.draft_style();
        let graphics = drift_core::StyleOverride {
            text_at: Some(style.text_at),
            line_weight: Some(style.line_weight),
            extensions: Some(style.extensions),
            extension_length: Some(style.extension_length),
            text_mask: Some(style.text_mask),
            ..Default::default()
        };
        let over = |c: &drift_core::DimNote| c.above == "CLEAR OPENING";
        let over = doc
            .constraints()
            .filter_map(|(id, _)| doc.dim_note(id))
            .filter(|n| over(n))
            .count();
        if (version, addition) >= (54, 8) {
            assert_eq!(graphics, fixture_drafting(), "{}", at("dimensions' lines"));
            assert_eq!(over, 1, "{}", at("text over a dimension's line"));
        } else if version >= 1 {
            let plain = drift_core::DraftStyle::default();
            assert_eq!(style.line_weight, plain.line_weight);
            assert!(style.text_at != drift_core::DimTextAt::Below && over == 0);
        }
        // (54.7) Rooms.
        let rooms: Vec<_> = doc.rooms().map(|(_, r)| r.clone()).collect();
        let want = if (version, addition) >= (54, 7) {
            fixture_rooms().to_vec()
        } else {
            vec![]
        };
        assert_eq!(rooms, want, "{}", at("rooms"));
        // (54.11) What legends say.
        let want = if (version, addition) >= (54, 11) {
            fixture_legend_words()
        } else {
            vec![]
        };
        assert_eq!(doc.all_legend_words(), want, "{}", at("legend words"));
        // (54.25) Where views of a 3D model came from.
        let models: Vec<_> = doc.models().map(|(_, m)| m.clone()).collect();
        if (version, addition) >= (54, 25) {
            let mut want = fixture_model(&doc);
            // (54.28) Where its file was.
            if (version, addition) < (54, 28) {
                want.relative = String::new();
            }
            // (54.30) The camera it is of.
            if (version, addition) < (54, 30) {
                (want.camera, want.in_place) = Default::default();
            }
            assert_eq!(models, [want], "{}", at("a model's views"));
        } else {
            assert_eq!(models, [], "{}", at("no models"));
        }
        // (54.23) The layers a block was made of.
        let made_of: Vec<_> = doc.blocks().flat_map(|(_, b)| b.layers.clone()).collect();
        if (version, addition) >= (54, 23) {
            assert_eq!(made_of, fixture_block_layers(), "{}", at("block layers"));
            let bench = doc.block_named("Bench").and_then(|id| doc.block(id));
            let bench = bench.expect("the bench");
            assert!(
                bench.has_layers() && !bench.text_shown(0),
                "{}",
                at("hidden")
            );
        } else {
            assert_eq!(made_of, [], "{}", at("no block layers"));
        }
        // (54.29) The drawing's categories, and what its blocks are and how high.
        let categories: Vec<_> = (doc.categories())
            .map(|(_, c)| (c.name.clone(), c.height))
            .collect();
        let of = |name: &str| {
            let block = doc.block_named(name).and_then(|id| doc.block(id));
            let block = block.expect("the block");
            let category = block.category.and_then(|c| doc.category(c));
            (category.map(|c| c.name.clone()), block.height)
        };
        let wide = doc.block_named("Table").and_then(|id| doc.block(id));
        let wide = wide.and_then(|b| b.sets.get(&1)).and_then(|s| s.height);
        if (version, addition) >= (54, 29) {
            let high = drift_core::Height::to;
            let want = [
                ("Furniture".to_owned(), Some(high(750.0))),
                ("Symbols".to_owned(), None),
            ];
            assert_eq!(categories, want, "{}", at("categories"));
            assert_eq!(
                of("Table"),
                (Some("Furniture".into()), None),
                "{}",
                at("table")
            );
            let shelf = drift_core::Height::between(1400.0, 2100.0);
            let bench = (Some("Symbols".into()), Some(shelf));
            assert_eq!(of("Bench"), bench, "{}", at("bench"));
            assert_eq!(wide, Some(high(900.0)), "{}", at("a type's height"));
        } else {
            assert_eq!(categories, [], "{}", at("no categories"));
            let plain = |b: &drift_core::Block| {
                b.category.is_none()
                    && b.height.is_none()
                    && b.sets.values().all(|s| s.height.is_none())
            };
            assert!(doc.blocks().all(|(_, b)| plain(b)), "{}", at("blocks"));
            assert_eq!(wide, None, "{}", at("no type's height"));
        }
        // (54.20) A block's text.
        let in_blocks: Vec<_> = doc.blocks().flat_map(|(_, b)| b.texts.clone()).collect();
        if (version, addition) >= (54, 20) {
            assert_eq!(in_blocks, [fixture_block_text()], "{}", at("block text"));
        } else {
            assert_eq!(in_blocks, [], "{}", at("no block text"));
        }
        // (54.19) A block that follows a file.
        let follows: Vec<_> = doc.blocks().filter_map(|(_, b)| b.link.clone()).collect();
        if (version, addition) >= (54, 19) {
            assert_eq!(follows, [fixture_link()], "{}", at("the linked block"));
        } else {
            assert_eq!(follows, [], "{}", at("no linked blocks"));
        }
        // (54.13) A title block master the first sheet follows, with its guides.
        let masters: Vec<_> = doc.sheet_masters().values().cloned().collect();
        let first = doc.sheets().next();
        let follows = first.and_then(|(_, s)| s.master);
        if (version, addition) >= (54, 13) {
            let (_, sheet) = first.unwrap();
            assert_eq!(masters, [fixture_master(sheet)], "{}", at("the master"));
            let id = *doc.sheet_masters().keys().next().unwrap();
            assert_eq!(follows, Some(id), "{}", at("the sheet on it"));
        } else {
            assert_eq!((masters.len(), follows), (0, None), "{}", at("no masters"));
        }
        // (54.17) Angles about a point.
        let want: &[f64] = if (version, addition) >= (54, 17) {
            &[270.0, 90.0, 0.0]
        } else {
            &[]
        };
        assert_eq!(point_angles(&doc), want, "{}", at("angles about a point"));
        // (54.22) What the drawing is drawn by: architectural practice; before, ISO.
        let want = if (version, addition) >= (54, 22) {
            drift_core::Standard::Architectural
        } else {
            drift_core::Standard::Iso
        };
        if version >= 1 {
            assert_eq!(doc.draft_style().standard, want, "{}", at("the standard"));
            // (54.27) Brackets on driven dimensions: before, as what it is drawn by has them.
            let want =
                (version, addition) >= (54, 27) || want != drift_core::Standard::Architectural;
            assert_eq!(doc.draft_style().brackets, want, "{}", at("brackets"));
        }
        // (54.10) Keynotes, and a note that writes the first.
        let keynotes: Vec<_> = doc.keynotes().map(|(_, k)| k.clone()).collect();
        let on_sheets = doc.sheets().flat_map(|(_, s)| s.annotations.values());
        let writing: Vec<_> = on_sheets
            .filter(|a| a.writes_keynote().is_some())
            .cloned()
            .collect();
        if (version, addition) >= (54, 10) {
            assert_eq!(keynotes, fixture_keynotes(), "{}", at("keynotes"));
            let first = doc.keynotes().next().unwrap().0;
            assert_eq!(
                writing,
                [fixture_keynote_note(first)],
                "{}",
                at("a keynote")
            );
        } else {
            assert!(
                keynotes.is_empty() && writing.is_empty(),
                "{}",
                at("keynotes")
            );
        }
        // (54.4) A note that reads a view, and a detail's callout that is a bubble.
        let noted = || doc.sheets().flat_map(|(_, s)| s.annotations.values());
        let read: Vec<_> = noted().filter_map(view_read).collect();
        let detail = doc
            .views()
            .find_map(|(id, v)| Some((id, v.detail.as_ref()?)));
        if (version, addition) >= (54, 4) {
            let (id, detail) = detail.unwrap();
            assert_eq!(
                read,
                [drift_core::ViewRef {
                    view: id,
                    port: None
                }]
            );
            let (bubble, set) = fixture_callout(&doc, id);
            assert_eq!((detail.bubble, &detail.set), (Some(bubble), &set));
            assert!(doc.loose_ports() == Default::default(), "{}", at("ports"));
        } else {
            assert!(read.is_empty(), "{}", at("notes that read a view"));
            let plain = |d: &drift_core::Detail| d.bubble.is_none() && d.set == Default::default();
            assert!(detail.is_none_or(|(_, d)| plain(d)), "{}", at("callout"));
        }
        // (54.3) A view template, and the view that follows it.
        let plan = doc.views().next();
        if (version, addition) >= (54, 3) {
            let (_, plan) = plan.unwrap();
            let template = plan.template.and_then(|t| doc.view_template(t));
            let want = fixture_view_template(plan);
            assert_eq!(template, Some(&want), "{}", at("the view template"));
        } else {
            assert!(doc.view_templates().is_empty(), "{}", at("view templates"));
            assert!(plan.is_none_or(|(_, v)| v.template.is_none()));
        }
        // (54.2) Fields of its own, and a sheet's group and value of one.
        let own = (version, addition) >= (54, 2);
        let fields = if own { fixture_fields() } else { vec![] };
        assert_eq!(doc.project().custom, fields, "{}", at("its own fields"));
        if let Some((_, first)) = doc.sheets().next() {
            let phase = first.custom.get("Phase").map(String::as_str);
            let group = first.set_group.as_str();
            let want = if own {
                ("Plans", Some("3"))
            } else {
                ("", None)
            };
            assert_eq!((group, phase), want, "{}", at("the sheet's group"));
        }
        // (54) The plan's title, set up; before, every title is as it always was.
        let captions: Vec<_> = doc
            .sheets()
            .flat_map(|(_, s)| s.viewports.iter().map(|p| p.caption.clone()))
            .collect();
        for (k, caption) in captions.into_iter().enumerate() {
            let want = if version >= 54 && k == 0 {
                fixture_caption()
            } else {
                Default::default()
            };
            assert_eq!(caption, want, "{}", at("a view's title"));
        }
        // (54) Named styles, and a dimension that follows one.
        let named: Vec<_> = doc
            .named_styles()
            .iter()
            .map(|(i, s)| (*i, s.clone()))
            .collect();
        if version >= 54 {
            let styles: Vec<_> = named.iter().map(|(_, s)| s.clone()).collect();
            // (54.8: and one with all there is of a dimension's graphics.)
            let mut want = fixture_named_styles().to_vec();
            want.extend(((version, addition) >= (54, 8)).then(fixture_graphics));
            want.extend(((version, addition) >= (54, 9)).then(fixture_note_style));
            assert_eq!(styles, want, "{}", at("named styles"));
            let look = first_sheet_dimension(&doc).1.look();
            assert_eq!(look.named, Some(named[0].0), "{}", at("a followed style"));
            assert_eq!(
                look.text_height,
                Some(2.5),
                "{}",
                at("a setting of its own")
            );
            let places = (look.decimals, look.round);
            assert_eq!(places, (Some(1), Some(0.5)), "{}", at("its own places"));
        } else {
            assert!(named.is_empty(), "{}", at("named styles"));
        }
        // (53) Marks in the model.
        // (And the last of all from 54.9 a note.)
        let after = linked + usize::from((version, addition) >= (54, 9));
        let marks: Vec<Annotation> = doc
            .annotations()
            // (The last from 54 is the linked view's mark.)
            .take(doc.annotations().count() - after)
            .skip(ANNOTATIONS)
            .map(|(_, a)| a.clone())
            .collect();
        if version >= 53 {
            let mut want = fixture_marks(&doc);
            if (version, addition) >= (54, 4) {
                say_more(&doc, &mut want);
            }
            assert_eq!(marks, want, "{}", at("marks"));
        }
        assert_eq!(
            doc.annotations().count() - marks.len(),
            ANNOTATIONS + after,
            "{}",
            at("annotations")
        );
        assert_eq!(doc.texts().count(), TEXTS, "{}", at("texts"));
        assert_eq!(doc.groups().count(), GROUPS, "{}", at("groups"));
        // (From 48 a parametric table, and a copy of it showing a width of its own.)
        let parametric = usize::from(version >= 48);
        // (From 49.2 a counter with a stool tucked under its top.)
        let tucked = usize::from((version, addition) >= (49, 2));
        // (From 54.19 a bench that follows a file.)
        let following = usize::from((version, addition) >= (54, 19));
        assert_eq!(
            doc.blocks().count(),
            BLOCKS + parametric + tucked + following + usize::from(has_sweeps),
            "{}",
            at("blocks")
        );
        let along = if (version, addition) >= (54, 21) {
            2
        } else {
            0
        };
        let array_copies = if has_arrays { 3 + along } else { 0 };
        assert_eq!(
            doc.instances().count(),
            INSTANCES + array_copies + parametric,
            "{}",
            at("instances")
        );
        // 49.2: a block curve drawn under the block's fills, and a paper fill over it.
        let under = doc
            .blocks()
            .flat_map(|(_, b)| &b.items)
            .filter(|i| i.under)
            .count();
        assert_eq!(under, tucked, "{}", at("curves under fills"));
        let paper = doc
            .blocks()
            .flat_map(|(_, b)| &b.fills)
            .filter(|f| f.kind == FillKind::Paper)
            .count();
        // 49.4: a block fill under the curves under its other fills (the stool's seat).
        let seat = usize::from((version, addition) >= (49, 4));
        assert_eq!(paper, tucked + seat, "{}", at("paper fill"));
        let under_fills = doc
            .blocks()
            .flat_map(|(_, b)| &b.fills)
            .filter(|f| f.under)
            .count();
        assert_eq!(under_fills, seat, "{}", at("fills under"));
        // 48: a block's sketch and sets, and a copy's set (#607).
        let table = doc.blocks().find(|(_, b)| b.is_parametric());
        assert_eq!(table.is_some(), version >= 48, "{}", at("parametric block"));
        if let Some((id, table)) = table {
            let sketch = table.sketch.as_ref().unwrap();
            assert_eq!(sketch.constraint_count(), 7, "{}", at("sketch relations"));
            let width = sketch
                .variable_named("Width")
                .expect("the sketch's variable");
            assert_eq!(sketch.variable(width).unwrap().expr, "600 mm");
            assert!(
                sketch.expressions().any(|(_, e)| e == "Width"),
                "{}",
                at("sketch formula")
            );
            let (set, wide) = table.sets.iter().next().expect("a set of values");
            assert_eq!(wide.name, "Wide", "{}", at("set name"));
            assert!(wide.is_type(), "{}", at("type"));
            // A copy's own values, as changes to that type, and why they can't be drawn.
            let (own_id, own) = table
                .sets
                .iter()
                .find(|(_, s)| !s.is_type())
                .expect("a copy's own values");
            assert_eq!(own.base, Some(*set), "{}", at("own values' type"));
            assert_eq!(table.type_of(*own_id), Some(*set));
            assert_eq!(
                own.failed.as_deref(),
                Some("the sketch can't take these values")
            );
            assert_eq!(table.types().len(), 2, "{}", at("types"));
            // (50.2) What its width may be: 300 to 1800, in steps of 30.
            let limits = table.limits.get(&width).copied().unwrap_or_default();
            let want = if (version, addition) >= (50, 2) {
                drift_core::ValueLimits {
                    min: Some(300.0),
                    max: Some(1800.0),
                    step: Some(30.0),
                }
            } else {
                drift_core::ValueLimits::default()
            };
            assert_eq!(limits, want, "{}", at("value limits"));
            // (52) A yes/no value shows its far edge and, unticked, its top's fill: Narrow
            // has it unticked, so its far edge is hidden and its fill isn't.
            let sketch = table.sketch.as_ref().expect("a sketch");
            let edge = sketch.variable_named("Edge");
            assert_eq!(edge.is_some(), version >= 52, "{}", at("a yes/no value"));
            if let Some(edge) = edge {
                assert_eq!(sketch.variable(edge).map(|v| v.kind), Some(Kind::YesNo));
                let shown: Vec<_> = sketch.shown_whens().map(|(_, s)| s).collect();
                assert_eq!(
                    shown,
                    [drift_core::ShownWhen {
                        variable: edge,
                        is: true
                    }],
                    "{}",
                    at("a curve's condition")
                );
                assert_eq!(table.fills[0].shown.map(|s| s.is), Some(false));
                assert!(table.fills[0].hidden && table.items.iter().all(|i| !i.hidden));
                let narrow = &table.sets[&table.type_named("Narrow").expect("Narrow")];
                assert_eq!(narrow.values[&edge], "0");
                let hidden: Vec<bool> = narrow.items.iter().map(|i| i.hidden).collect();
                assert_eq!(hidden, [false, false, true, false], "{}", at("hidden"));
                assert!(!narrow.fills[0].hidden, "{}", at("a fill shown"));
            }
            // (50.3) The depth's label off its line, without a leader.
            let depth = doc
                .constraints()
                .map(|(id, _)| id)
                .find(|id| doc.expression(*id) == Some("d"));
            if let Some(depth) = depth {
                let want = ((version, addition) >= (50, 3)).then_some(drift_core::LabelSpot {
                    at: DVec2::new(5.0, 12.0),
                    leader: false,
                });
                assert_eq!(doc.label_spot(depth), want, "{}", at("label off its line"));
            }
            assert_eq!(table.types()[0].1.name, "Narrow", "{}", at("types' order"));
            assert_eq!(wide.values.get(&width).map(String::as_str), Some("900 mm"));
            assert_eq!(wide.items.len(), table.items.len(), "{}", at("set curves"));
            assert_ne!(wide.items, table.items, "{}", at("set curves"));
            assert!(
                doc.instances().any(|(_, i)| i.block == id && i.set == *set),
                "{}",
                at("copy's set")
            );
        }
        // 49: dimensions on a block copy's geometry (#485).
        let on_copies: Vec<_> = doc
            .constraints()
            .filter(|(id, _)| doc.measures_block_copy(*id))
            .collect();
        assert_eq!(
            on_copies.len(),
            on_chair,
            "{}",
            at("dimensions on block copies")
        );
        for (id, c) in on_copies {
            assert!(doc.is_driven(id), "{}", at("a reference"));
            let Constraint::Distance { a, b, value } = *c else {
                panic!("{}", at("a distance"));
            };
            let now = doc.point(a).unwrap().distance(doc.point(b).unwrap());
            assert!((now - value).abs() < 1e-6, "{}", at("where the copy is"));
        }
        // 50: two of them on the chair's box and insertion point (#485).
        let spots: Vec<drift_core::BlockSpot> = doc
            .constraints()
            .flat_map(|(_, c)| c.entities())
            .filter_map(|e| doc.block_ref_of(e))
            .filter(|r| r.spot.of_copy())
            .map(|r| r.spot)
            .collect();
        let expect = if version >= 50 {
            vec![
                drift_core::BlockSpot::BoxCentre,
                drift_core::BlockSpot::Insert,
            ]
        } else {
            Vec::new()
        };
        assert_eq!(spots, expect, "{}", at("dimensions on a copy's box"));
        assert_eq!(
            doc.blocks().any(|(_, b)| !b.curve_ids.is_empty()),
            version >= 49,
            "{}",
            at("curve ids")
        );
        // (50.1) Section and elevation marks drawn as rings with captions; before, the
        // solid teardrop that replaced the old mark.
        let mark = if (version, addition) >= (50, 1) {
            drift_core::MarkStyle::Caption
        } else {
            drift_core::MarkStyle::Solid
        };
        assert_eq!(doc.draft_style().mark, mark, "{}", at("mark style"));
        // (50.5) The sheet drawn with a title block template (#445); before, the modern strip.
        let sheet = doc.sheets().next().unwrap().1;
        if (version, addition) >= (50, 5) {
            assert_eq!(
                sheet.template().map(|t| t.name.as_str()),
                Some("Fixture block"),
                "{}",
                at("title block template")
            );
            assert_eq!(sheet.template().unwrap().items.len(), 3);
        } else {
            assert!(sheet.template.is_none(), "{}", at("title block template"));
        }
        assert_eq!(doc.sheets().count(), SHEETS, "{}", at("sheets"));
        // (49.1) A boxed detail view called out from the plan, on the same sheet.
        let has_detail = (version, addition) >= (49, 1);
        assert_eq!(
            doc.views().count(),
            VIEWS + usize::from(has_detail),
            "{}",
            at("views")
        );
        let details: Vec<_> = doc
            .views()
            .filter_map(|(_, v)| Some((v, v.detail.as_ref()?)))
            .collect();
        assert_eq!(
            details.len(),
            usize::from(has_detail),
            "{}",
            at("detail views")
        );
        if let [(view, detail)] = details[..] {
            let plan = doc.views().find(|(_, v)| v.name == "Plan").unwrap().0;
            assert_eq!(detail.parent, Some(plan), "{}", at("detail's parent"));
            assert_eq!(
                (detail.label.as_str(), detail.shape, detail.angle),
                ("A", drift_core::DetailShape::Rectangle, 0.5),
                "{}",
                at("detail")
            );
            assert_eq!(view.size, DVec2::new(900.0, 600.0), "{}", at("detail size"));
            let sheet = doc.sheets().next().unwrap().1;
            let on_it = doc.placed_views(sheet);
            let placed_plan = on_it.into_iter().find(|v| v.id == plan).unwrap();
            assert_eq!(
                doc.detail_callouts(sheet, &placed_plan).len(),
                1,
                "{}",
                at("callout")
            );
        }
        // (From 45 the sheet has a dimension and a note of its own, and its viewport an id.)
        let own: usize = doc.sheets().map(|(_, s)| s.annotations.len()).sum();
        // (From 52 linework drawn on the paper too: a matchline, a circle and an arc.)
        let lines: Vec<_> = doc
            .sheets()
            .flat_map(|(_, s)| s.annotations.values())
            .filter_map(|a| match a {
                drift_core::SheetAnnotation::Line { shape, pen, ends } => Some((shape, pen, ends)),
                _ => None,
            })
            .collect();
        assert_eq!(
            lines.len(),
            if version >= 52 { 3 } else { 0 },
            "{}",
            at("lines on the sheet")
        );
        if let Some((shape, pen, ends)) = lines.first() {
            assert_eq!(
                **shape,
                drift_core::PaperShape::Polyline {
                    points: vec![
                        DVec2::new(40.0, 60.0),
                        DVec2::new(40.0, 250.0),
                        DVec2::new(60.0, 250.0)
                    ],
                    closed: false,
                },
                "{}",
                at("matchline")
            );
            assert_eq!(
                (pen.weight, pen.line_type, pen.color),
                (LineWeight(70), drift_core::LineType::Phantom, None),
                "{}",
                at("matchline's pen")
            );
            assert_eq!(
                **ends,
                [drift_core::LeaderEnd::None, drift_core::LeaderEnd::Arrow],
                "{}",
                at("matchline's heads")
            );
        }
        assert_eq!(
            own - lines.len(),
            match version {
                54.. => {
                    13 + usize::from((version, addition) >= (54, 1))
                        + usize::from((version, addition) >= (54, 4))
                        + 2 * usize::from((version, addition) >= (54, 7))
                        + usize::from((version, addition) >= (54, 9))
                        + 2 * usize::from((version, addition) >= (54, 10))
                        + usize::from((version, addition) >= (54, 11))
                }
                53 => 12,
                45.. => 2,
                _ => 0,
            },
            "{}",
            at("sheet annotations")
        );
        if version >= 53 {
            // (53) Heads, frames and leader settings.
            let own = || doc.sheets().flat_map(|(_, s)| s.annotations.values());
            // (54.1) A tag on the door.
            let tags: Vec<_> = own().filter(|a| a.hosts().next().is_some()).collect();
            if (version, addition) >= (54, 1) {
                let port = doc.sheets().next().unwrap().1.viewports[0].id.unwrap();
                // (54.7) And one on a room.
                let room = (version, addition) >= (54, 7);
                let want: Vec<_> = [fixture_tag(&doc, port)]
                    .into_iter()
                    .chain(room.then(|| fixture_room_tag(&doc, port)))
                    .collect();
                assert_eq!(tags, want.iter().collect::<Vec<_>>(), "{}", at("the tag"));
            } else {
                assert!(tags.is_empty(), "{}", at("tags"));
            }
            // A sheet index with a row typed after its own, on a sheet left out of it.
            let table = own().find_map(|a| match a {
                drift_core::SheetAnnotation::Table(t) => Some(t),
                _ => None,
            });
            assert_eq!(table, Some(&fixture_table()), "{}", at("the table"));
            // (54) And a schedule of the doors, one by one.
            let schedule = own().filter_map(|a| match a {
                drift_core::SheetAnnotation::Table(t) => Some(t),
                _ => None,
            });
            let schedule: Vec<_> = schedule.skip(1).cloned().collect();
            // (54.7: and one of the rooms' areas.)
            let mut want = if version >= 54 {
                vec![fixture_schedule()]
            } else {
                vec![]
            };
            want.extend(((version, addition) >= (54, 7)).then(fixture_areas));
            want.extend(((version, addition) >= (54, 10)).then(fixture_keynote_list));
            want.extend(((version, addition) >= (54, 11)).then(fixture_legend));
            assert_eq!(schedule, want, "{}", at("the schedule"));
            let listed: Vec<bool> = doc.sheets().map(|(_, s)| s.listed).collect();
            assert!(!listed[0], "{}", at("listed"));
            // Revision clouds, one through the plan for the first revision, one on the paper.
            let clouds: Vec<_> = own()
                .filter(|a| matches!(a, drift_core::SheetAnnotation::Cloud(_)))
                .cloned()
                .collect();
            let port = doc.sheets().next().and_then(|(_, s)| s.viewports[0].id);
            let want = fixture_clouds(port, doc.issues()[0].0);
            assert_eq!(clouds, want, "{}", at("clouds"));
            // Symbols, one of each kind.
            let symbols: Vec<&str> = own()
                .filter(|a| matches!(a, drift_core::SheetAnnotation::Symbol { .. }))
                .map(drift_core::SheetAnnotation::type_name)
                .collect();
            assert_eq!(
                symbols,
                ["North arrow", "Scale bar", "Break line", "Sheet block"],
                "{}",
                at("symbols")
            );
            // Filled areas, the hatched one drawn over all the rest.
            let kinds: Vec<_> = own()
                .filter_map(|a| match a {
                    drift_core::SheetAnnotation::Region { fill, outline, .. } => {
                        Some((matches!(fill.kind, FillKind::Paper), outline.is_some()))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(kinds, [(true, false), (false, true)], "{}", at("regions"));
            let sheet = doc.sheets().next().unwrap().1;
            // (All there was before the tag of 54.1 and the note of 54.4, which came after.)
            let order = sheet.drawing_order().into_iter().rev();
            let mut order = order.filter_map(|id| sheet.annotations.get(&id));
            // (And before the areas of 54.7.)
            let areas = |a: &drift_core::SheetAnnotation| match a {
                drift_core::SheetAnnotation::Table(t) => {
                    use drift_core::TableSource::{Areas, Keynotes};
                    matches!(t.source, Areas | Keynotes)
                }
                _ => false,
            };
            let later = |a: &drift_core::SheetAnnotation| {
                let rich = matches!(a, drift_core::SheetAnnotation::Note { text, .. }
                    if text == RICH);
                let keynote = a.writes_keynote().is_some();
                let read = view_read(a).is_some() || keynote;
                a.hosts().next().is_some() || read || areas(a) || rich
            };
            let top = order.find(|a| !later(a));
            assert!(
                matches!(
                    top,
                    Some(drift_core::SheetAnnotation::Region {
                        outline: Some(_),
                        ..
                    })
                ),
                "{}",
                at("the order they are drawn in")
            );
            let heads = own().find_map(|a| match a {
                drift_core::SheetAnnotation::Dimension { look, .. } => {
                    Some((look.arrow, look.arrow_far))
                }
                _ => None,
            });
            use drift_core::{ArrowStyle, Attach, LeaderEnd, NoteFrame};
            assert_eq!(
                heads,
                Some((Some(ArrowStyle::Tick), Some(ArrowStyle::OpenDot))),
                "{}",
                at("a dimension's two heads")
            );
            let delta = own().find_map(|a| match a {
                drift_core::SheetAnnotation::Note { style, leaders, .. }
                    if style.frame == NoteFrame::Triangle =>
                {
                    leaders.first().map(|l| l.leader)
                }
                _ => None,
            });
            let delta = delta.unwrap_or_else(|| panic!("{}", at("the delta")));
            assert_eq!(
                (delta.end, delta.size, delta.attach),
                (LeaderEnd::Box, Some(4.0), Attach::Bottom),
                "{}",
                at("the delta's leader")
            );
            assert!(
                own().any(
                    |a| matches!(a, drift_core::SheetAnnotation::Line { ends, .. }
                    if *ends == [LeaderEnd::Dot, LeaderEnd::Triangle])
                ),
                "{}",
                at("the arc's heads")
            );
        }
        // (50.4) The sheet's dimension has its label off its line.
        let spot = doc
            .sheets()
            .flat_map(|(_, s)| s.annotations.values())
            .find_map(|a| match a {
                drift_core::SheetAnnotation::Dimension { spot, .. } => Some(*spot),
                _ => None,
            })
            .flatten();
        let want = ((version, addition) >= (50, 4)).then_some(drift_core::LabelSpot {
            at: DVec2::new(-6.0, -4.5),
            leader: true,
        });
        assert_eq!(spot, want, "{}", at("sheet dimension's label off its line"));
        let named = doc
            .sheets()
            .flat_map(|(_, s)| s.viewports.iter())
            .filter(|p| p.id.is_some())
            .count();
        // (53) The drawing's revisions, one on the sheet under a row of its own.
        let issues: Vec<_> = doc.issues().iter().map(|(_, i)| i.clone()).collect();
        let rows: Vec<_> = doc
            .sheets()
            .flat_map(|(_, s)| &s.revisions)
            .map(|r| (r.rev.as_str(), r.issue.is_some()))
            .collect();
        if version >= 53 {
            assert_eq!(issues, fixture_issues(), "{}", at("revisions"));
            assert_eq!(rows, [("0", false), ("A", true)], "{}", at("rows"));
        } else {
            assert!(issues.is_empty(), "{}", at("revisions"));
            assert!(rows.iter().all(|r| !r.1), "{}", at("rows"));
        }
        // (51.2) Every viewport has an id and keeps its number: the plan 1, and the detail
        // the 5 typed for it. Before, only a viewport an annotation is tied to has an id,
        // and both are numbered by their place.
        let numbered = (version, addition) >= (51, 2);
        let want = match (numbered, has_detail) {
            (true, _) => 2,
            (false, _) => usize::from(version >= 45),
        };
        assert_eq!(named, want, "{}", at("viewport ids"));
        let sheet = doc.sheets().next().unwrap().1;
        let kept: Vec<Option<&str>> = sheet
            .viewports
            .iter()
            .map(|p| p.number.as_deref())
            .collect();
        let (want, shown): (&[Option<&str>], &[&str]) = match (numbered, has_detail) {
            (true, _) => (&[Some("1"), Some("5")], &["1", "5"]),
            (false, true) => (&[None, None], &["1", "2"]),
            (false, false) => (&[None], &["1"]),
        };
        assert_eq!(kept, want, "{}", at("view numbers kept"));
        assert_eq!(sheet.view_numbers(), shown, "{}", at("view numbers"));
        assert_eq!(doc.underlays().count(), UNDERLAYS, "{}", at("underlays"));
        assert_eq!(
            doc.measurements().count(),
            MEASUREMENTS + usize::from((version, addition) >= (54, 17)),
            "{}",
            at("measurements")
        );
        assert_eq!(doc.fonts().embedded.len(), 1, "{}", at("embedded font"));
        assert_eq!(
            doc.fonts().drawing.as_deref(),
            Some("Fixture Sans"),
            "{}",
            at("font")
        );
        let project = if version >= 30 { "Fixture project" } else { "" };
        assert_eq!(doc.project().name, project, "{}", at("project"));

        // Expressions drive the dimensions.
        let exprs = doc
            .constraints()
            .filter(|(id, _)| doc.expression(*id).is_some())
            .count();
        // (From 54.17 one on an angle about a point.)
        let want = 2 + usize::from((version, addition) >= (54, 17));
        assert_eq!(exprs, want, "{}", at("dimension expressions"));
        // The hatch kept its pattern and the solid its colour.
        assert!(
            doc.fills()
                .filter(|(id, _)| !walls.fills.contains_key(id))
                .any(|(_, f)| matches!(&f.kind, FillKind::Hatch(h) if h.pattern == "ANSI31")),
            "{}",
            at("hatch")
        );
        assert!(
            doc.fills()
                .any(|(_, f)| f.color == Some(Rgb([0xd0, 0xc0, 0xa0]))),
            "{}",
            at("solid fill colour")
        );
        let block = doc.blocks().next().unwrap().1;
        assert_eq!(block.items.len(), 4, "{}", at("block items"));
        assert_eq!(block.fills.len(), 1, "{}", at("block fills"));

        // What each version added.
        let paths = if version >= 38 { 2 } else { 0 };
        let plain_paths = doc
            .paths()
            .filter(|(id, _)| !walls.paths.contains_key(id) && !walls.centres.contains_key(id))
            .count();
        assert_eq!(plain_paths, paths, "{}", at("paths"));
        let fills_on_paths = doc
            .fills()
            .filter(|(id, f)| f.path.is_some() && !walls.fills.contains_key(id))
            .count();
        assert_eq!(fills_on_paths, paths, "{}", at("fills on paths"));
        // (47) A lost fill's last shape: the column's, half of it with a hole.
        let last = doc.fills().find_map(|(_, f)| f.last.clone());
        assert_eq!(last.is_some(), version >= 47, "{}", at("last shape"));
        if let Some(last) = last {
            assert_eq!(
                (
                    last.outer.len(),
                    last.holes.len(),
                    last.curves.len(),
                    last.parts
                ),
                (2, 1, 1, 2),
                "{}",
                at("last shape")
            );
            assert!(
                matches!(last.outer[0], drift_core::OutlineEdge::Arc { radius, sweep, .. }
                    if radius == 150.0 && sweep == std::f64::consts::PI),
                "{}",
                at("last shape's arc")
            );
        }
        // (47.2) A text set in bold and italic (#502).
        let styled = (version, addition) >= (47, 2);
        let label = doc.texts().next().unwrap().1;
        assert_eq!(
            (label.bold, label.italic),
            (styled, styled),
            "{}",
            at("text's bold and italic")
        );
        // Walls (42.1): an L, a T, an X and a curve, with their faces and two pochés, and
        // regenerating them changes nothing.
        let has_walls = (version, addition) >= (42, 1);
        assert_eq!(
            doc.walls().count(),
            if has_walls { 4 } else { 0 },
            "{}",
            at("walls")
        );
        assert_eq!(
            doc.property_dims().count(),
            usize::from(has_walls)
                + usize::from(has_offsets)
                + 2 * usize::from((version, addition) >= (54, 15))
                + usize::from((version, addition) >= (54, 18)),
            "{}",
            at("property dimensions")
        );
        // (From 42.2 the door and the cased opening cut the L and the curve in two.)
        let has_openings = (version, addition) >= (42, 2);
        if has_walls {
            let poches = if has_openings { 4 } else { 2 };
            assert_eq!(walls.fills.len(), poches, "{}", at("pochés"));
            let mut regenerated = doc.clone();
            let report = drift_geom::walls::regenerate(&mut regenerated);
            assert!(
                !report.changed,
                "{}",
                at(&format!("walls regenerate: {report:?}"))
            );
        }
        // Openings (42.2): a door in the L, a cased opening in the curved wall, and a size
        // set picked for the drawing.
        assert_eq!(
            doc.openings().count(),
            if has_openings { 2 } else { 0 },
            "{}",
            at("openings")
        );
        // (54) Their marks; before, none has one.
        let marks: Vec<_> = doc.openings().map(|(_, o)| o.mark.as_deref()).collect();
        if version >= 54 {
            assert_eq!(marks, [Some("D01"), Some("O01")], "{}", at("marks"));
        } else {
            assert!(marks.iter().all(Option::is_none), "{}", at("marks"));
        }
        if has_openings {
            let door = doc.openings().next().unwrap().1;
            assert!(!door.made.is_empty(), "{}", at("the door's symbol"));
            let jambs = doc
                .walls()
                .flat_map(|(_, w)| w.made.curves.keys())
                .filter(|k| k.part == drift_core::Part::Jamb)
                .count();
            assert_eq!(jambs, 4, "{}", at("jambs"));
            // (From 47.1 the door's jamb depth is set; its face width is the default.)
            let jamb_depth = ((version, addition) >= (47, 1)).then_some(5.5 * 25.4);
            assert_eq!(door.jamb_depth, jamb_depth, "{}", at("jamb depth"));
            assert_eq!(door.jamb_width, None, "{}", at("jamb width"));
            // (54.24) How high the walls and the openings in them are; before, not said.
            let heights = fixture_heights();
            let of =
                |want: &drift_core::Amount| ((version, addition) >= (54, 24)).then(|| want.clone());
            assert_eq!(
                doc.wall_height(),
                of(&heights[0]).as_ref(),
                "{}",
                at("height")
            );
            let own: Vec<_> = doc.walls().map(|(_, w)| w.height.clone()).collect();
            let want = [None, of(&heights[1]), None, None];
            assert_eq!(own, want, "{}", at("walls' own heights"));
            let sills: Vec<_> = doc.openings().map(|(_, o)| o.sill.clone()).collect();
            assert_eq!(sills, [of(&heights[2]), None], "{}", at("sills"));
            // (51.1) A driving dimension between the door's two jambs: its width.
            let corners = door_jamb_corners(&doc);
            let held: Vec<_> = doc
                .constraints()
                .filter(|(_, c)| c.entities().all(|e| corners.contains(&e)))
                .collect();
            assert_eq!(
                held.len(),
                door_width,
                "{}",
                at("the door's width dimension")
            );
            for (id, c) in held {
                assert!(!doc.is_driven(id), "{}", at("driving"));
                assert_eq!(c.value(), Some(door.width), "{}", at("the door's width"));
            }
        }
        // Offsets (44.1): a rectangle offset outward with its distance shown, and a circle
        // offset inward; regenerating them changes nothing.
        assert_eq!(
            doc.offsets().count(),
            if has_offsets { 2 } else { 0 },
            "{}",
            at("offsets")
        );
        if has_offsets {
            let pieces: usize = doc.offsets().map(|(_, o)| o.made.curves.len()).sum();
            assert_eq!(pieces, 5, "{}", at("offset pieces"));
            assert!(
                doc.offsets().all(|(_, o)| !o.made.is_empty()),
                "{}",
                at("offsets made")
            );
            let mut regenerated = doc.clone();
            let report = drift_geom::offsets::regenerate(&mut regenerated);
            assert!(
                !report.changed,
                "{}",
                at(&format!("offsets regenerate: {report:?}"))
            );
        }
        // Sweeps (54.31): a casing of two types round a jamb and an arched head, of the wide one;
        // making it again changes nothing.
        assert_eq!(doc.sweeps().count(), usize::from(has_sweeps));
        if let Some((_, s)) = doc.sweeps().next() {
            let block = doc.block(s.profile).unwrap();
            assert_eq!(block.sets[&s.set].name, "Wide", "{}", at("a sweep's type"));
            let settings = (s.reveal.clone(), s.flip, s.caps, s.mitres, s.own_path);
            let reveal = drift_core::Amount {
                value: 5.0,
                expr: Some("10 / 2".into()),
            };
            let want = (reveal, true, [true, false], true, true);
            assert_eq!(settings, want, "{}", at("a sweep's settings"));
            // (Three lines along two curves, a mitre and a cap.)
            assert_eq!(s.lines.len(), 3, "{}", at("a sweep's lines"));
            assert_eq!(s.made.curves.len(), 8, "{}", at("what a sweep made"));
            let mut regenerated = doc.clone();
            let report = drift_geom::sweeps::regenerate(&mut regenerated);
            assert!(
                !report.changed && report.notices.is_empty(),
                "{}",
                at(&format!("sweeps regenerate: {report:?}"))
            );
        }
        // Arrays (54.5): a row of four places, one empty, and a ring of four; from 54.14 the
        // row has a second, a place of it empty. Making them again changes nothing.
        let made: Vec<usize> = doc
            .arrays()
            .map(|(_, a)| a.made.curves.len() + a.made.blocks.len())
            .collect();
        let want = match has_arrays {
            // (From 54.21 one along a line, two places of it.)
            true if (version, addition) >= (54, 21) => vec![10, 3, 2],
            true if (version, addition) >= (54, 14) => vec![10, 3],
            true => vec![4, 3],
            false => vec![],
        };
        assert_eq!(made, want, "{}", at("arrays"));
        // (From 54.15 its rows' dimensions.)
        let of_rows: Vec<_> = (doc.property_dims())
            .filter(|(_, d)| d.target.array().is_some())
            .map(|(_, d)| *d)
            .collect();
        let want = match doc.arrays().next() {
            Some((id, _)) if (version, addition) >= (54, 15) => {
                let mut dims = row_dimensions(id).to_vec();
                // (From 54.18 the ring's angle.)
                let ring = doc
                    .arrays()
                    .nth(1)
                    .filter(|_| (version, addition) >= (54, 18));
                dims.extend(ring.map(|(id, _)| ring_dimension(id)));
                dims
            }
            _ => vec![],
        };
        assert_eq!(of_rows, want, "{}", at("the rows' dimensions"));
        // (From 54.16 the ring goes round a point.)
        let tied = doc
            .arrays()
            .filter(|(_, a)| a.ties.center.is_some())
            .count();
        let want = usize::from((version, addition) >= (54, 16));
        assert_eq!(tied, want, "{}", at("the ring's center"));
        let again = drift_geom::arrays::regenerate(&mut doc.clone());
        assert_eq!(again, Default::default(), "{}", at("arrays made again"));
        if version >= 39 {
            let mut rules = fixture_rules();
            if !has_openings {
                rules.size_set = None;
            }
            assert_eq!(doc.rules(), rules, "{}", at("rules"));
            assert!(!meta.older_rules, "{}", at("older rules"));
        } else {
            assert_eq!(doc.rules(), DrawingRules::default(), "{}", at("rules"));
            assert!(meta.older_rules, "{}", at("older rules"));
        }
        // Figures (45.1): the room's four sides in one, the bench in another.
        let has_figures = (version, addition) >= (45, 1);
        let mut figures: std::collections::BTreeMap<drift_core::FigureId, usize> =
            Default::default();
        for (_, e) in doc.iter() {
            if let Some(f) = e.figure {
                *figures.entry(f).or_default() += 1;
            }
        }
        let expected: Vec<usize> = if has_figures { vec![4, 1] } else { vec![] };
        assert_eq!(
            figures.into_values().collect::<Vec<_>>(),
            expected,
            "{}",
            at("figures")
        );
        let stacked = doc.iter().filter(|(_, e)| e.order.is_some()).count();
        assert_eq!(stacked, usize::from(version >= 40), "{}", at("stack"));
        let underlay = doc.underlays().next().unwrap().1;
        assert_eq!(
            underlay.layer.is_some(),
            version >= 40,
            "{}",
            at("underlay layer")
        );
        // (54.26) A picture kept as the JPEG file it came as, and a crop (#755).
        let placed = (version, addition) >= (54, 26);
        let images = usize::from(version >= 33) + usize::from(placed);
        assert_eq!(underlay.images.len(), images, "{}", at("underlay pictures"));
        let files = underlay.images.iter().filter(|i| i.jpeg.is_some()).count();
        assert_eq!(files, usize::from(placed), "{}", at("underlay JPEG files"));
        assert_eq!(underlay.crop.is_some(), placed, "{}", at("underlay crop"));
        if placed {
            let jpeg = &underlay.images[1];
            assert_eq!((jpeg.width, jpeg.height), (2, 1), "{}", at("JPEG size"));
            assert_eq!(
                jpeg.jpeg.as_deref().map(Vec::as_slice),
                Some(FIXTURE_JPEG),
                "{}",
                at("JPEG file")
            );
        }
        let glyphs = usize::from((version, addition) >= (43, 1));
        assert_eq!(underlay.glyphs.len(), glyphs, "{}", at("underlay text"));
        let options = if version >= 41 { 2 } else { 1 };
        assert_eq!(doc.variants().count(), options, "{}", at("options"));
        let sketches = doc.variants().filter(|(_, v)| v.is_sketch()).count();
        assert_eq!(sketches, options - 1, "{}", at("whole-sketch options"));
        let shape_fills = block.fills.iter().filter(|f| f.path.is_some()).count();
        assert_eq!(
            shape_fills,
            usize::from(version >= 41),
            "{}",
            at("block shape fill")
        );

        // A linked view (54): a link to each kind of source, all with their guides, which
        // making them again leaves as they are.
        let links: Vec<_> = doc.links().map(|(_, l)| *l).collect();
        assert_eq!(links.len(), 5 * linked, "{}", at("links"));
        assert_eq!(doc.linked_views().count(), linked, "{}", at("linked views"));
        if linked > 0 {
            let (_, view) = doc.linked_views().next().unwrap();
            assert!(view.auto && view.mark.is_some(), "{}", at("the view"));
            assert_eq!(view.range.depth, 5000.0, "{}", at("its range"));
            let mut kinds: Vec<_> = links
                .iter()
                .map(|l| std::mem::discriminant(&l.source))
                .collect();
            kinds.dedup();
            assert_eq!(kinds.len(), 5, "{}", at("kinds of source"));
            assert!(links.iter().all(|l| l.made.is_some()), "{}", at("guides"));
            let mut again = doc.clone();
            let report = drift_geom::links::regenerate(&mut again);
            assert_eq!(report, Default::default(), "{}", at("guides again"));
        }

        // Saved, it is a current file that reads back the same.
        let saved = save(&doc, &meta);
        assert!(
            saved.contains(&format!("\"version\": {FORMAT_VERSION},")),
            "{}",
            at("saved version")
        );
        // (The newest fixture is saved just as it reads; an older one of the same version
        // gains what was added since, as `paper_label` in 44.2.)
        if Some((version, addition)) == newest_key {
            assert_eq!(saved, text.replace("\r\n", "\n"), "{}", at("saved as read"));
        }
        let (again, again_meta, _) = load_with_notes(&saved).unwrap();
        assert_eq!(again, doc, "{}", at("round trip"));
        assert_eq!(
            save(&again, &again_meta),
            saved,
            "{}",
            at("deterministic save")
        );
    }
}

/// How high the fixture's walls are, how high its second one is, and the door's sill (54.24).
fn fixture_heights() -> [drift_core::Amount; 3] {
    let linked = |value: f64, expr: &str| drift_core::Amount {
        value,
        expr: Some(expr.into()),
    };
    [
        linked(2700.0, "2400 + 300"),
        1100.0.into(),
        linked(37.5, "75 / 2"),
    ]
}

/// The layers the fixture's bench was made of (54.23).
fn fixture_block_layers() -> Vec<drift_core::BlockLayer> {
    vec![
        drift_core::BlockLayer {
            name: "Furniture".into(),
            shown: true,
        },
        drift_core::BlockLayer {
            name: "Labels".into(),
            shown: false,
        },
    ]
}

/// The text of the fixture's bench (54.20).
fn fixture_block_text() -> drift_core::SketchText {
    drift_core::SketchText {
        angle: 90.0,
        align: drift_core::TextAlign::Center,
        appearance: drift_core::Appearance {
            color: Some(drift_core::Rgb([200, 40, 40])),
            ..Default::default()
        },
        ..drift_core::SketchText::new("Bench", DVec2::new(600.0, 150.0), 80.0)
    }
}

/// The file the fixture's bench follows (54.19).
fn fixture_link() -> drift_core::BlockLink {
    drift_core::BlockLink {
        path: "C:\\Work\\House\\blocks\\bench.drift".into(),
        relative: "blocks/bench.drift".into(),
        block: "Bench".into(),
        sum: Some(0x0123_4567_89ab_cdef),
    }
}

fn fixture_meta() -> Metadata {
    Metadata {
        title: Some("Fixture".into()),
        ..Default::default()
    }
}

#[test]
fn the_newest_fixture_is_what_this_build_writes() {
    let Some(newest) = newest().filter(|f| f.version == FORMAT_VERSION) else {
        return; // `the_current_format_version_has_a_fixture` says what to do.
    };
    assert_eq!(
        save(&fixture_drawing(), &fixture_meta()),
        newest.text.replace("\r\n", "\n"),
        "{} is no longer what Drift writes for the fixture drawing. An addition (a field or table \
         older builds can pass over) needs a fixture of its own: run write_current_fixture, which \
         writes v{FORMAT_VERSION}.N.drift beside it. A breaking change bumps FORMAT_VERSION and \
         READER_VERSION instead. Never edit an existing fixture.",
        newest.name
    );
}

/// Writes the fixture for what this build writes: `v{FORMAT_VERSION}.drift` after a bump, or
/// `v{FORMAT_VERSION}.N.drift` (the next N) after an addition.
/// `cargo test -p drift-io --test format_fixtures write_current_fixture -- --ignored`.
#[test]
#[ignore = "writes the fixture for what this build writes"]
fn write_current_fixture() {
    let text = save(&fixture_drawing(), &fixture_meta());
    let name = match newest().filter(|f| f.version == FORMAT_VERSION) {
        None => format!("v{FORMAT_VERSION}.drift"),
        Some(f) if f.text.replace("\r\n", "\n") == text => {
            panic!("{} is already what this build writes", f.name)
        }
        Some(f) => format!("v{FORMAT_VERSION}.{}.drift", f.addition + 1),
    };
    let path = fixtures_dir().join(name);
    std::fs::write(&path, &text).unwrap();
    // It must open the same.
    let (doc, _) = drift_io::load(&text).unwrap();
    assert_eq!(doc, fixture_drawing());
}

/// The drawing's named styles (54).
fn fixture_named_styles() -> [drift_core::NamedStyle; 3] {
    use drift_core::{ArrowStyle, NamedStyle, NoteFrame, NoteStyle, StyleOverride};
    [
        NamedStyle {
            name: "Clear sizes".into(),
            look: StyleOverride {
                arrow: Some(ArrowStyle::Tick),
                arrow_far: Some(ArrowStyle::OpenDot),
                ..Default::default()
            },
            note: None,
        },
        NamedStyle {
            name: "Finishes".into(),
            look: StyleOverride {
                color: Some(None),
                ..Default::default()
            },
            note: Some(NoteStyle {
                frame: NoteFrame::Box,
                bold: true,
                height: Some(3.0),
                ..Default::default()
            }),
        },
        NamedStyle {
            name: "Levels".into(),
            look: StyleOverride {
                unit: Some(drift_core::LengthFormat::Metre),
                decimals: Some(3),
                trailing_zeros: Some(true),
                angles: Some(drift_core::AngleFormat::Dms),
                ..Default::default()
            },
            note: None,
        },
    ]
}

/// The first dimension of the first sheet's own.
fn first_sheet_dimension(
    doc: &Document,
) -> (drift_core::SheetAnnotationId, drift_core::SheetAnnotation) {
    let sheet = doc.sheets().next().expect("the fixture's sheet").1;
    let is = |a: &drift_core::SheetAnnotation| {
        matches!(a, drift_core::SheetAnnotation::Dimension { .. })
    };
    let found = sheet.annotations.iter().find(|(_, a)| is(a));
    let (id, a) = found.expect("its dimension");
    (*id, a.clone())
}

/// The detail's own crop and scale on its sheet (54).
fn fixture_framing() -> drift_core::Framing {
    drift_core::Framing {
        scale: 25.0,
        center: DVec2::new(2100.0, 1500.0),
        size: DVec2::new(1000.0, 500.0),
        dimensions: false,
        notes: true,
    }
}

/// How the plan has the first layer look (54).
fn fixture_layer_look() -> drift_core::LayerLook {
    drift_core::LayerLook {
        color: Some(Rgb([0, 96, 160])),
        weight: Some(LineWeight(50)),
        line_type: Some(drift_core::LineType::Dashed),
        halftone: true,
    }
}

/// The plan's title on its sheet (54).
fn fixture_caption() -> drift_core::Caption {
    drift_core::Caption {
        offset: DVec2::new(15.0, -3.5),
        text: "Living room".into(),
        rule: Some(75.0),
        bar: true,
        references: true,
    }
}

/// The marks in the model (53): the line of the door's swing as a grid line, one bubble set
/// aside; a level on the room's corner above another, the coordinates of a loose spot, and the
/// slope of the door's line; a jogged section, and an elevation that looks three ways, one of
/// them at the plan.
fn fixture_marks(doc: &Document) -> Vec<Annotation> {
    let (line, _) = doc
        .iter()
        .find(|(_, e)| {
            matches!(e.kind, drift_core::EntityKind::Line { .. })
                && e.style == drift_core::LineKind::Construction
        })
        .expect("the door's line");
    let points: Vec<EntityId> = doc
        .iter()
        .filter(|(_, e)| e.kind.is_point())
        .map(|(id, _)| id)
        .take(3)
        .collect();
    let spot = |at, what, label: (f64, f64), words: [&str; 3]| Annotation::Spot {
        at,
        what,
        label: label.into(),
        prefix: words[0].into(),
        suffix: words[1].into(),
        text: words[2].into(),
    };
    vec![
        Annotation::Grid {
            line,
            name: "A".into(),
            heads: [true, true],
            shift: [0.0, 6.5],
        },
        spot(
            drift_core::Anchor::Point(points[2]),
            drift_core::SpotKind::Level {
                datum: Some(points[0]),
            },
            (-22.5, 0.0),
            ["FFL", "TYP", ""],
        ),
        spot(
            drift_core::Anchor::Free(DVec2::new(1000.0, 2000.0)),
            drift_core::SpotKind::Coordinates { base: None },
            (12.0, 9.0),
            ["", "", "SETTING OUT"],
        ),
        spot(
            drift_core::Anchor::Curve {
                curve: line,
                t: 0.25,
            },
            drift_core::SpotKind::Slope {
                show: drift_core::SlopeFormat::Percent,
            },
            (0.0, 5.0),
            ["", "", ""],
        ),
        Annotation::Section {
            set: Default::default(),
            a: DVec2::new(-300.0, 1500.0),
            b: DVec2::new(4500.0, 1800.0),
            via: vec![DVec2::new(2000.0, 1500.0), DVec2::new(2000.0, 1800.0)],
            label: "A".into(),
            sheet: String::new(),
            flip: false,
            view: None,
        },
        Annotation::Elevation {
            set: Default::default(),
            at: DVec2::new(2000.0, 1000.0),
            angle: 90.0,
            label: "1".into(),
            sheet: "A-201".into(),
            view: None,
            more: vec![
                drift_core::Arm {
                    port: None,
                    angle: 180.0,
                    label: "2".into(),
                    sheet: "A-202".into(),
                    view: None,
                },
                drift_core::Arm {
                    port: None,
                    angle: 0.0,
                    label: "3".into(),
                    sheet: String::new(),
                    view: doc.views().next().map(|(id, _)| id),
                },
            ],
        },
    ]
}

fn fixture_rules() -> DrawingRules {
    DrawingRules {
        regions_by_layer: true,
        regions_need_fill: false,
        stacked_fills: true,
        follow_divided_fills: true,
        gap_tolerance: 0.25,
        size_set: drift_core::SizeSetId::new("us"),
    }
}

fn line(doc: &mut Document, a: EntityId, b: EntityId) -> EntityId {
    doc.add_line(a, b).unwrap()
}

/// A table 600 by 400 as a parametric block: its sketch (a rectangle held level and square,
/// a corner fixed at the base point, its width the variable `Width`), and a set "Wide" with
/// a width of 900. The block, and that set's id.
fn parametric_table() -> (drift_core::Block, u32) {
    let corners = |w: f64| [(0.0, 0.0), (w, 0.0), (w, 400.0), (0.0, 400.0)];
    let mut sketch = Document::new();
    let p = corners(600.0).map(|(x, y)| sketch.add_point(DVec2::new(x, y)));
    let mut far_edge = None;
    for k in 0..4 {
        let l = sketch.add_line(p[k], p[(k + 1) % 4]).unwrap();
        if k == 2 {
            far_edge = Some(l);
        }
        sketch
            .add_constraint(if k % 2 == 0 {
                Constraint::Horizontal { line: l }
            } else {
                Constraint::Vertical { line: l }
            })
            .unwrap();
    }
    sketch
        .add_constraint(Constraint::Fix {
            point: p[0],
            at: DVec2::ZERO,
        })
        .unwrap();
    let width = sketch
        .add_variable(Variable {
            name: "Width".into(),
            expr: "600 mm".into(),
            kind: Kind::Length,
        })
        .unwrap();
    let d = sketch
        .add_constraint(Constraint::Distance {
            a: p[0],
            b: p[1],
            value: 600.0,
        })
        .unwrap();
    sketch.set_expression(d, Some("Width".into()));
    sketch
        .add_constraint(Constraint::Distance {
            a: p[1],
            b: p[2],
            value: 400.0,
        })
        .unwrap();
    // (52) A yes/no value that shows the table's far edge, and its top's fill by not being
    // ticked: Narrow has it unticked.
    let edge = sketch
        .add_variable(Variable {
            name: "Edge".into(),
            expr: "1".into(),
            kind: Kind::YesNo,
        })
        .unwrap();
    sketch.set_shown_when(
        far_edge.unwrap(),
        Some(drift_core::ShownWhen {
            variable: edge,
            is: true,
        }),
    );
    let top = |hidden: bool| Fill {
        shown: Some(drift_core::ShownWhen {
            variable: edge,
            is: false,
        }),
        hidden,
        ..Fill::new(Vec::new(), DVec2::new(200.0, 200.0), FillKind::Solid)
    };
    let drawn = |w: f64| -> Vec<drift_core::BlockItem> {
        let c = corners(w).map(DVec2::from);
        (0..4)
            .map(|k| drift_core::BlockItem {
                hidden: false,
                under: false,
                shape: drift_core::Shape::Line {
                    a: c[k],
                    b: c[(k + 1) % 4],
                },
                style: Default::default(),
                appearance: Default::default(),
            })
            .collect()
    };
    let mut narrow = drawn(480.0);
    narrow[2].hidden = true;
    let block = drift_core::Block {
        name: "Table".into(),
        items: drawn(600.0),
        fills: vec![top(true)],
        sketch: Some(sketch.sketch_copy().into()),
        sets: [
            (
                1,
                drift_core::ValueSet {
                    name: "Wide".into(),
                    order: 1,
                    values: [(width, "900 mm".to_owned())].into(),
                    items: drawn(900.0),
                    fills: vec![top(true)],
                    ..Default::default()
                },
            ),
            // A type listed before it, though made after.
            (
                2,
                drift_core::ValueSet {
                    name: "Narrow".into(),
                    values: [(width, "480 mm".to_owned()), (edge, "0".to_owned())].into(),
                    items: narrow,
                    fills: vec![top(false)],
                    ..Default::default()
                },
            ),
            // A copy's own values: changes to Wide, which couldn't be drawn when last tried.
            (
                3,
                drift_core::ValueSet {
                    base: Some(1),
                    values: [(width, "1 mm".to_owned())].into(),
                    items: drawn(900.0),
                    fills: vec![top(true)],
                    failed: Some("the sketch can't take these values".into()),
                    ..Default::default()
                },
            ),
        ]
        .into(),
        // What its width may be (50.2).
        limits: [(
            width,
            drift_core::ValueLimits {
                min: Some(300.0),
                max: Some(1800.0),
                step: Some(30.0),
            },
        )]
        .into(),
        ..Default::default()
    };
    (block, 1)
}

/// A small room plan: walls drawn as one closed shape and filled, a column hatched, a door
/// swing, furniture as a block, dimensions driven by variables, a note, a text, a sheet with a
/// view, a traced PDF underlay with a picture, and one design option of each kind.
/// A title block master with the title block of `sheet`.
fn fixture_master(sheet: &drift_core::Sheet) -> drift_core::SheetMaster {
    let mut master = drift_core::SheetMaster::of("Studio", sheet);
    master.guides.x = vec![30.0, 210.0];
    master.guides.y = vec![148.5];
    master
}

fn fixture_drawing() -> Document {
    let mut doc = Document::new();
    // The fixtures' drawing has a layer 0, as every drawing did when they were first
    // written (#423): a file that has one keeps it.
    doc.set_layer(drift_core::LayerId::DEFAULT, Layer::new("0"));
    // A plan at 1:50 (44.2: label offsets are kept on paper), its marks rings with their
    // sheets beside them (50.1).
    doc.set_draft_style(drift_core::DraftStyle {
        scale: 50.0,
        mark: drift_core::MarkStyle::Caption,
        ..doc.draft_style()
    });
    // Text sizes shown in points (49.3).
    doc.set_units(drift_core::Units {
        text_size: Some(drift_core::TextSizeUnit::Point),
        ..doc.units()
    });
    let walls = doc.add_layer(Layer {
        color: Some(Rgb([0x30, 0x30, 0x30])),
        fill_color: Some(Rgb([0xd0, 0xc0, 0xa0])),
        weight: LineWeight(50),
        ..Layer::new("Walls")
    });
    let furniture = doc.add_layer(Layer {
        color: Some(Rgb([0x20, 0x60, 0xc0])),
        ..Layer::new("Furniture")
    });
    let w = doc
        .add_variable(Variable {
            name: "w".into(),
            expr: "4200 mm".into(),
            kind: Kind::Length,
        })
        .unwrap();
    doc.add_variable(Variable {
        name: "d".into(),
        expr: "3000 mm".into(),
        kind: Kind::Length,
    })
    .unwrap();

    // The room: four walls drawn as one closed shape.
    let corners = [(0.0, 0.0), (4200.0, 0.0), (4200.0, 3000.0), (0.0, 3000.0)]
        .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
    let sides: Vec<EntityId> = (0..4)
        .map(|i| line(&mut doc, corners[i], corners[(i + 1) % 4]))
        .collect();
    for &s in &sides {
        doc.set_entity_layer(s, walls).unwrap();
    }
    for c in [
        Constraint::Fix {
            point: corners[0],
            at: DVec2::ZERO,
        },
        Constraint::Horizontal { line: sides[0] },
        Constraint::Vertical { line: sides[1] },
        Constraint::Horizontal { line: sides[2] },
        Constraint::Vertical { line: sides[3] },
    ] {
        doc.add_constraint(c).unwrap();
    }
    let width = doc
        .add_constraint(Constraint::Distance {
            a: corners[0],
            b: corners[1],
            value: 4200.0,
        })
        .unwrap();
    doc.set_expression(width, Some("w".into()));
    // (A label offset is kept in paper mm: 8 mm on paper, 400 mm in the model at 1:50.)
    doc.set_placement(width, DVec2::new(0.0, -8.0)).unwrap();
    let depth = doc
        .add_constraint(Constraint::Distance {
            a: corners[1],
            b: corners[2],
            value: 3000.0,
        })
        .unwrap();
    doc.set_expression(depth, Some("d".into()));
    // (50.3) Its label dragged off its line, with no leader (#780).
    doc.set_label_spot(
        depth,
        Some(drift_core::LabelSpot {
            at: DVec2::new(5.0, 12.0),
            leader: false,
        }),
    )
    .unwrap();
    let room = doc
        .add_path(drift_core::Path {
            curves: sides.clone(),
            closed: true,
        })
        .unwrap();
    let mut floor = Fill::new(sides.clone(), DVec2::new(2100.0, 1500.0), FillKind::Solid);
    floor.color = Some(Rgb([0xd0, 0xc0, 0xa0]));
    floor.opacity = 0.5;
    floor.layer = walls;
    floor.path = Some(room);
    doc.add_fill(floor);
    // The back wall stacks under the floor fill.
    doc.set_order(sides[2], Some(-1)).unwrap();

    // A round column, hatched.
    let column_centre = doc.add_point(DVec2::new(3600.0, 2400.0));
    let column = doc.add_circle(column_centre, 150.0).unwrap();
    doc.add_constraint(Constraint::Radius {
        curve: column,
        value: 150.0,
    })
    .unwrap();
    let column_path = doc
        .add_path(drift_core::Path {
            curves: vec![column],
            closed: true,
        })
        .unwrap();
    let mut hatch = Hatch::new("ANSI31");
    hatch.scale = 20.0;
    hatch.angle = 45.0;
    let mut column_fill = Fill::new(
        vec![column],
        DVec2::new(3600.0, 2400.0),
        FillKind::Hatch(hatch),
    );
    column_fill.weight = Some(LineWeight(18));
    column_fill.path = Some(column_path);
    // (47) The shape it last had, as a lost fill keeps it: half the column, with a hole.
    let (c, r) = (DVec2::new(3600.0, 2400.0), 150.0);
    column_fill.last = Some(std::sync::Arc::new(drift_core::LastShape {
        outer: vec![
            drift_core::OutlineEdge::Arc {
                center: c,
                radius: r,
                start: 0.0,
                sweep: std::f64::consts::PI,
            },
            drift_core::OutlineEdge::Line {
                a: c - DVec2::new(r, 0.0),
                b: c + DVec2::new(r, 0.0),
            },
        ],
        holes: vec![vec![
            drift_core::OutlineEdge::Line {
                a: c + DVec2::new(0.0, 20.0),
                b: c + DVec2::new(-20.0, 60.0),
            },
            drift_core::OutlineEdge::Line {
                a: c + DVec2::new(-20.0, 60.0),
                b: c + DVec2::new(20.0, 60.0),
            },
            drift_core::OutlineEdge::Line {
                a: c + DVec2::new(20.0, 60.0),
                b: c + DVec2::new(0.0, 20.0),
            },
        ]],
        curves: vec![column],
        crossed: false,
        parts: 2,
    }));
    doc.add_fill(column_fill);
    doc.add_group(drift_core::Group {
        name: "Column".into(),
        members: [column_centre, column].into(),
    })
    .unwrap();

    // A door swing (an arc) and a construction line along the opening.
    let hinge = doc.add_point(DVec2::new(600.0, 0.0));
    let leaf = doc.add_point(DVec2::new(1500.0, 0.0));
    let open = doc.add_point(DVec2::new(600.0, 900.0));
    doc.add_arc(hinge, leaf, open).unwrap();
    let opening = line(&mut doc, hinge, leaf);
    doc.set_style(opening, drift_core::LineKind::Construction);
    // The hinge held where it is by its x and its y apart (43).
    doc.add_constraint(Constraint::FixX {
        point: hinge,
        x: 600.0,
    })
    .unwrap();
    doc.add_constraint(Constraint::FixY {
        point: hinge,
        y: 0.0,
    })
    .unwrap();

    // A rug (an ellipse) and a curved bench (a Bézier).
    let rug = [(2100.0, 1500.0), (2700.0, 1500.0), (2100.0, 1900.0)]
        .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
    doc.add_ellipse(rug[0], rug[1], rug[2]).unwrap();
    // (44) A room corner kept as a fillet keeps one: a construction point held where two
    // sides cross. The rug's centre midway across the room, and the long sides equal from
    // corner to corner.
    let kept = doc.add_point(DVec2::new(4200.0, 3000.0));
    doc.set_style(kept, drift_core::LineKind::Construction);
    for c in [
        Constraint::Corner {
            point: kept,
            a: sides[1],
            b: sides[2],
        },
        Constraint::MidpointOf {
            point: rug[0],
            a: corners[0],
            b: corners[2],
        },
        Constraint::EqualDistance {
            a: corners[0],
            b: corners[1],
            c: corners[3],
            d: corners[2],
        },
    ] {
        doc.add_constraint(c).unwrap();
    }
    let bench = [
        (300.0, 2600.0),
        (900.0, 2900.0),
        (1500.0, 2900.0),
        (2100.0, 2600.0),
    ]
    .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
    let bench = doc
        .add_bezier(bench[0], bench[1], bench[2], bench[3])
        .unwrap();
    doc.set_entity_layer(bench, furniture).unwrap();
    // Figures (45.1, #439): the room's sides were drawn as one shape, the bench as another.
    for &s in &sides {
        doc.set_figure(s, Some(drift_core::FigureId(1)));
    }
    doc.set_figure(bench, Some(drift_core::FigureId(2)));
    doc.add_measurement(Constraint::Distance {
        a: corners[0],
        b: corners[2],
        value: 1.0,
    })
    .unwrap();

    // A chair: a block with a filled seat, placed twice.
    let seat = [(0.0, 0.0), (450.0, 0.0), (450.0, 450.0), (0.0, 450.0)].map(DVec2::from);
    let items = (0..4)
        .map(|i| drift_core::BlockItem {
            hidden: false,
            under: false,
            shape: drift_core::Shape::Line {
                a: seat[i],
                b: seat[(i + 1) % 4],
            },
            style: Default::default(),
            appearance: Default::default(),
        })
        .collect();
    let mut seat_fill = Fill::new(Vec::new(), DVec2::new(225.0, 225.0), FillKind::Solid);
    seat_fill.path = Some(drift_core::blocks::SHAPE_FILL);
    let chair = doc.add_block(drift_core::Block {
        name: "Chair".into(),
        items,
        fills: vec![seat_fill],
        profile: false,
        ..Default::default()
    });
    for at in [(1000.0, 1000.0), (1600.0, 1000.0)] {
        doc.add_instance(drift_core::Instance::new(chair, DVec2::from(at)))
            .unwrap();
    }
    // (54.17) A block that follows a file.
    doc.add_block(drift_core::Block {
        name: "Bench".into(),
        items: vec![drift_core::BlockItem {
            shape: drift_core::Shape::Line {
                a: DVec2::ZERO,
                b: DVec2::new(1200.0, 0.0),
            },
            style: Default::default(),
            appearance: Default::default(),
            under: false,
            hidden: false,
        }],
        // (54.20) With text of its own.
        texts: vec![fixture_block_text()],
        // (54.23) From a drawing of two layers, the text's hidden.
        layers: fixture_block_layers(),
        item_layers: vec![0],
        text_layers: vec![1],
        link: Some(fixture_link()),
        ..Default::default()
    });

    // Words: a note with a leader, a centre mark, a text, and the font they are set in.
    doc.add_annotation(Annotation::Note {
        text: "Oak floor".into(),
        at: DVec2::new(2500.0, 3400.0),
        leaders: vec![drift_core::Leader {
            to: drift_core::Anchor::Free(DVec2::new(2100.0, 1500.0)),
            end: drift_core::LeaderEnd::Arrow,
            shape: drift_core::LeaderShape::Straight,
            shoulder: true,
            shoulder_len: drift_core::Leader::SHOULDER,
            size: None,
            attach: drift_core::Attach::Top,
        }],
        style: Default::default(),
    })
    .unwrap();
    doc.add_annotation(Annotation::CentreMark { curve: column })
        .unwrap();
    let mut label = drift_core::SketchText::new("LIVING", DVec2::new(1800.0, 1200.0), 200.0);
    label.layer = furniture;
    // (47.2) Bold and italic (#502).
    label.bold = true;
    label.italic = true;
    doc.add_text(label);
    doc.set_fonts(drift_core::FontSet {
        embedded: [(
            "Fixture Sans".to_owned(),
            drift_core::EmbeddedFont {
                // Not a real font: the file only carries the bytes.
                regular: drift_core::FontFile::new(b"not a real font".to_vec(), 0),
                bold: None,
            },
        )]
        .into(),
        drawing: Some("Fixture Sans".into()),
    });

    // A sheet showing the plan.
    let plan = doc.add_view(drift_core::View::new(
        "Plan",
        drift_core::Bounds {
            min: DVec2::new(-500.0, -500.0),
            max: DVec2::new(4700.0, 3500.0),
        },
        50.0,
    ));
    let mut sheet = drift_core::Sheet::new("A-101");
    sheet
        .viewports
        .push(drift_core::Viewport::new(plan, DVec2::new(200.0, 150.0)));
    sheet.title_block = drift_core::TitleBlock::Modern;
    doc.add_sheet(sheet);
    doc.set_project(drift_core::Project {
        name: "Fixture project".into(),
        number: "F-001".into(),
        ..Default::default()
    });

    // A traced PDF on the walls layer, with a 2×2 picture.
    let mut underlay = drift_core::Underlay::new(
        "survey.pdf",
        "survey.pdf",
        vec![
            drift_core::RefPrim::Line(DVec2::ZERO, DVec2::new(4200.0, 0.0)),
            drift_core::RefPrim::Circle {
                center: DVec2::new(3600.0, 2400.0),
                radius: 150.0,
            },
        ],
    );
    underlay.images = std::sync::Arc::new(vec![drift_core::UnderlayImage {
        width: 2,
        height: 2,
        rgba: std::sync::Arc::new(vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ]),
        at: DVec2::new(0.0, 3000.0),
        across: DVec2::new(100.0, 0.0),
        down: DVec2::new(0.0, -100.0),
        jpeg: None,
    }]);
    // (54.26) A photo beside it, kept as the JPEG file it came as, and the underlay's
    // pictures cut to a rectangle (#755).
    let photo = drift_io::picture::read_picture(FIXTURE_JPEG).unwrap();
    let mut photo = photo.image(200.0);
    photo.at += DVec2::new(200.0, 2900.0);
    let mut images = underlay.images.to_vec();
    images.push(photo);
    underlay.images = std::sync::Arc::new(images);
    underlay.crop = Some([DVec2::new(0.0, 2900.0), DVec2::new(350.0, 3000.0)]);
    // Its text, as a letter's outline (#205).
    underlay.glyphs = std::sync::Arc::new(vec![drift_core::RefPrim::Polyline(vec![
        DVec2::new(100.0, 100.0),
        DVec2::new(130.0, 100.0),
        DVec2::new(115.0, 140.0),
        DVec2::new(100.0, 100.0),
    ])]);
    underlay.layer = Some(walls);
    underlay.order = -2;
    doc.add_underlay(underlay);

    doc.set_rules(fixture_rules());
    // Options: narrower values, and the whole sketch as it was.
    doc.add_variant(Variant::values(
        "Narrow",
        [(w, "3600 mm".to_owned())].into(),
    ));
    let before = Variant::sketch("As found", &doc);
    doc.add_variant(before);
    add_walls(&mut doc, walls);
    add_offsets(&mut doc);
    add_sheet_annotations(&mut doc, corners[0], corners[1], sides[1]);
    // A ring round the column, its wall dimensioned (46: `radial_gap`).
    let collar = doc.add_circle(column_centre, 200.0).unwrap();
    doc.add_constraint(Constraint::RadialGap {
        a: column,
        b: collar,
        value: 50.0,
    })
    .unwrap();
    // (48, last, so every id before it stays what it was) A parametric block (#607):
    // a table that keeps how it was drawn (its sketch, the width a named dimension), drawn
    // again with a width of its own, and a copy showing that.
    let (table, wide) = parametric_table();
    let table = doc.add_block(table);
    let mut copy = drift_core::Instance::new(table, DVec2::new(2400.0, 2600.0));
    copy.set = wide;
    doc.add_instance(copy).unwrap();
    // (49, last again) Dimensions on the first chair (#485): its first line's length, and
    // from its start to a corner of the room; its curves' lasting ids out of step with their
    // places.
    let first = doc
        .instances()
        .find(|(_, i)| i.block == chair)
        .expect("a chair")
        .0;
    let mut b = doc.block(chair).expect("the chair").clone();
    let before = b.clone();
    let mut ids: Vec<Option<u32>> = (0..b.items.len() as u32).map(Some).collect();
    *ids.last_mut().expect("curves") = None;
    b.set_curve_ids(&before, &ids);
    doc.set_block(chair, b);
    let mut point = |spot| {
        doc.block_ref(drift_core::BlockRef {
            copy: first,
            curve: 0,
            spot,
        })
        .expect("a point of the chair")
    };
    let (a, b) = (
        point(drift_core::BlockSpot::Start),
        point(drift_core::BlockSpot::End),
    );
    let corner = doc
        .iter()
        .find(|(_, e)| e.kind.is_point())
        .expect("a corner")
        .0;
    for (a, b) in [(a, b), (corner, a)] {
        let c = Constraint::Distance { a, b, value: 1.0 };
        let value = distance(&doc, a, b);
        doc.add_constraint(c.with_value(value)).unwrap();
    }
    // (49.1, last for the same reason) A boxed detail of the plan, round the column.
    let mut detail = drift_core::View::new(
        "Detail A",
        drift_core::Bounds {
            min: DVec2::new(3600.0, 2400.0) - DVec2::new(450.0, 300.0),
            max: DVec2::new(3600.0, 2400.0) + DVec2::new(450.0, 300.0),
        },
        20.0,
    );
    detail.size = DVec2::new(900.0, 600.0);
    let mut of = drift_core::Detail::new(plan, "A");
    of.shape = drift_core::DetailShape::Rectangle;
    of.angle = 0.5;
    detail.detail = Some(of);
    let detail = doc.add_view(detail);
    let (id, mut sheet) = doc.sheets().next().map(|(id, s)| (id, s.clone())).unwrap();
    sheet
        .viewports
        .push(drift_core::Viewport::new(detail, DVec2::new(320.0, 90.0)));
    doc.set_sheet(id, sheet);
    // (49.2, last again) A counter whose top hides the stool tucked under it.
    doc.add_block(tucked_counter());
    // (50, last again) Dimensions from the room's first corner to the first chair's box
    // middle and to its insertion point (#485).
    for spot in [
        drift_core::BlockSpot::BoxCentre,
        drift_core::BlockSpot::Insert,
    ] {
        let to = doc
            .block_ref(drift_core::BlockRef::of_copy(first, spot))
            .expect("a point of the chair");
        let value = distance(&doc, corner, to);
        doc.add_constraint(Constraint::Distance {
            a: corner,
            b: to,
            value,
        })
        .unwrap();
    }
    // (50.5, last again) The sheet drawn with a title block template of its own (#445).
    let (id, mut sheet) = doc.sheets().next().map(|(id, s)| (id, s.clone())).unwrap();
    sheet.set_template(Some(std::sync::Arc::new(fixture_template())));
    doc.set_sheet(id, sheet);
    // (51.2, last again) The detail's number on its sheet, typed: 5. The plan keeps its 1,
    // and each viewport has had an id since it was placed.
    let (id, mut sheet) = doc.sheets().next().map(|(id, s)| (id, s.clone())).unwrap();
    sheet.set_view_number(1, "5").unwrap();
    doc.set_sheet(id, sheet);
    // (53, last again) Filled areas of the paper, and an order to draw them in.
    add_sheet_regions(&mut doc);
    // (53) And symbols.
    add_sheet_symbols(&mut doc);
    // (53) And a table, on a sheet left out of it.
    let (id, mut sheet) = doc.sheets().next().map(|(id, s)| (id, s.clone())).unwrap();
    sheet.listed = false;
    doc.set_sheet(id, sheet);
    let table = drift_core::SheetAnnotation::Table(fixture_table());
    doc.add_sheet_annotation(id, table).unwrap();
    // (53, last again) The drawing's revisions: one that was issued, on the sheet under a
    // row of the sheet's own, and one on no sheet.
    let [first, second] = fixture_issues();
    let first = doc.add_issue(first);
    doc.add_issue(second);
    let mut sheet = doc.sheet(id).unwrap().clone();
    sheet.revisions = vec![drift_core::Revision {
        rev: "0".into(),
        description: "For comment".into(),
        ..Default::default()
    }];
    doc.set_sheet(id, sheet);
    doc.put_issue_on(first, id, true);
    // (53) And a cloud for it through the plan, and one on the paper for none.
    let port = doc.tie_viewport(id, 0);
    for cloud in fixture_clouds(port, first) {
        doc.add_sheet_annotation(id, cloud).unwrap();
    }
    // (54) The plan has a layer look its own way, and leaves out the model's text.
    let (id, mut view) = doc.views().next().map(|(id, v)| (id, v.clone())).unwrap();
    let layer = doc.layers().next().unwrap().0;
    view.layer_looks.insert(layer, fixture_layer_look());
    view.texts = false;
    view.opening_marks = true;
    doc.set_view(id, view);
    // (54) The plan's title moved and set up.
    let (id, mut sheet) = doc.sheets().next().map(|(id, s)| (id, s.clone())).unwrap();
    sheet.viewports[0].caption = fixture_caption();
    sheet.exported = false;
    let last = sheet.viewports.last_mut().unwrap();
    last.framing = Some(fixture_framing());
    // (54.12) It is turned.
    last.turn = drift_core::QuarterTurn::Left;
    last.colours = Some(drift_core::SheetColours::Greyscale);
    (last.halftone, last.clear) = (true, true);
    // (54) And the plan locked, and grouped with the sheet's first note.
    let plan = sheet.view_item(0).unwrap();
    let is_note =
        |a: &drift_core::SheetAnnotation| matches!(a, drift_core::SheetAnnotation::Note { .. });
    let note = sheet
        .annotations
        .iter()
        .find(|(_, a)| is_note(a))
        .unwrap()
        .0;
    let note = drift_core::SheetItem::Annotation(*note);
    sheet.locked.insert(plan);
    sheet.group([plan, note].into());
    doc.set_sheet(id, sheet);
    // (54) Named styles, one for dimensions that the sheet's first follows with a
    // text height of its own, and one for notes that nothing does.
    let [dims, notes, levels] = fixture_named_styles();
    let look = dims.look;
    let dims = doc.add_named_style(dims).unwrap();
    doc.add_named_style(notes).unwrap();
    doc.add_named_style(levels).unwrap();
    let (of, mut a) = first_sheet_dimension(&doc);
    a.set_look(drift_core::StyleOverride {
        named: Some(dims),
        text_height: a.look().text_height,
        // (To a place and a step of its own.)
        decimals: Some(1),
        round: Some(0.5),
        ..look
    });
    doc.set_sheet_annotation(id, of, a).unwrap();
    // (53, last again) Marks in the model.
    for mark in fixture_marks(&doc) {
        doc.add_annotation(mark).unwrap();
    }
    // (54) What its sheets' files are called.
    let mut project = doc.project().clone();
    project.file_names = "{number}_{rev}".into();
    doc.set_project(project);
    // (54) A schedule of the doors, one by one.
    let schedule = drift_core::SheetAnnotation::Table(fixture_schedule());
    doc.add_sheet_annotation(id, schedule).unwrap();
    // (54) And a linked view of what is drawn above.
    add_linked_view(&mut doc);
    // (54.1) A tag on the door, last of all.
    let port = doc.sheet(id).unwrap().viewports[0].id.unwrap();
    doc.add_sheet_annotation(id, fixture_tag(&doc, port))
        .unwrap();
    // (54.2) Fields of its own, and its first sheet's group and value of one.
    let mut project = doc.project().clone();
    project.custom = fixture_fields();
    doc.set_project(project);
    let mut sheet = doc.sheet(id).unwrap().clone();
    sheet.set_group = "Plans".into();
    sheet.custom.insert("Phase".into(), "3".into());
    doc.set_sheet(id, sheet);
    // (54.3) A view template, followed by the plan.
    let plan = doc.views().next().unwrap().0;
    let template = fixture_view_template(doc.view(plan).unwrap());
    let template = doc.add_view_template(template).unwrap();
    let mut view = doc.view(plan).unwrap().clone();
    view.template = Some(template);
    doc.set_view(plan, view);
    // (54.4) What marks say and where they are drawn, and a note that reads a view.
    let marks = fixture_marks(&doc);
    let ids: Vec<_> = doc
        .annotations()
        .filter(|(_, a)| marks.contains(a) && a.set().is_some())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids.len(), 2);
    for id in ids {
        let mut a = [doc.annotation(id).unwrap().clone()];
        say_more(&doc, &mut a);
        let [a] = a;
        doc.set_annotation(id, a).unwrap();
    }
    let (of, mut view) = doc
        .views()
        .find(|(_, v)| v.detail.is_some())
        .map(|(id, v)| (id, v.clone()))
        .unwrap();
    let (bubble, set) = fixture_callout(&doc, of);
    let callout = view.detail.as_mut().unwrap();
    (callout.bubble, callout.set) = (Some(bubble), set);
    doc.set_view(of, view);
    let mut note =
        drift_core::SheetAnnotation::note("SEE {view_number}/{view_sheet}", DVec2::new(60.0, 40.0));
    if let drift_core::SheetAnnotation::Note { reads, .. } = &mut note {
        *reads = Some(drift_core::ViewRef {
            view: of,
            port: None,
        });
    }
    doc.add_sheet_annotation(id, note).unwrap();
    // (54.5) And arrays.
    add_arrays(&mut doc);
    // (54.6) What the plan hides and has look its own way, thing by thing.
    let mut view = doc.view(plan).unwrap().clone();
    (view.hidden_things, view.thing_looks) = fixture_things(&doc);
    doc.set_view(plan, view);
    // (54.7) Rooms, with a tag on the first and a schedule of their areas.
    for room in fixture_rooms() {
        doc.add_room(room);
    }
    let tag = fixture_room_tag(&doc, port);
    doc.add_sheet_annotation(id, tag).unwrap();
    let areas = drift_core::SheetAnnotation::Table(fixture_areas());
    doc.add_sheet_annotation(id, areas).unwrap();
    // (54.8) How dimensions are drawn: the drawing's own, and a style's; and text over the
    // line of the first.
    let look = fixture_drafting();
    let style = look.apply(&doc.draft_style());
    doc.set_draft_style(style);
    doc.add_named_style(fixture_graphics()).unwrap();
    let is = |c: &drift_core::Constraint| c.is_dimension();
    let first = doc.constraints().find(|(_, c)| is(c)).unwrap().0;
    let mut note = doc.dim_note(first).cloned().unwrap_or_default();
    note.above = "CLEAR OPENING".into();
    doc.set_dim_note(first, Some(note));
    // (54.9) Notes set every way there is, and a style for them.
    doc.add_annotation(Annotation::Note {
        text: RICH.into(),
        at: DVec2::new(500.0, 500.0),
        leaders: Vec::new(),
        style: fixture_rich(),
    })
    .unwrap();
    let mut rich = drift_core::SheetAnnotation::note(RICH, DVec2::new(80.0, 80.0));
    if let drift_core::SheetAnnotation::Note { style, .. } = &mut rich {
        *style = fixture_rich();
    }
    doc.add_sheet_annotation(id, rich).unwrap();
    doc.add_named_style(fixture_note_style()).unwrap();
    // (54.10) Keynotes, a note that writes the first, and a list of them all.
    let mut ids = fixture_keynotes()
        .map(|k| doc.add_keynote(&k).unwrap())
        .into_iter();
    let note = fixture_keynote_note(ids.next().unwrap());
    doc.add_sheet_annotation(id, note).unwrap();
    let list = drift_core::SheetAnnotation::Table(fixture_keynote_list());
    doc.add_sheet_annotation(id, list).unwrap();
    // (54.11) A legend with an order of its own and a row left out, and what legends say.
    for (key, text) in fixture_legend_words() {
        doc.set_legend_words(&[key], &text);
    }
    let legend = drift_core::SheetAnnotation::Table(fixture_legend());
    doc.add_sheet_annotation(id, legend).unwrap();
    // (54.13) The first sheet follows a master with its title block, and two ways of guides.
    let (id, mut sheet) = doc.sheets().next().map(|(id, s)| (id, s.clone())).unwrap();
    let master = doc.add_sheet_master(fixture_master(&sheet)).unwrap();
    sheet.master = Some(master);
    doc.set_sheet(id, sheet);
    // (54.14) The first array has a second row, slanted.
    add_grid(&mut doc);
    // (54.17) Angles about a point: past half a turn on three drawn points, and one by a formula
    // whose first side is a line of the drawing's.
    let at = doc.add_point(DVec2::new(9000.0, 500.0));
    let ends = [(9400.0, 500.0), (9000.0, 900.0), (8800.0, 500.0)];
    let [a, b, c] = ends.map(|(x, y)| doc.add_point(DVec2::new(x, y)));
    doc.add_line(at, b).unwrap();
    let angles = [(a, c, 180.0), (b, a, 270.0), (b, c, 90.0)];
    let angles = angles.map(|(a, b, degrees)| Constraint::PointAngle { at, a, b, degrees });
    // (One only measured has no value of its own.)
    doc.add_measurement(angles[0].with_value(1.0)).unwrap();
    doc.add_constraint(angles[1]).unwrap();
    let id = doc.add_constraint(angles[2]).unwrap();
    doc.set_expression(id, Some("45 * 2".into()));
    // (54.21) The first block copy again, along the line of the last angle, the other way and
    // not turned.
    let path = (doc.iter())
        .find(|(_, e)| matches!(e.kind, drift_core::EntityKind::Line { a, .. } if a == at))
        .unwrap()
        .0;
    let chair = doc.instances().next().unwrap().0;
    doc.add_array(drift_core::Array {
        source: Vec::new(),
        blocks: vec![chair],
        layout: drift_core::ArrayLayout::Path {
            path: vec![path],
            reverse: true,
            sizing: drift_core::PathSizing::Spacing {
                count: 3.0.into(),
                spacing: 150.0.into(),
            },
            align: false,
        },
        base: Default::default(),
        ties: Default::default(),
        skip: Default::default(),
        made: Default::default(),
    })
    .unwrap();
    drift_geom::arrays::regenerate(&mut doc);
    // (54.22) Drawn by architectural practice, not a mechanical standard: its sizes are its own.
    // (54.27) But with its driven dimensions in brackets, as that has none.
    doc.set_draft_style(drift_core::DraftStyle {
        standard: drift_core::Standard::Architectural,
        brackets: true,
        ..doc.draft_style()
    });
    // (54.24) How high the walls are, one of them lower, and the door up a step.
    let [height, lower, sill] = fixture_heights();
    doc.set_wall_height(Some(height)).unwrap();
    let (id, wall) = doc.walls().nth(1).map(|(id, w)| (id, w.clone())).unwrap();
    let height = Some(lower);
    doc.set_wall(id, drift_core::Wall { height, ..wall })
        .unwrap();
    let (id, door) = (doc.openings().next())
        .map(|(id, o)| (id, o.clone()))
        .unwrap();
    let sill = Some(sill);
    doc.set_opening(id, drift_core::Opening { sill, ..door })
        .unwrap();
    // (54.25) Some of its curves are the views of a 3D model.
    let model = fixture_model(&doc);
    doc.add_model(model).unwrap();
    // (54.29) What blocks are, and how high.
    fixture_categories(&mut doc);
    // (54.31) A profile run along a path.
    add_sweep(&mut doc);
    doc
}

/// Where a view and a section of a 3D model came from, and a view at a mark (54.25): one kind of curve each, one of
/// them deleted since, and two hatches, one of them deleted. (The curves are the first the
/// drawing has, which are none of a model's; the record keeps to what it says they were.)
fn fixture_model(doc: &Document) -> drift_core::ModelSource {
    use drift_core::{CurveOrigin, DVec3, ModelCurve, ModelHatch, ModelInk, ModelView, Shape};
    let v = DVec2::new;
    let mut ids = doc.iter().filter(|(_, e)| !e.kind.is_point());
    let mut curve = |ink, shape, beside, parts: &[u32]| ModelCurve {
        id: ids.next().map(|(id, _)| id),
        ink,
        shape,
        origin: CurveOrigin {
            beside,
            parts: parts.to_vec(),
        },
    };
    let line = Shape::Line {
        a: v(-50.0, -10.0),
        b: v(50.0, -10.0),
    };
    let circle = Shape::Circle {
        center: v(12.5, 0.0),
        radius: 7.25,
    };
    let arc = Shape::Arc {
        center: v(-20.0, 0.0),
        radius: 5.0,
        start: 0.5,
        sweep: 1.25,
    };
    let ellipse = Shape::Ellipse {
        center: v(1.0, 2.0),
        major: v(8.0, 0.0),
        minor: 3.0,
        start: 0.0,
        sweep: 2.0,
    };
    let bezier = Shape::Bezier {
        p: [v(0.0, 0.0), v(1.0, 3.0), v(4.0, 3.0), v(5.0, 0.0)],
    };
    let mut front = vec![
        curve(ModelInk::Visible, line, CurveOrigin::LEFT, &[0, 1]),
        curve(ModelInk::Hidden, circle, CurveOrigin::OUTSIDE, &[1]),
        curve(ModelInk::Visible, arc, CurveOrigin::INSIDE, &[]),
    ];
    front[2].id = None;
    let cut = vec![
        curve(ModelInk::Cut, ellipse, 0, &[0]),
        curve(ModelInk::Cut, bezier, 0, &[0]),
    ];
    let at_mark = vec![curve(ModelInk::Visible, line, CurveOrigin::RIGHT, &[1])];
    let view = |side: &str, at, cut, curves, hatches| ModelView {
        side: side.into(),
        mark: None,
        at,
        scale: 2.0,
        bounds: drift_core::Bounds {
            min: v(-50.0, -10.0),
            max: v(50.0, 10.0),
        },
        cut,
        view: None,
        curves,
        hatches,
    };
    let mut first = view("front", v(0.0, 0.0), None, front, vec![]);
    first.view = doc.views().map(|(id, _)| id).next();
    let piece = |fill| ModelHatch {
        fill,
        boundary: vec![0, 1],
    };
    let fill = doc.fills().map(|(id, _)| id).next();
    let pieces = vec![piece(fill), piece(None)];
    let second = view("section_front", v(140.0, 0.0), Some(-2.5), cut, pieces);
    // One at a mark: the second way of one the drawing has, which stood elsewhere then.
    let mut third = view(drift_core::MARK_SIDE, v(300.0, 0.0), None, at_mark, vec![]);
    let mark = (doc.annotations().find(|(_, a)| a.set().is_some())).map(|(id, _)| id);
    third.mark = Some(drift_core::MarkCut {
        mark,
        arm: 1,
        line: vec![v(-10.0, 5.0), v(40.0, 5.0), v(40.0, 25.0), v(90.0, 25.0)],
        look: v(0.0, 1.0),
    });
    // And a way of it the file drew nothing for.
    let undrawn = drift_core::MarkCut {
        mark,
        arm: 0,
        line: vec![v(-10.0, 5.0)],
        look: v(-1.0, 0.0),
    };
    let mut brick = Hatch::new("ANSI32");
    brick.scale = 0.5;
    drift_core::ModelSource {
        file: "house.obj".into(),
        hash: 0x1f2e_3d4c_5b6a_7988,
        relative: "models/house.obj".into(),
        camera: "South".into(),
        in_place: true,
        unit_mm: 25.4,
        // (Y up, as OBJ files are.)
        turn: [DVec3::X, DVec3::NEG_Z, DVec3::Y],
        middle: DVec3::new(1.0, 2.0, 3.0),
        off: DVec3::new(0.0, 0.25, 0.0),
        size: DVec3::new(100.0, 60.0, 20.0),
        first_angle: true,
        hidden: true,
        parts: vec!["Wall".into(), "Roof".into(), "Site".into()],
        left_out: ["Site".to_owned()].into(),
        hatches: [("Brick".to_owned(), brick)].into(),
        views: vec![first, second, third],
        undrawn: vec![undrawn],
    }
}

/// The dimensions of the first array's two rows (54.15).
fn row_dimensions(array: drift_core::ArrayId) -> [drift_core::PropertyDim; 2] {
    [(false, -60.0), (true, 75.5)].map(|(across, out)| drift_core::PropertyDim {
        target: drift_core::PropertyRef::ArrayRow { array, across },
        seg: 0,
        along: 0.4,
        out,
    })
}

/// The dimension of the second array's angle (54.18).
fn ring_dimension(array: drift_core::ArrayId) -> drift_core::PropertyDim {
    drift_core::PropertyDim {
        target: drift_core::PropertyRef::ArrayAngle(array),
        seg: 0,
        along: 0.25,
        out: 900.0,
    }
}

/// A second direction for the first array (54.14): two rows over a length, at an angle from
/// an expression, a place of the second left empty.
fn add_grid(doc: &mut Document) {
    let (id, mut a) = doc.arrays().next().map(|(id, a)| (id, a.clone())).unwrap();
    if let drift_core::ArrayLayout::Linear { across, .. } = &mut a.layout {
        *across = Some(drift_core::Across {
            angle: drift_core::Amount {
                value: -75.0,
                expr: Some("-25 * 3".into()),
            },
            sizing: drift_core::Sizing::Length {
                count: 2.0.into(),
                length: 700.0.into(),
            },
            clear: false,
        });
    }
    a.skip.insert(drift_core::arrays::place_at(1, 1));
    doc.set_array(id, a).unwrap();
    for dim in row_dimensions(id) {
        doc.add_property_dim(dim).unwrap();
    }
    // (54.16) The ring's center is the center of the row's circle.
    let center = (doc.array(id).unwrap().source.iter())
        .find_map(|c| match doc.get(*c)?.kind {
            drift_core::EntityKind::Circle { center, .. } => Some(center),
            _ => None,
        })
        .unwrap();
    let (ring, mut a) = (doc.arrays().nth(1))
        .map(|(id, a)| (id, a.clone()))
        .unwrap();
    a.ties.center = Some(center);
    doc.set_array(ring, a).unwrap();
    doc.add_property_dim(ring_dimension(ring)).unwrap();
    drift_geom::arrays::regenerate(doc);
}

/// The angles about a point of a drawing, with their values (0 for one only measured).
fn point_angles(doc: &Document) -> Vec<f64> {
    let own = doc
        .constraints()
        .map(|(_, c)| (c, c.value().unwrap_or(0.0)));
    let all = own.chain(doc.measurements().map(|(_, c)| (c, 0.0)));
    let all = all.filter(|(c, _)| matches!(c, Constraint::PointAngle { .. }));
    all.map(|(_, degrees)| degrees).collect()
}

/// Keynotes (54.10): one in a group, and one with no text.
fn fixture_keynotes() -> [drift_core::Keynote; 2] {
    let keynote = |key: &str, text: &str, group: &str| drift_core::Keynote {
        key: key.into(),
        text: text.into(),
        group: group.into(),
    };
    [
        keynote("09 29 00.A1", "5/8\" type X gypsum board", "Gypsum board"),
        keynote("K2", "", ""),
    ]
}

/// A note that writes keynote `id` (54.10).
fn fixture_keynote_note(id: drift_core::KeynoteId) -> drift_core::SheetAnnotation {
    let mut a = drift_core::SheetAnnotation::note("{keynote}", DVec2::new(100.0, 80.0));
    if let drift_core::SheetAnnotation::Note { keynote, .. } = &mut a {
        *keynote = Some(id);
    }
    a
}

/// A list of all the keynotes (54.10).
fn fixture_keynote_list() -> drift_core::PaperTable {
    let source = drift_core::TableSource::Keynotes;
    drift_core::PaperTable {
        shows: drift_core::Shows::All,
        ..drift_core::PaperTable::new(source, DVec2::new(20.0, 60.0))
    }
}

/// What legends say of a hatch, a fill, a line type and a layer (54.11).
fn fixture_legend_words() -> Vec<(drift_core::LegendKey, String)> {
    use drift_core::{LegendInk, LegendKey};
    let on = drift_core::LayerId::DEFAULT;
    let hatch = LegendKey::Hatch {
        pattern: "ansi31".into(),
        background: Some(drift_core::Rgb([240, 230, 210])),
        ink: LegendInk::Own(drift_core::Rgb([120, 90, 60])),
    };
    let solid = LegendKey::Solid {
        opacity: 35,
        ink: LegendInk::Layer(on),
    };
    let dashed = LegendKey::LineType(drift_core::LineType::Dashed);
    [
        (hatch, "Brick, existing"),
        (solid, "New wall"),
        (dashed, "Overhead"),
        (LegendKey::Layer(on), "As built"),
    ]
    .map(|(k, t)| (k, t.to_owned()))
    .to_vec()
}

/// A legend of the line types of every sheet (54.11).
fn fixture_legend() -> drift_core::PaperTable {
    use drift_core::{LegendKey::LineType, LineType as T};
    let source = drift_core::TableSource::LineTypes;
    drift_core::PaperTable {
        shows: drift_core::Shows::Sheets,
        legend: drift_core::LegendSet {
            order: vec![LineType(T::Hidden), LineType(T::Continuous)],
            hidden: vec![LineType(T::Phantom)],
        },
        ..drift_core::PaperTable::new(source, DVec2::new(300.0, 120.0))
    }
}

/// What the notes of 54.9 say.
const RICH: &str = "Oak floor\nSee DETAIL 4";

/// How they are set.
fn fixture_rich() -> drift_core::NoteStyle {
    drift_core::NoteStyle {
        font: Some(drift_core::TextFont::Mono),
        underline: true,
        spacing: Some(1.25),
        list: drift_core::NoteList::Numbers,
        angle: 30.0,
        runs: vec![drift_core::NoteRun {
            at: 14,
            len: 6,
            bold: Some(true),
            italic: Some(true),
            underline: Some(false),
        }],
        ..Default::default()
    }
}

/// A style for notes, with all of it that a style has (54.9).
fn fixture_note_style() -> drift_core::NamedStyle {
    drift_core::NamedStyle {
        name: "Specifications".into(),
        look: Default::default(),
        note: Some(fixture_rich().shared()),
    }
}

/// How the drawing's dimensions are drawn (54.8).
fn fixture_drafting() -> drift_core::StyleOverride {
    drift_core::StyleOverride {
        text_at: Some(drift_core::DimTextAt::Below),
        line_weight: Some(LineWeight(25)),
        extensions: Some(drift_core::ExtensionLines::End),
        extension_length: Some(6.0),
        text_mask: Some(false),
        ..Default::default()
    }
}

/// A named style with them all, set otherwise (54.8).
fn fixture_graphics() -> drift_core::NamedStyle {
    drift_core::NamedStyle {
        name: "Site sizes".into(),
        look: drift_core::StyleOverride {
            text_at: Some(drift_core::DimTextAt::InLine),
            line_weight: Some(LineWeight(35)),
            extensions: Some(drift_core::ExtensionLines::Start),
            extension_length: Some(0.0),
            text_mask: Some(true),
            ..Default::default()
        },
        note: None,
    }
}

/// Two rooms (54.7): one by walls, and one with no number by drawn lines too.
fn fixture_rooms() -> [drift_core::Room; 2] {
    let room = |name: &str, number: &str, at, lines| drift_core::Room {
        name: name.into(),
        number: number.into(),
        at,
        lines,
    };
    [
        room("Kitchen", "1.04", DVec2::new(1000.0, 1000.0), false),
        room("Dining", "", DVec2::new(2500.0, 1000.0), true),
    ]
}

/// A tag on the first room (54.7).
fn fixture_room_tag(doc: &Document, port: drift_core::PortId) -> drift_core::SheetAnnotation {
    let (id, room) = doc.rooms().next().unwrap();
    let text = "{room_number} {room}\n{area}";
    let mut a = drift_core::SheetAnnotation::note(text, DVec2::new(240.0, 240.0));
    if let drift_core::SheetAnnotation::Note { leaders, .. } = &mut a {
        leaders.push(drift_core::SheetLeader {
            host: Some(drift_core::TagHost::Room(id)),
            spot: Some(room.at),
            ..drift_core::SheetLeader::through(port, drift_core::Anchor::Free(room.at))
        });
    }
    a
}

/// A schedule of the rooms' areas (54.7).
fn fixture_areas() -> drift_core::PaperTable {
    let source = drift_core::TableSource::Areas;
    drift_core::PaperTable::new(source, DVec2::new(300.0, 45.0))
}

/// What the plan hides, and has look its own way (54.6): a text and a mark, and a line.
fn fixture_things(
    doc: &Document,
) -> (
    std::collections::BTreeSet<drift_core::ViewThing>,
    std::collections::BTreeMap<drift_core::ViewThing, drift_core::LayerLook>,
) {
    use drift_core::{AnnotationRef, ViewThing};
    let text = doc.texts().next().unwrap().0;
    let mark = doc.annotations().next().unwrap().0;
    let is_line = |e: &drift_core::Entity| matches!(e.kind, drift_core::EntityKind::Line { .. });
    let line = doc.iter().find(|(_, e)| is_line(e)).unwrap().0;
    let look = drift_core::LayerLook {
        color: Some(Rgb([0, 150, 0])),
        weight: Some(LineWeight(70)),
        line_type: Some(drift_core::LineType::Dashed),
        halftone: true,
    };
    let mark = ViewThing::Mark(AnnotationRef::Annotation(mark));
    (
        [ViewThing::Text(text), mark].into(),
        [(ViewThing::Curve(line), look)].into(),
    )
}

/// Arrays (54.5): a line and a circle in a row that fills its length, a place left empty; and
/// the first block copy round a center, its count from an expression. Their copies are made.
fn add_arrays(doc: &mut Document) {
    use drift_core::{Amount, Array, ArrayBase, ArrayLayout, ArrayMade, Sizing};
    let a = doc.add_point(DVec2::new(20000.0, 0.0));
    let b = doc.add_point(DVec2::new(20100.0, 0.0));
    let center = doc.add_point(DVec2::new(20050.0, 80.0));
    let curve = line(doc, a, b);
    let circle = doc.add_circle(center, 20.0).unwrap();
    let array = |source, blocks, layout, base| Array {
        source,
        blocks,
        layout,
        base,
        ties: Default::default(),
        skip: Default::default(),
        made: ArrayMade::default(),
    };
    let mut row = array(
        vec![curve, circle],
        Vec::new(),
        ArrayLayout::Linear {
            direction: 90.0.into(),
            sizing: Sizing::Fill {
                most: 400.0.into(),
                length: 1500.0.into(),
            },
            clear: true,
            across: None,
        },
        ArrayBase::Point(b),
    );
    row.skip.insert(2);
    doc.add_array(row).unwrap();
    let (chair, at) = doc.instances().next().map(|(id, i)| (id, *i)).unwrap();
    let ring = ArrayLayout::Circular {
        center: [(at.at.x + 20000.0).into(), at.at.y.into()],
        count: Amount {
            value: 4.0,
            expr: Some("2 * 2".into()),
        },
        angle: 360.0.into(),
    };
    let ring = array(
        Vec::new(),
        vec![chair],
        ring,
        ArrayBase::Middle(DVec2::new(5.0, 0.0)),
    );
    doc.add_array(ring).unwrap();
    drift_geom::arrays::regenerate(doc);
}

/// The first placement of `view`.
fn placement(doc: &Document, view: drift_core::ViewId) -> Option<drift_core::PortId> {
    let (sheet, k) = doc.placements(view).next()?;
    doc.sheet(sheet)?.viewports[k].id
}

/// The marks of the model as they are from 54.4: a section left out below the plan's scale,
/// and an elevation whose third way names a placement.
fn say_more(doc: &Document, marks: &mut [Annotation]) {
    let (plan, view) = doc.views().next().unwrap();
    for a in marks {
        match a {
            Annotation::Section { set, .. } => {
                set.coarsest = Some(view.scale);
                set.note = "TYP".into();
            }
            Annotation::Elevation { more, .. } => more[1].port = placement(doc, plan),
            _ => {}
        }
    }
}

/// How long the leader of detail `id`'s bubble is, and what its callout says (54.4).
fn fixture_callout(doc: &Document, id: drift_core::ViewId) -> (f64, drift_core::MarkSet) {
    let set = drift_core::MarkSet {
        port: placement(doc, id),
        coarsest: Some(doc.views().next().unwrap().1.scale),
        note: "SIM".into(),
    };
    (12.0, set)
}

/// The view a sheet's note reads (54.4).
fn view_read(a: &drift_core::SheetAnnotation) -> Option<drift_core::ViewRef> {
    match a {
        drift_core::SheetAnnotation::Note { reads, .. } => *reads,
        _ => None,
    }
}

/// All that `plan` has but its construction, which is left to each view (54.3).
fn fixture_view_template(plan: &drift_core::View) -> drift_core::ViewTemplate {
    drift_core::ViewTemplate {
        dimensions: Some(plan.dimensions),
        notes: Some(plan.notes),
        construction: None,
        ..drift_core::ViewTemplate::of("Plans", plan, plan.scale)
    }
}

/// The drawing's own fields (54.2).
fn fixture_fields() -> Vec<drift_core::CustomField> {
    let field = |name: &str, value: &str| drift_core::CustomField {
        name: name.into(),
        value: value.into(),
    };
    vec![field("Phase", "2"), field("Consultant", "")]
}

/// The door's mark, in a ring with a line to the middle of the door (54.1).
fn fixture_tag(doc: &Document, port: drift_core::PortId) -> drift_core::SheetAnnotation {
    let door = doc.openings().next().unwrap().0;
    let to = drift_core::Anchor::Free(doc.opening_middle(door).unwrap());
    let mut a = drift_core::SheetAnnotation::note("{mark}", DVec2::new(250.0, 250.0));
    if let drift_core::SheetAnnotation::Note { leaders, style, .. } = &mut a {
        style.frame = drift_core::NoteFrame::Circle;
        leaders.push(drift_core::SheetLeader {
            host: Some(drift_core::TagHost::Opening(door)),
            ..drift_core::SheetLeader::through(port, to)
        });
    }
    a
}

/// A linked view (54) from an elevation mark: a link to each kind of source, one of them made
/// by the view's range, and a line drawn on a guide.
fn add_linked_view(doc: &mut Document) {
    use drift_core::{EntityKind, Link, LinkSource, LinkedView, ViewPlace, ViewRange};
    use drift_geom::links::{Names, point_source, regenerate};
    let mark = doc
        .add_annotation(Annotation::Elevation {
            set: Default::default(),
            at: DVec2::new(7000.0, -1000.0),
            angle: 90.0,
            more: Default::default(),
            label: "1".into(),
            sheet: String::new(),
            view: None,
        })
        .unwrap();
    let view = doc
        .add_linked_view(LinkedView {
            from: ViewPlace::new(DVec2::new(7000.0, -1000.0), DVec2::X).unwrap(),
            to: ViewPlace::new(DVec2::new(7000.0, -9000.0), DVec2::X).unwrap(),
            reach: [-500.0, 3000.0],
            mark: Some(mark),
            range: ViewRange {
                near: 0.0,
                depth: 5000.0,
                crop: [-500.0, 9000.0],
            },
            auto: true,
        })
        .unwrap();
    let names = Names::of(doc);
    // The first point of a wall's, then an offset's, with a name of the kind asked for.
    let first = |points: Vec<EntityId>, kind: fn(&LinkSource) -> bool| {
        let mut sources = points.iter().filter_map(|p| point_source(doc, &names, *p));
        sources.find(kind).unwrap()
    };
    let corners = || {
        doc.walls()
            .flat_map(|(_, w)| w.made.points.values().copied())
    };
    let vertices = doc
        .offsets()
        .flat_map(|(_, o)| o.made.points.values().copied());
    let circle = doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Circle { .. }))
        .unwrap()
        .0;
    let end = doc.iter().find(|(_, e)| e.kind.is_point()).unwrap().0;
    let sources = [
        LinkSource::Point(end),
        first(corners().collect(), |s| {
            matches!(s, LinkSource::Jamb { .. })
        }),
        first(corners().collect(), |s| matches!(s, LinkSource::Corner(_))),
        LinkSource::Edge {
            curve: circle,
            right: true,
        },
        first(vertices.collect(), |s| {
            matches!(s, LinkSource::OffsetVertex { .. })
        }),
    ];
    let links: Vec<_> = sources
        .into_iter()
        .enumerate()
        .map(|(i, source)| {
            let auto = i == 2;
            let link = Link {
                auto,
                ..Link::new(view, source)
            };
            doc.add_link(link).unwrap()
        })
        .collect();
    regenerate(doc);
    let guide = doc.link(links[1]).unwrap().made.unwrap();
    let on = doc.point(guide.a).unwrap();
    let a = doc.add_point(on + DVec2::new(0.0, 600.0));
    let b = doc.add_point(on + DVec2::new(0.0, 2600.0));
    let drawn = line(doc, a, b);
    doc.add_constraint(Constraint::Collinear {
        a: guide.line,
        b: drawn,
    })
    .unwrap();
}

fn fixture_clouds(
    port: Option<drift_core::PortId>,
    issue: drift_core::IssueId,
) -> [drift_core::SheetAnnotation; 2] {
    let ring = |x: f64, y: f64, w: f64, h: f64| {
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        corners.map(DVec2::from).to_vec()
    };
    [
        drift_core::RevisionCloud {
            ring: ring(100.0, 200.0, 900.0, 600.0),
            port,
            issue: Some(issue),
            tag: Some(DVec2::new(40.0, 25.5)),
            arc: 6.0,
        },
        drift_core::RevisionCloud {
            ring: ring(330.0, 40.0, 40.0, 25.0),
            port: None,
            issue: None,
            tag: None,
            arc: 8.0,
        },
    ]
    .map(drift_core::SheetAnnotation::Cloud)
}

fn fixture_issues() -> [drift_core::Issue; 2] {
    [
        drift_core::Issue {
            rev: "A".into(),
            date: "2026-12-01".into(),
            description: "First issue".into(),
            by: "CL".into(),
            to: "Client".into(),
            issued: true,
            clouds: drift_core::CloudShow::TagOnly,
        },
        drift_core::Issue {
            rev: "B".into(),
            date: "2026-12-23".into(),
            description: "For permit".into(),
            ..Default::default()
        },
    ]
}

/// A sheet index (53) with a heading, a title and a text height of its own, and a
/// consultant's sheet typed after the drawing's.
fn fixture_schedule() -> drift_core::PaperTable {
    let source = drift_core::TableSource::Openings;
    let mut t = drift_core::PaperTable::new(source, DVec2::new(300.0, 60.0));
    t.show_openings(drift_core::OpeningsShown::Doors);
    t.each = true;
    t
}

fn fixture_table() -> drift_core::PaperTable {
    let source = drift_core::TableSource::Sheets;
    let mut t = drift_core::PaperTable::new(source, DVec2::new(300.0, 90.0));
    t.set_title("Drawing list");
    t.set_heading(1, "Drawing");
    t.set_width(1, 55.0);
    t.text_height = Some(2.0);
    t.insert_row(0);
    t.set_cell(0, 0, "S-101");
    t.set_cell(0, 1, "Foundations");
    t
}

/// A small title block template (50.5): a strip with a rule across it, the title stretching
/// with it, and a cell for the number at the right, shown on paper wide enough.
fn fixture_template() -> drift_core::TitleBlockTemplate {
    use drift_core::{
        Pin, RevisionTable, Rgb, TemplateBorder, TemplateDraw, TemplateItem, TextAlign, TextLook,
    };
    drift_core::TitleBlockTemplate {
        name: "Fixture block".into(),
        border: Some(TemplateBorder {
            left: 15.0,
            margin: 10.0,
            marks: false,
            pen: 0.25,
            color: Some(Rgb([0x11, 0x11, 0x14])),
        }),
        size: DVec2::new(390.0, 24.0),
        stretch: true,
        items: vec![
            TemplateItem::new(TemplateDraw::Line {
                a: DVec2::new(0.0, 24.0),
                b: DVec2::new(390.0, 24.0),
                pen: 0.6,
                color: None,
            })
            .pinned(Pin::Stretch),
            TemplateItem::new(TemplateDraw::Text {
                at: DVec2::new(4.0, 9.0),
                height: 5.0,
                align: TextAlign::Left,
                look: TextLook {
                    bold: true,
                    caps: false,
                    tracking: 0.0,
                    color: None,
                },
                width: Some(300.0),
                text: "{company|Untitled} {title}".into(),
            })
            .pinned(Pin::Stretch),
            TemplateItem::new(TemplateDraw::Cell {
                min: DVec2::new(330.0, 0.0),
                max: DVec2::new(390.0, 12.0),
                label: "Drawing number".into(),
                value: "{number}".into(),
                size: 3.0,
            })
            .pinned(Pin::Right)
            .from_width(200.0),
        ],
        revisions: RevisionTable::Hairline,
    }
}

/// 50.5: a template whose fallback an older build changed (rule 3: that build chose another
/// title block) is let go, and the sheet keeps the title block chosen.
#[test]
fn a_template_an_older_build_replaced_is_let_go() {
    let text = save(&fixture_drawing(), &fixture_meta());
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["sheets"][0]["title_block"], "none");
    assert_eq!(json["sheets"][0]["template"]["name"], "Fixture block");
    let (doc, _) = drift_io::load(&json.to_string()).unwrap();
    assert!(doc.sheets().next().unwrap().1.template().is_some());
    json["sheets"][0]["title_block"] = "iso".into();
    let (doc, _) = drift_io::load(&json.to_string()).unwrap();
    let sheet = doc.sheets().next().unwrap().1;
    assert_eq!(sheet.title_block, drift_core::TitleBlock::Iso);
    assert!(sheet.template.is_none());
    // (And the master it followed, which has that block still.)
    assert_eq!(sheet.master, None);
    let again: serde_json::Value = serde_json::from_str(&save(&doc, &fixture_meta())).unwrap();
    assert!(!again["sheets"].to_string().contains("Fixture block"));
    let masters = doc.sheet_masters().values();
    let blocks: Vec<_> = masters
        .map(|m| m.template.as_ref().unwrap().name.as_str())
        .collect();
    assert_eq!(blocks, ["Fixture block"]);
}

/// A counter top 600 by 400 filled with paper, and a stool's round seat under it, filled
/// with paper beneath it (49.4).
fn tucked_counter() -> drift_core::Block {
    let c = [(0.0, 0.0), (600.0, 0.0), (600.0, 400.0), (0.0, 400.0)].map(DVec2::from);
    let item = |shape, under| drift_core::BlockItem {
        hidden: false,
        shape,
        style: Default::default(),
        appearance: Default::default(),
        under,
    };
    let mut items: Vec<_> = (0..4)
        .map(|k| {
            let line = drift_core::Shape::Line {
                a: c[k],
                b: c[(k + 1) % 4],
            };
            item(line, false)
        })
        .collect();
    let seat = drift_core::Shape::Circle {
        center: DVec2::new(300.0, 0.0),
        radius: 150.0,
    };
    items.push(item(seat, true));
    let mut top = Fill::new(Vec::new(), DVec2::new(300.0, 200.0), FillKind::Paper);
    top.path = Some(drift_core::blocks::SHAPE_FILL);
    let mut seat = Fill::new(Vec::new(), DVec2::new(300.0, -100.0), FillKind::Paper);
    seat.under = true;
    drift_core::Block {
        name: "Counter".into(),
        items,
        fills: vec![seat, top],
        ..Default::default()
    }
}

/// How far apart two points are.
fn distance(doc: &Document, a: EntityId, b: EntityId) -> f64 {
    doc.point(a).unwrap().distance(doc.point(b).unwrap())
}

/// The sheet's own annotations (45): a dimension of the room's width through the plan's
/// viewport, with a suffix and its own text height, and a framed, bold note with a leader to
/// a wall through the viewport and one to a point on the paper. (52) Lines on the paper. (53)
/// The heads, frame and leader settings of #805.
fn add_sheet_annotations(doc: &mut Document, a: EntityId, b: EntityId, wall: EntityId) {
    use drift_core::{
        Anchor, DimNote, LeaderEnd, NoteFrame, NoteStyle, SheetAnnotation, SheetLeader,
        StyleOverride,
    };
    let sheet = doc.sheets().next().expect("the fixture's sheet").0;
    let port = doc.tie_viewport(sheet, 0).expect("its viewport");
    doc.add_sheet_annotation(
        sheet,
        SheetAnnotation::Dimension {
            port,
            measure: Constraint::HorizontalDistance { a, b, value: 0.0 },
            label: Some(DVec2::new(0.0, -8.0)),
            // (50.4) Its label off its line (#780).
            spot: Some(drift_core::LabelSpot {
                at: DVec2::new(-6.0, -4.5),
                leader: true,
            }),
            note: DimNote {
                suffix: "CLEAR".into(),
                ..DimNote::default()
            },
            look: StyleOverride {
                text_height: Some(2.5),
                // (53) A head of its own at each end.
                arrow: Some(drift_core::ArrowStyle::Tick),
                arrow_far: Some(drift_core::ArrowStyle::OpenDot),
                ..StyleOverride::default()
            },
        },
    )
    .unwrap();
    let mut to_wall = SheetLeader::through(
        port,
        Anchor::Curve {
            curve: wall,
            t: 0.25,
        },
    );
    to_wall.leader.end = LeaderEnd::Dot;
    doc.add_sheet_annotation(
        sheet,
        SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "SEE DETAIL 3".into(),
            at: DVec2::new(300.0, 220.0),
            leaders: vec![to_wall, SheetLeader::on_paper(DVec2::new(310.0, 200.0))],
            style: NoteStyle {
                bold: true,
                frame: NoteFrame::Box,
                ..NoteStyle::default()
            },
            look: StyleOverride::default(),
        },
    )
    .unwrap();
    // (52) Linework on the paper: a heavy phantom matchline with an arrowhead at its far
    // end, a dashed red circle, and a quarter arc with a dot at its start (and, 53, a datum
    // triangle at its end).
    use drift_core::{LineType, PaperPen, PaperShape};
    for (shape, pen, ends) in [
        (
            PaperShape::Polyline {
                points: vec![
                    DVec2::new(40.0, 60.0),
                    DVec2::new(40.0, 250.0),
                    DVec2::new(60.0, 250.0),
                ],
                closed: false,
            },
            PaperPen {
                weight: LineWeight(70),
                line_type: LineType::Phantom,
                color: None,
            },
            [LeaderEnd::None, LeaderEnd::Arrow],
        ),
        (
            PaperShape::Circle {
                center: DVec2::new(320.0, 90.0),
                radius: 12.5,
            },
            PaperPen {
                line_type: LineType::Dashed,
                color: Some(Rgb([0xc0, 0x20, 0x20])),
                ..PaperPen::default()
            },
            [LeaderEnd::None; 2],
        ),
        (
            PaperShape::Arc {
                center: DVec2::new(100.0, 40.0),
                radius: 20.0,
                from: 0.0,
                to: 1.5,
            },
            PaperPen::default(),
            [LeaderEnd::Dot, LeaderEnd::Triangle],
        ),
    ] {
        doc.add_sheet_annotation(sheet, SheetAnnotation::Line { shape, pen, ends })
            .unwrap();
    }
    // (53) A delta, its leader ending in a box of its own size at the last line's middle.
    let mut delta = SheetLeader::on_paper(DVec2::new(250.0, 40.0));
    delta.leader.end = LeaderEnd::Box;
    delta.leader.size = Some(4.0);
    delta.leader.attach = drift_core::Attach::Bottom;
    doc.add_sheet_annotation(
        sheet,
        SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "2".into(),
            at: DVec2::new(270.0, 50.0),
            leaders: vec![delta],
            style: NoteStyle {
                frame: NoteFrame::Triangle,
                ..NoteStyle::default()
            },
            look: StyleOverride::default(),
        },
    )
    .unwrap();
}

/// Regions on the sheet's paper (53): a white-out, and a hatched circle with an outline
/// arranged over the matchline.
fn add_sheet_regions(doc: &mut Document) {
    use drift_core::{FillStyle, Hatch, PaperPen, PaperShape, SheetAnnotation};
    let sheet = doc.sheets().next().expect("the fixture's sheet").0;
    let mut add = |shape, fill, outline| {
        let region = SheetAnnotation::Region {
            shape,
            fill,
            outline,
        };
        doc.add_sheet_annotation(sheet, region).unwrap()
    };
    add(
        PaperShape::rectangle(DVec2::new(330.0, 20.0), DVec2::new(380.0, 45.0)),
        FillStyle {
            kind: FillKind::Paper,
            ..FillStyle::default()
        },
        None,
    );
    let circle = add(
        PaperShape::Circle {
            center: DVec2::new(40.0, 150.0),
            radius: 8.0,
        },
        FillStyle {
            kind: FillKind::Hatch(Hatch {
                scale: 0.5,
                origin: DVec2::new(2.0, 3.0),
                ..Hatch::new("ANSI31")
            }),
            color: Some(Rgb([0x20, 0x60, 0xa0])),
            ..FillStyle::default()
        },
        Some(PaperPen::default()),
    );
    let mut s = doc.sheet(sheet).unwrap().clone();
    let mut order = s.drawing_order();
    order.retain(|id| *id != circle);
    order.push(circle);
    s.set_drawing_order(order);
    doc.set_sheet(sheet, s);
}

/// One symbol of each kind on the sheet's paper (53): the scale bar the plan's, the block the
/// chair.
fn add_sheet_symbols(doc: &mut Document) {
    use drift_core::{PaperSymbol, SheetAnnotation};
    let sheet = doc.sheets().next().expect("the fixture's sheet").0;
    let port = doc.tie_viewport(sheet, 0).expect("its viewport");
    let block = doc.block_named("Chair").expect("the chair");
    for (what, at, angle) in [
        (
            PaperSymbol::NorthArrow { size: 15.0 },
            DVec2::new(395.0, 275.0),
            30.0,
        ),
        (
            PaperSymbol::ScaleBar { port, length: 60.0 },
            DVec2::new(150.0, 60.0),
            0.0,
        ),
        (
            PaperSymbol::BreakLine { length: 42.0 },
            DVec2::new(20.0, 200.0),
            90.0,
        ),
        (
            PaperSymbol::Block { block, scale: 0.05 },
            DVec2::new(360.0, 240.0),
            0.0,
        ),
    ] {
        doc.add_sheet_annotation(sheet, SheetAnnotation::Symbol { what, at, angle })
            .unwrap();
    }
}

/// Offsets (44.1): a 400 × 300 rectangle offset 50 outward, its distance dimension shown,
/// and a circle of radius 150 offset 25 inward, clear of the rest, with their pieces made.
fn add_offsets(doc: &mut Document) {
    use drift_core::{Offset, PropertyDim, PropertyRef, Side};
    let p = |doc: &mut Document, x: f64, y: f64| doc.add_point(DVec2::new(14000.0 + x, y));
    let corners = [
        p(doc, 0.0, 0.0),
        p(doc, 400.0, 0.0),
        p(doc, 400.0, 300.0),
        p(doc, 0.0, 300.0),
    ];
    let sides: Vec<EntityId> = (0..4)
        .map(|i| line(doc, corners[i], corners[(i + 1) % 4]))
        .collect();
    // Counter-clockwise: outward is to the right of travel.
    let rect = doc
        .add_offset(Offset::new(sides, Side::Right, 50.0))
        .unwrap();
    doc.add_property_dim(PropertyDim {
        target: PropertyRef::OffsetDistance(rect),
        seg: 0,
        along: 0.5,
        out: 0.0,
    })
    .unwrap();
    let centre = p(doc, 1000.0, 150.0);
    let circle = doc.add_circle(centre, 150.0).unwrap();
    doc.add_offset(Offset::new(vec![circle], Side::Right, 25.0))
        .unwrap();
    drift_geom::offsets::regenerate(doc);
}

/// Walls (42.1): an L, a T, an X, a curved wall and a thickness dimension, on the walls
/// layer, clear of the rest, with their faces made.
fn add_walls(doc: &mut Document, layer: drift_core::LayerId) {
    use drift_core::{LineKind, Path, PropertyDim, PropertyRef, Wall};
    let p = |doc: &mut Document, x: f64, y: f64| doc.add_point(DVec2::new(8000.0 + x, y));
    let run = |doc: &mut Document, pts: &[EntityId], t: f64| {
        let curves: Vec<EntityId> = pts
            .windows(2)
            .map(|w| {
                let l = doc.add_line(w[0], w[1]).unwrap();
                doc.set_style(l, LineKind::Construction);
                l
            })
            .collect();
        let path = doc
            .add_path(Path {
                curves,
                closed: false,
            })
            .unwrap();
        doc.add_wall(Wall::new(path, t, layer)).unwrap()
    };
    // An L.
    let (a, b, c) = (
        p(doc, 0.0, 0.0),
        p(doc, 4000.0, 0.0),
        p(doc, 4000.0, 3000.0),
    );
    let l = run(doc, &[a, b, c], 200.0);
    // A T on its first segment.
    let (d, e) = (p(doc, 2000.0, 0.0), p(doc, 2000.0, 2500.0));
    let t = run(doc, &[e, d], 100.0);
    let mut tw = doc.wall(t).unwrap().clone();
    tw.ends[1].tee = Some((l, 0));
    doc.set_wall(t, tw).unwrap();
    // An X across the T's branch.
    let (f, g) = (p(doc, 1000.0, 1500.0), p(doc, 3000.0, 1500.0));
    run(doc, &[f, g], 100.0);
    // A curved wall: a half circle, hatched, justified to its left face.
    let (h, k, centre) = (
        p(doc, 6000.0, 0.0),
        p(doc, 8000.0, 0.0),
        p(doc, 7000.0, 0.0),
    );
    let arc = doc.add_arc(centre, k, h).unwrap();
    doc.set_style(arc, LineKind::Construction);
    let path = doc
        .add_path(Path {
            curves: vec![arc],
            closed: false,
        })
        .unwrap();
    let mut curved = Wall::new(path, 150.0, layer);
    curved.justify = drift_core::Justify::Left;
    curved.poche = Some(drift_core::FillStyle::default());
    doc.add_wall(curved).unwrap();
    doc.add_property_dim(PropertyDim {
        target: PropertyRef::WallThickness(l),
        seg: 0,
        along: 0.25,
        out: 600.0,
    })
    .unwrap();
    let curved = doc.walls().map(|(id, _)| id).max().unwrap();
    add_openings(doc, l, curved);
    drift_geom::walls::regenerate(doc);
    // A dimension across the door's jambs (51.1): driving, it holds the door's width (#777).
    let [a, b] = door_jamb_corners(doc)[..] else {
        panic!("the door's jambs");
    };
    let value = doc.openings().next().unwrap().1.width;
    let width = doc
        .add_constraint(Constraint::Distance { a, b, value })
        .unwrap();
    doc.set_placement(width, DVec2::new(-8.0, 0.0)).unwrap();
}

/// The corners of the door's two jambs on its wall's left face: where its cut starts, then
/// where it ends.
fn door_jamb_corners(doc: &Document) -> Vec<EntityId> {
    use drift_core::{CornerKey, Station};
    let door = doc.openings().next().unwrap().0;
    let mut found: Vec<(u8, EntityId)> = doc
        .walls()
        .flat_map(|(_, w)| w.made.points.iter())
        .filter_map(|(k, e)| match k {
            CornerKey::Own(end, ccw) => match end.at {
                Station::Jamb(o, n) if o == door && (n == 1) == *ccw => Some((n, *e)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, e)| e).collect()
}

/// Openings (42.2): a door in the L's second segment, centred, with a leaf and a swing as its
/// symbol; a cased opening (a plain cut) in the curved wall, 800 from its end.
fn add_openings(doc: &mut Document, l: drift_core::WallId, curved: drift_core::WallId) {
    use drift_core::{Hand, Opening, OpeningAt, SegEnd, Shape, Symbol, WallFace};
    let inch = 25.4;
    let mut door = Opening::new(l, 1, 38.0 * inch);
    door.leaf = 36.0 * inch;
    door.height = 82.5 * inch;
    door.symbol = Symbol::Library {
        family: "door.single".into(),
        type_name: "3′0″ × 6′8″".into(),
    };
    door.hand = Hand::Right;
    door.facing = WallFace::Left;
    // Its jamb's depth set by hand (47.1); its face width left to the default.
    door.jamb_depth = Some(5.5 * inch);
    let d = doc.add_opening(door.clone()).unwrap();
    let mut cased = Opening::new(curved, 0, 900.0);
    cased.at = OpeningAt::From {
        end: SegEnd::End,
        offset: 800.0,
        expr: None,
    };
    doc.add_opening(cased).unwrap();
    // The door's symbol: its leaf and swing, in its frame.
    let wall = doc.wall(l).unwrap().clone();
    let (segs, ..) = drift_geom::walls::regen::centreline(doc, &wall).unwrap();
    let frame = drift_geom::walls::Frame::of(
        &segs[1],
        wall.offsets(),
        door.span_on(segs[1].length()),
        door.hand,
        door.facing,
    )
    .unwrap();
    let f = inch;
    let leaf = 36.0 * inch;
    let items: Vec<(Shape, drift_core::Appearance)> = [
        Shape::Line {
            a: DVec2::new(f, 0.0),
            b: DVec2::new(f, -leaf),
        },
        Shape::Arc {
            center: DVec2::new(f, 0.0),
            radius: leaf,
            start: -std::f64::consts::FRAC_PI_2,
            sweep: std::f64::consts::FRAC_PI_2,
        },
    ]
    .iter()
    .filter_map(|s| Some((frame.shape(s)?, drift_core::Appearance::default())))
    .collect();
    drift_geom::walls::write_symbol(doc, d, &items, wall.layer);
}

/// A wall's end that stopped on a sketch line (#313), which files before 51 could have: read
/// without it, said, and not written again.
#[test]
fn a_wall_end_that_stopped_on_a_line_is_let_go() {
    let old = std::fs::read_to_string(fixtures_dir().join("v42.1.drift")).unwrap();
    let id = r#"{"id":"w3","centre":"p17","thickness":100.0,"#;
    assert!(old.contains(id));
    let old = old.replace(id, &format!(r#"{id}"start":{{"against":"e1"}},"#));
    let (doc, meta, notes) = drift_io::load_with_notes(&old).unwrap();
    assert_eq!(
        notes,
        ["a wall end's stop on a sketch line (the end is square now)"]
    );
    let (_, w) = doc.walls().nth(2).unwrap();
    assert_eq!(w.ends[0], drift_core::WallEnd::default());
    let saved = save(&doc, &meta);
    assert!(!saved.contains("against"));
    assert!(drift_io::load_with_notes(&saved).unwrap().2.is_empty());
}

#[test]
fn blocks_from_before_dimensions_on_copies_open_as_they_were() {
    // A v48 file: its block's curves are known by their places, nothing is measured on its
    // copy, and once something is, the file says so and opens again.
    let text = r#"{
  "format": "drift",
  "version": 48,
  "reader": 48,
  "meta": {"units":"mm"},
  "entities": [],
  "blocks": [
    {"id":"b1","name":"Bar","items":[{"type":"line","a":[0.0,0.0],"b":[10.0,0.0]}]}
  ],
  "instances": [
    {"id":"i2","block":"b1","at":[5.0,5.0]}
  ]
}"#;
    let (mut doc, _) = drift_io::load(text).unwrap();
    let (block, copy) = (
        doc.blocks().next().unwrap().0,
        doc.instances().next().unwrap().0,
    );
    assert!(doc.block(block).unwrap().curve_ids.is_empty());
    assert!(doc.block_refs_in_use().is_empty());
    let saved = drift_io::save(&doc, &Default::default());
    assert!(
        saved.contains(&format!(r#""version": {FORMAT_VERSION}"#))
            && !saved.contains("block_points")
    );
    let mut point = |spot| {
        let of = drift_core::BlockRef {
            copy,
            curve: 0,
            spot,
        };
        doc.block_ref(of).unwrap()
    };
    let (a, b) = (
        point(drift_core::BlockSpot::Start),
        point(drift_core::BlockSpot::End),
    );
    doc.add_constraint(Constraint::Distance { a, b, value: 10.0 })
        .unwrap();
    let saved = drift_io::save(&doc, &Default::default());
    assert!(saved.contains("block_points"), "{saved}");
    let (again, _) = drift_io::load(&saved).unwrap();
    assert_eq!(again, doc);
    assert_eq!(again.point(b).unwrap(), DVec2::new(15.0, 5.0));
}

#[test]
fn a_copys_own_points_need_no_curve_and_a_curves_do() {
    let file = |points: &str| {
        format!(
            r#"{{
  "format": "drift",
  "version": 50,
  "reader": 50,
  "meta": {{"units":"mm"}},
  "entities": [],
  "blocks": [
    {{"id":"b1","name":"Bar","items":[{{"type":"line","a":[0.0,0.0],"b":[10.0,0.0]}}]}}
  ],
  "instances": [
    {{"id":"i2","block":"b1","at":[5.0,5.0]}}
  ],
  "block_points": [{points}]
}}"#
        )
    };
    // A box corner and the insertion point, one with a curve that is passed over.
    let text = file(
        r#"{"id":"e3","copy":"i2","spot":"corner3"},{"id":"e4","copy":"i2","curve":0,"spot":"insert"}"#,
    );
    let (mut doc, _) = drift_io::load(&text).unwrap();
    let copy = doc.instances().next().unwrap().0;
    let (a, b) = (EntityId(3), EntityId(4));
    for (id, spot) in [
        (a, drift_core::BlockSpot::Corner3),
        (b, drift_core::BlockSpot::Insert),
    ] {
        assert_eq!(
            doc.block_ref_of(id),
            Some(drift_core::BlockRef::of_copy(copy, spot))
        );
    }
    assert_eq!(doc.point(a).unwrap(), DVec2::new(15.0, 5.0));
    assert_eq!(doc.point(b).unwrap(), DVec2::new(5.0, 5.0));
    doc.add_constraint(Constraint::Distance { a, b, value: 10.0 })
        .unwrap();
    let saved = drift_io::save(&doc, &Default::default());
    assert!(
        saved.contains(r#"{"id":"e4","copy":"i2","spot":"insert"}"#),
        "{saved}"
    );
    let (again, _) = drift_io::load(&saved).unwrap();
    assert_eq!(again, doc);
    // A curve's point with no curve is refused.
    let text = file(r#"{"id":"e3","copy":"i2","spot":"start"}"#);
    assert!(drift_io::load(&text).is_err());
}

#[test]
fn sheets_from_before_views_open_as_they_were() {
    // A v17 sheet: one view written as the sheet's own scale and centre, with dimensions off.
    let text = r#"{
  "format": "drift",
  "version": 17,
  "meta": {"units":"mm"},
  "entities": [],
  "sheets": [
    {"id":"s1","name":"Plate","paper":"A3","scale":2.5,"center":[60.0,40.0],"title_block":"modern","dimensions":false}
  ]
}"#;
    let (doc, _) = drift_io::load(text).unwrap();
    let sheet = doc.sheets().next().unwrap().1;
    let views = doc.placed_views(sheet);
    assert_eq!(views.len(), 1);
    let v = &views[0];
    assert_eq!((v.scale, v.center), (2.5, DVec2::new(60.0, 40.0)));
    assert!(!v.dimensions && v.notes && !v.title);
    // It fills the drawing area, as it did, and is named after its sheet.
    assert_eq!(v.frame.bounds(), drift_draft::sheet::drawing_area(sheet));
    assert_eq!(v.name, "Plate");
    assert_eq!(doc.sheet_scale_text(sheet), "1:2.5");
    // Saved again, it is written as a model view, placed on the sheet.
    let saved = drift_io::save(&doc, &Default::default());
    assert!(
        saved.contains(r#""name":"Plate","scale":2.5,"center":[60.0,40.0],"size":"#),
        "{saved}"
    );
    assert!(saved.contains(r#""viewports":[{"view":"w"#), "{saved}");
    let (again, _) = drift_io::load(&saved).unwrap();
    assert_eq!(again, doc);
}

/// 50.2: limits an older build may have left broken (rule 3) are read as none: a least above
/// the most, a step that isn't above zero, a variable the sketch doesn't have.
#[test]
fn broken_value_limits_are_passed_over() {
    let mut doc = Document::new();
    let (table, _) = parametric_table();
    doc.insert_block(drift_core::BlockId(1), table);
    let mut json: serde_json::Value = serde_json::from_str(&save(&doc, &fixture_meta())).unwrap();
    let block = &mut json["blocks"][0];
    assert_eq!(block["limits"][0]["variable"], "v1");
    block["limits"] = serde_json::json!([
        {"variable": "v1", "min": 900.0, "max": 300.0, "step": -5.0},
        {"variable": "v9", "min": 1.0},
    ]);
    let read = drift_io::load(&json.to_string()).unwrap().0;
    let table = read.block(drift_core::BlockId(1)).unwrap();
    assert!(table.limits.is_empty(), "{:?}", table.limits);
    // Without the field (a file from before it), there are none.
    json["blocks"][0].as_object_mut().unwrap().remove("limits");
    let read = drift_io::load(&json.to_string()).unwrap().0;
    assert!(
        read.block(drift_core::BlockId(1))
            .unwrap()
            .limits
            .is_empty()
    );
}

/// The fixture's categories (54.29): one with a height, which the table is of, its wide
/// type with a height of its own; and one without, which the bench is of, with its own.
fn fixture_categories(doc: &mut Document) {
    use drift_core::{Category, Height};
    let furniture = doc.add_category(Category::new("Furniture", Some(Height::to(750.0))));
    let symbols = doc.add_category(Category::new("Symbols", None));
    let table = doc.block_named("Table").expect("the table");
    let mut block = doc.block(table).expect("the table").clone();
    block.category = Some(furniture);
    if let Some(wide) = block.sets.get_mut(&1) {
        wide.height = Some(Height::to(900.0));
    }
    doc.set_block(table, block);
    let bench = doc.block_named("Bench").expect("the bench");
    let mut block = doc.block(bench).expect("the bench").clone();
    block.category = Some(symbols);
    block.height = Some(Height::between(1400.0, 2100.0));
    doc.set_block(bench, block);
}

/// A sweep (54.31): a casing of two types, the wide one of them round a jamb and the arch it
/// runs into at an angle, clear of the rest, with its lines made. Its path was drawn for it.
fn add_sweep(doc: &mut Document) {
    use drift_core::blocks::ValueSet;
    use drift_core::{Amount, Block, BlockItem, LineKind, Shape, Side, Sweep};
    let v = DVec2::new;
    // A flat back band, and a face lower than it.
    let casing = |face: f64, band: f64| -> Vec<BlockItem> {
        let points = [
            v(0.0, 0.0),
            v(band, 0.0),
            v(band, 20.0),
            v(face, 20.0),
            v(face, 12.0),
            v(0.0, 12.0),
        ];
        let line = |k: usize| BlockItem {
            shape: Shape::Line {
                a: points[k],
                b: points[(k + 1) % points.len()],
            },
            style: LineKind::Solid,
            appearance: Default::default(),
            under: false,
            hidden: false,
        };
        (0..points.len()).map(line).collect()
    };
    let mut block = Block {
        name: "Casing".into(),
        items: casing(45.0, 60.0),
        profile: true,
        ..Block::default()
    };
    let wide = ValueSet {
        name: "Wide".into(),
        items: casing(70.0, 90.0),
        ..ValueSet::default()
    };
    block.sets.insert(1, wide);
    // (Only a block that is a sketch has types.)
    let mut sketch = Document::new();
    let mut corners = Vec::new();
    for item in &block.items {
        if let Shape::Line { a, .. } = item.shape {
            corners.push(sketch.add_point(a));
        }
    }
    for (k, a) in corners.iter().enumerate() {
        sketch
            .add_line(*a, corners[(k + 1) % corners.len()])
            .unwrap();
    }
    block.sketch = Some(sketch.into());
    let profile = doc.add_block(block);
    let [foot, spring, top, center] = [
        v(12000.0, 0.0),
        v(12000.0, 2000.0),
        v(12400.0, 2200.0),
        v(12400.0, 1700.0),
    ]
    .map(|p| doc.add_point(p));
    let jamb = doc.add_line(foot, spring).unwrap();
    let head = doc.add_arc(center, top, spring).unwrap();
    for c in [jamb, head] {
        doc.set_style(c, LineKind::Construction);
    }
    doc.add_sweep(Sweep {
        set: 1,
        reveal: Amount {
            value: 5.0,
            expr: Some("10 / 2".into()),
        },
        flip: true,
        caps: [true, false],
        own_path: true,
        ..Sweep::new(vec![jamb, head], Side::Left, profile)
    })
    .unwrap();
    let report = drift_geom::sweeps::regenerate(doc);
    assert!(report.notices.is_empty(), "{:?}", report.notices);
}
