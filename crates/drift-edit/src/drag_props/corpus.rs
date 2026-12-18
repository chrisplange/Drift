//! The sketch corpus (#187): the solver bar's item 8. Where the heavy matrix and the censuses
//! draw random sketches from one generator (`plan()`: lines and arcs, eleven kinds of
//! relation), this sweeps drawings as people make them: profiles, brackets, linkages, plans
//! with walls and openings, patterns, with every relation and dimension kind, circles and
//! ellipses. The drawings are `scripts/solver-bar/corpus/*.drift`, each built from the Drift
//! script beside it (drift-app's `corpus_build` test builds them and checks they match), plus
//! one real drawing kept as a fixture.
//!
//! **The sweep.** Every point that can still move and every curve with one is dragged along
//! each of [`PATHS`]: four short drags along the axes, four long ones on the diagonals, a full
//! circle about where it began, and one through the middle of its part and back (through
//! whatever folds lie there). The pointer moves a fiftieth of the part's size a frame (a
//! two-hundredth on the short drags), as the select tool's grab makes them, and every frame
//! is judged:
//!
//! | Letter | Check |
//! |---|---|
//! | `R` | **rows met**: an accepted frame leaves a relation or a structural row off |
//! | `S` | **no arc sweep flip**: an arc the drag doesn't hold by a point swept over 90° more or less in one frame (a short arc become a near-full circle with every row still met) |
//! | `W` | **no way-round flip**: a tangency changed side, a signed distance changed sign, or a Parallel, Perpendicular or Angle pair turned round (not by a line it is measured along that was squeezed through no length, or turned end for end and counted as `L`: that flip is the line's) |
//! | `L` | a line the drag doesn't hold by an end turned end for end in one frame (not one squeezed through no length at the pointer's pace: see [`TURNED_PACE`]; with the pointer back where the drag began it came home, and is noted, `homej`) |
//! | `T` | **a stop holds**: in the first frame that went after a refused one, a line the drag doesn't hold by an end points the other way from the last frame that went (both lengths over [`ROUND_SHARE`] of its length as the drag began), at any pace: a stop doesn't lift as the pointer goes on past it (#526) |
//! | `G` | **held radii**: an arc or circle the drag doesn't move grew (more than [`HELD`] of its radius as the drag began) |
//! | `J` | **no jump**: a point, or the radius of a circle the drag moves, moved more than [`JUMP`] (50) times as far as the pointer did since the last accepted frame |
//! | `X` | **the stop rule**: a refused frame changed geometry (a drag that can't go on stops at the last shape that went) |
//! | `C` | the release: the commit was refused, or left a relation off |
//! | `P` | out and back: a path that ends where it began left a point more than [`CREEP`] of the part's size from where it started, its last frame accepted or not (`back y` in the record where the last frame and the release went, `n` where not) |
//! | `H` | **home**: a drag that refused a frame, its path played again and then walked back the same way to where it began, frame by frame, doesn't end within [`CREEP`] of the part's size of its start, or, one path frame short of home, isn't within [`CREEP`] of where the first frame out left it (#526: a stop must not keep a shape the wrong way round as the pointer comes home; the last frame alone passes by the drag's own home rule). Frames refused on the way back beyond those going out are noted (`hback`). A drag that refused no frame comes home by itself: every frame solves from the start, and the frames back are the frames out |
//! | `O` | geometry the dragged part isn't joined to moved |
//!
//! Noted, not judged: an arc the drag holds by a point sweeping over 90° in a frame (`own`:
//! its own end taken round), held radii that shrank (`shrank`: a drag that lands may shrink
//! one), a line squeezed through no length (`thru`), a drag that stopped and went on again
//! (`res`), and the lines the drag doesn't hold by an end that end it pointing the other way
//! from how they began (its end length over [`ROUND_SHARE`] of its start) and that one frame
//! turned the other way round with both lengths over [`ROUND_SHARE`] of it (`mir`, at any
//! pace: not a linkage's arm turned right round frame by frame, nor a line squeezed short).
//!
//! [`corpus_sweep`] prints one `D` line per drag: the record `scripts/solver-bar/corpus.py`
//! runs, judges against `corpus-baseline.txt` and diffs between two builds.
//!
//! ```text
//! python scripts/solver-bar/corpus.py run --out DIR      # all of it, in parallel
//! cargo test --release -p drift-edit --lib drag_props::corpus::corpus_sweep -- --ignored --exact --nocapture
//! ```
//!
//! `CORPUS_SHARD=k/n` runs every n-th target from the k-th; `CORPUS_ONLY=<sketch>`,
//! `CORPUS_TARGET=<e12>` and `CORPUS_PATH=<name>` replay one, and `CORPUS_TRACE` prints its
//! frames. `DRIFT_CORPUS_PRIVATE=<folder>` adds the `.drift` files there as `private-` and
//! eight hex digits of a hash of the file's contents (never by name: the repository is public,
//! and so is every record of them; by contents, so a drawing keeps its number when others
//! come or go, and `diff` of two records compares the same drawing).
//! `CORPUS_PRIVATE_ONLY=1` sweeps those alone.

use std::collections::HashMap;
use std::path::PathBuf;

use drift_core::{Document, EntityKind};
use drift_solver::Definition;

use super::census::env_or;
use super::*;
use crate::editor::ways::{Way, way_round};

/// How many times the pointer's move a frame may move a point. On the long paths, whose
/// frames are a fiftieth of the part's size, that is a point thrown the whole size of its part
/// in one frame; on the short ones, a quarter of it. (`small_drag_is_continuous` and the slow
/// drags of `smooth` allow a hundredfold, in frames half to a tenth as long. Geometry that
/// has to swing, a point on a circle whose pointer crosses the centre, measures up to 46
/// here.) With no excuse for a forced swing: a drag that must fling geometry to go on is
/// listed, and the baseline says so.
const JUMP: f64 = 50.0;

/// How much of its radius as the drag began a held arc or circle may differ by and still be
/// kept: far above what a solve leaves a kept shape off by (`drift_solver::FOLD_MET`, 1e-9),
/// far below anything drawn.
const HELD: f64 = 1e-6;

/// How far, as a share of the part's size, a point may be from where it began after a path
/// that ends where it began (the bar of `drag_out_and_back_does_not_creep`).
const CREEP: f64 = 1e-6;

/// The pointer's move a frame, as a share of the part's size (a quarter of it on the short
/// paths).
const FRAME: f64 = 0.02;

/// A line that points the other way after a frame turned end for end if both lengths are over
/// [`ROUND_SHARE`] of its length as the drag began, and the vector between its ends changed by
/// more than this times the pointer's move. Otherwise it was squeezed through no length at the
/// pointer's own pace, which is the shape going inside out, not a flip.
const TURNED_PACE: f64 = 4.0;

/// A line counted by `L`, `T` and `mir` points the other way with both lengths over this share
/// of its length as the drag began: the corpus's own floor, a hundredth (the drag's rule has
/// none but a line with no way round left), so these checks don't share the rule's own
/// exemption.
const ROUND_SHARE: f64 = 0.01;

/// The paths each target is dragged along, in the order the baseline lists them.
pub(super) const PATHS: [&str; 10] = [
    "short-e", "short-n", "short-w", "short-s", "long-ne", "long-nw", "long-sw", "long-se",
    "circle", "through",
];

/// The most targets of one private drawing (evenly spread over what it has); the committed
/// corpus is swept whole.
const PRIVATE_TARGETS: usize = 300;

/// A drawing of the corpus.
pub(super) struct Sketch {
    pub name: String,
    pub doc: Document,
    pub private: bool,
}

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/solver-bar/corpus")
}

fn drift_files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "drift"))
        .collect();
    files.sort();
    files
}

/// The committed corpus, by name, and with `private` the drawings `DRIFT_CORPUS_PRIVATE`
/// names, numbered by a hash of their contents. A private drawing that doesn't load is left
/// out and counted on stderr.
pub(super) fn sketches(private: bool) -> Vec<Sketch> {
    let mut out: Vec<Sketch> = drift_files(&corpus_dir())
        .into_iter()
        .map(|path| {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).unwrap();
            let (doc, _) =
                drift_io::load(&text).unwrap_or_else(|e| panic!("{name} doesn't load: {e}"));
            Sketch {
                name,
                doc,
                private: false,
            }
        })
        .collect();
    if private && let Some(dir) = std::env::var_os("DRIFT_CORPUS_PRIVATE").filter(|d| !d.is_empty())
    {
        let mut unread = 0;
        let public = out.len();
        for path in drift_files(std::path::Path::new(&dir)) {
            let loaded = std::fs::read_to_string(&path).ok().and_then(|text| {
                let (doc, _) = drift_io::load(&text).ok()?;
                Some((text, doc))
            });
            match loaded {
                Some((text, doc)) => out.push(Sketch {
                    name: format!("private-{:08x}", fnv1a(text.as_bytes()) as u32),
                    doc,
                    private: true,
                }),
                None => unread += 1,
            }
        }
        out[public..].sort_by(|a, b| a.name.cmp(&b.name));
        if unread > 0 {
            eprintln!("{unread} private drawings didn't load");
        }
    }
    out
}

/// A drawing as the sweep drags it: opened as Drift opens one, its relations held.
/// `Err` with what is off where they can't be.
fn opened(doc: &Document) -> Result<Document, String> {
    let mut ed = Editor::new(doc.clone());
    if broken(&ed.doc, ed.lowering().as_deref()).is_some() {
        ed.doc.begin();
        ed.commit("Open");
    }
    match broken(&ed.doc, ed.lowering().as_deref()) {
        Some(what) => Err(what),
        None => Ok(ed.doc),
    }
}

/// What the sweep drags in `doc`: every point that can still move and every curve with one
/// (`true`), and how many it leaves out. Geometry a record remakes (walls' faces, offsets) and
/// locked geometry isn't dragged. Of the geometry nothing relates and no solve touches (a
/// move puts it exactly where it is asked), two points and two curves stand for the rest.
fn targets(doc: &Document, private: bool) -> (Vec<(EntityId, bool)>, usize) {
    let ed = Editor::new(doc.clone());
    let report = drift_solver::analyze_with(doc, ed.lowering().as_deref());
    let free = |id: EntityId| report.definitions.get(&id) == Some(&Definition::Under);
    let locked = doc.locked_entities();
    let made: HashSet<EntityId> = if doc.has_walls() || doc.has_offsets() {
        doc.wall_owners().of.into_keys().collect()
    } else {
        HashSet::new()
    };
    let mut out = Vec::new();
    let mut skipped = 0;
    let mut unsolved = [0usize; 2];
    for (id, e) in doc.iter() {
        if locked.contains(&id) || made.contains(&id) {
            continue;
        }
        let curve = !e.kind.is_point();
        let moves = free(id) || (curve && doc.defining_points([id]).into_iter().any(free));
        if !moves {
            continue;
        }
        let scope = drift_solver::connected(doc, [id]);
        if !drift_solver::needs_solve(doc, &scope) {
            unsolved[usize::from(curve)] += 1;
            if unsolved[usize::from(curve)] > 2 {
                skipped += 1;
                continue;
            }
        }
        out.push((id, curve));
    }
    if private && out.len() > PRIVATE_TARGETS {
        let all = out.len();
        out = (0..PRIVATE_TARGETS)
            .map(|k| out[k * all / PRIVATE_TARGETS])
            .collect();
        skipped += all - PRIVATE_TARGETS;
    }
    (out, skipped)
}

/// The pointer's way along path `k` of [`PATHS`] for a part `size` across, as offsets from
/// where the drag began, one a frame; `toward` is from the dragged geometry to the middle of
/// its part. And whether it ends where it began. The pointer moves `share` of `size` a frame
/// (a quarter of it on the short paths), but for the circle's turn, always 48 frames.
fn pointer_path(k: usize, size: f64, toward: DVec2, share: f64) -> (Vec<DVec2>, bool) {
    let frame = share * size;
    let leg = |from: DVec2, to: DVec2, out: &mut Vec<DVec2>| {
        let n = (from.distance(to) / frame).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|i| from.lerp(to, i as f64 / n as f64)));
    };
    let at = |degrees: f64, length: f64| {
        let a = degrees.to_radians();
        // (Exact along the axes.)
        match degrees as i32 {
            0 => DVec2::X * length,
            90 => DVec2::Y * length,
            180 => -DVec2::X * length,
            270 => -DVec2::Y * length,
            _ => DVec2::new(a.cos(), a.sin()) * length,
        }
    };
    let mut out = Vec::new();
    match k {
        // Short, along the axes: a twentieth of the part, in ten frames at the corpus's frame.
        0..=3 => {
            let to = at(90.0 * k as f64, 0.05 * size);
            let n = (10.0 * FRAME / share).round().max(1.0) as u32;
            out.extend((1..=n).map(|i| to * (f64::from(i) / f64::from(n))));
            (out, false)
        }
        // Long, on the diagonals: half the part.
        4..=7 => {
            leg(
                DVec2::ZERO,
                at(35.0 + 90.0 * (k - 4) as f64, 0.5 * size),
                &mut out,
            );
            (out, false)
        }
        // Out, a full turn about where it began, and back.
        8 => {
            let r = 0.15 * size;
            leg(DVec2::ZERO, DVec2::X * r, &mut out);
            out.extend((1..=48).map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 48.0;
                if i == 48 {
                    DVec2::X * r
                } else {
                    DVec2::new(a.cos(), a.sin()) * r
                }
            }));
            leg(DVec2::X * r, DVec2::ZERO, &mut out);
            (out, true)
        }
        // Through the middle of its part to as far beyond, and back; for geometry at the
        // middle, across the part.
        _ => {
            let to = if toward.length() > 0.05 * size {
                (2.0 * toward).clamp_length_max(size)
            } else {
                at(45.0, 0.5 * size)
            };
            leg(DVec2::ZERO, to, &mut out);
            leg(to, DVec2::ZERO, &mut out);
            (out, true)
        }
    }
}

/// The ids `c`'s way round is measured along (lines among them): a pair's two lines, and the
/// line a tangency's side or a distance's sign is taken from. A line that points the other
/// way flips them.
fn along(c: &Constraint) -> [Option<EntityId>; 2] {
    match *c {
        Constraint::Parallel { a, b }
        | Constraint::Perpendicular { a, b }
        | Constraint::Angle { a, b, .. }
        | Constraint::Tangent { a, b } => [Some(a), Some(b)],
        Constraint::PointLineDistance { line, .. } => [Some(line), None],
        _ => [None, None],
    }
}

/// An arc's counter-clockwise sweep from start to end, in (0, 2π].
fn sweep(c: DVec2, s: DVec2, e: DVec2) -> f64 {
    let (s, e) = (s - c, e - c);
    let turn = s.perp_dot(e).atan2(s.dot(e));
    if turn <= 0.0 {
        turn + std::f64::consts::TAU
    } else {
        turn
    }
}

/// What one drag watches: the dragged part's points, rounds, lines and relations.
struct Watch {
    points: Vec<EntityId>,
    /// Arcs by their points' places in `points` (centre, start, end), and whether the drag
    /// moves one of them.
    arcs: Vec<([usize; 3], bool)>,
    /// Circles, and whether the drag moves their centres.
    circles: Vec<(EntityId, bool)>,
    /// Lines, by their ends' places in `points`, and whether the drag moves one.
    lines: Vec<(EntityId, [usize; 2], bool)>,
    /// Each line's place in `lines`.
    line_place: HashMap<EntityId, usize>,
    relations: Vec<Constraint>,
}

/// The watched geometry at one moment.
#[derive(Clone, PartialEq)]
struct State {
    points: Vec<DVec2>,
    radii: Vec<f64>,
    ways: Vec<Option<Way>>,
}

impl Watch {
    fn new(doc: &Document, ids: &[EntityId]) -> Self {
        let scope = drift_solver::connected(doc, ids.iter().copied());
        let mut points: Vec<EntityId> = scope
            .iter()
            .copied()
            .filter(|id| doc.get(*id).is_some_and(|e| e.kind.is_point()))
            .collect();
        points.sort_unstable();
        let place: HashMap<EntityId, usize> =
            points.iter().enumerate().map(|(k, p)| (*p, k)).collect();
        // What the drag moves: its points, and the points merged with them.
        let mut moved: HashSet<EntityId> = doc
            .defining_points(ids.iter().copied())
            .into_iter()
            .collect();
        let joined: Vec<(EntityId, EntityId)> = doc
            .constraints()
            .filter(|(id, _)| !doc.is_driven(*id))
            .filter_map(|(_, c)| match *c {
                Constraint::Coincident { a, b } => Some((a, b)),
                _ => None,
            })
            .collect();
        let mut changed = true;
        while changed {
            changed = false;
            for &(a, b) in &joined {
                if moved.contains(&a) != moved.contains(&b) {
                    moved.insert(a);
                    moved.insert(b);
                    changed = true;
                }
            }
        }
        let mut ordered: Vec<EntityId> = scope.iter().copied().collect();
        ordered.sort_unstable();
        let (mut arcs, mut circles, mut lines) = (Vec::new(), Vec::new(), Vec::new());
        let mut line_place = HashMap::new();
        for id in ordered {
            match doc.get(id).map(|e| e.kind) {
                Some(EntityKind::Arc { center, start, end }) => {
                    if let (Some(&c), Some(&s), Some(&e)) =
                        (place.get(&center), place.get(&start), place.get(&end))
                    {
                        let own = [center, start, end].iter().any(|p| moved.contains(p));
                        arcs.push(([c, s, e], own));
                    }
                }
                Some(EntityKind::Circle { center, .. }) => {
                    circles.push((id, moved.contains(&center)));
                }
                Some(EntityKind::Line { a, b }) => {
                    if let (Some(&pa), Some(&pb)) = (place.get(&a), place.get(&b)) {
                        line_place.insert(id, lines.len());
                        lines.push((id, [pa, pb], moved.contains(&a) || moved.contains(&b)));
                    }
                }
                _ => {}
            }
        }
        let relations = doc
            .constraints()
            .filter(|(id, c)| !doc.is_driven(*id) && c.entities().any(|e| scope.contains(&e)))
            .map(|(_, c)| *c)
            .collect();
        Self {
            points,
            arcs,
            circles,
            lines,
            line_place,
            relations,
        }
    }

    fn state(&self, doc: &Document) -> State {
        State {
            points: self
                .points
                .iter()
                .map(|p| doc.point(*p).unwrap_or(DVec2::NAN))
                .collect(),
            radii: self
                .circles
                .iter()
                .map(|(id, _)| drift_solver::radius_of(doc, *id).unwrap_or(f64::NAN))
                .collect(),
            ways: self.relations.iter().map(|c| way_round(doc, c)).collect(),
        }
    }
}

/// What moved farthest in a frame: a watched point, or a dragged circle's radius.
enum Mover {
    Point(usize),
    Radius(usize),
}

/// What a drag did, frame against frame: one line of the record.
#[derive(Default)]
struct Outcome {
    frames: usize,
    refused: usize,
    resumes: usize,
    rows: usize,
    sweeps: usize,
    own_sweeps: usize,
    ways: usize,
    reversed: usize,
    /// Lines turned round in the first frame that went after a stop (`T`).
    late: usize,
    /// Lines turned end for end back the way they began (noted: a drag coming home).
    home_jumps: usize,
    /// For a drag that refused a frame, walked back to where it began: how far it ended from its
    /// start, or one path frame short of home was from the first frame out, the more, as a share
    /// of the part's size (`H`).
    home: Option<f64>,
    /// Frames refused walking back beyond those refused going out (noted).
    held_back: usize,
    /// Held lines that end the drag pointing the other way from how they began, one frame
    /// having turned them the other way round at length.
    mirrored: usize,
    through: usize,
    grew: usize,
    shrank: usize,
    jumps: usize,
    worst: f64,
    stop_moved: usize,
    commit: bool,
    /// For a path that ends where it began: whether it came back and was committed, so `P`
    /// was judged (`None` for the paths that don't come back).
    back: Option<bool>,
    creep: f64,
    outside: bool,
    solves: u32,
    exits: [u64; 4],
    end: u64,
    /// The first frame each check failed on, for a trace.
    first: Vec<String>,
}

impl Outcome {
    /// The checks that failed, as letters (see the module's table), or `ok`.
    fn verdict(&self) -> String {
        let mut v = String::new();
        for (failed, letter) in [
            (self.rows > 0, 'R'),
            (self.sweeps > 0, 'S'),
            (self.ways > 0, 'W'),
            (self.reversed > 0, 'L'),
            (self.late > 0, 'T'),
            (self.grew > 0, 'G'),
            (self.jumps > 0, 'J'),
            (self.stop_moved > 0, 'X'),
            (self.commit, 'C'),
            (self.creep > CREEP, 'P'),
            (self.home.is_some_and(|h| h > CREEP), 'H'),
            (self.outside, 'O'),
        ] {
            if failed {
                v.push(letter);
            }
        }
        if v.is_empty() { "ok".into() } else { v }
    }
}

/// FNV-1a of `bytes`.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        h ^= u64::from(byte);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// FNV-1a over the bits of the watched geometry: two builds that end a drag at the same
/// place to the last bit print the same.
fn digest(state: &State) -> u64 {
    let bytes: Vec<u8> = state
        .points
        .iter()
        .flat_map(|p| [p.x, p.y])
        .chain(state.radii.iter().copied())
        .flat_map(|v| v.to_bits().to_le_bytes())
        .collect();
    fnv1a(&bytes)
}

/// Drag `id` of `base` (a curve whole, or a point) along path `k`, judging every frame.
fn sweep_one(base: &Document, id: EntityId, k: usize, trace: bool) -> Outcome {
    sweep_with(base, &[id], k, trace)
}

/// [`sweep_one`] of `ids[0]`, with the rest of `ids` dragged along in the same drag (the path
/// sized and aimed by the first alone).
fn sweep_with(base: &Document, ids: &[EntityId], k: usize, trace: bool) -> Outcome {
    sweep_at(base, ids, k, FRAME, trace)
}

/// [`sweep_with`] with the pointer moving `share` of the part's size a frame, not [`FRAME`]
/// (as [`pointer_path`] lays it out: the circle's turn stays 48 frames).
fn sweep_at(base: &Document, ids: &[EntityId], k: usize, share: f64, trace: bool) -> Outcome {
    let mut out = Outcome::default();
    let mut ed = Editor::new(base.clone());
    let ids = ids.to_vec();
    let dragged: Vec<Param> = ed
        .doc
        .defining_points(ids.iter().copied())
        .into_iter()
        .flat_map(Param::point)
        .collect();
    let watch = Watch::new(&ed.doc, &ids);
    let lowering = ed.lowering();
    let start = watch.state(&ed.doc);
    // The part's size and middle (the whole drawing's for a part of one place).
    let extent = |points: &[DVec2]| {
        let middle = points.iter().sum::<DVec2>() / points.len().max(1) as f64;
        let size = 2.0
            * points
                .iter()
                .map(|p| p.distance(middle))
                .fold(0.0, f64::max);
        (middle, size)
    };
    let (middle, mut size) = if ids.len() == 1 {
        extent(&start.points)
    } else {
        extent(&Watch::new(&ed.doc, &ids[..1]).state(&ed.doc).points)
    };
    if size.is_nan() || size <= 0.0 {
        let all: Vec<DVec2> = ed
            .doc
            .iter()
            .filter_map(|(_, e)| match e.kind {
                EntityKind::Point(p) => Some(p),
                _ => None,
            })
            .collect();
        size = extent(&all).1;
    }
    if size.is_nan() || size <= 0.0 {
        size = 100.0;
    }
    let grabbed: Vec<DVec2> = ed
        .doc
        .defining_points(ids[..1].iter().copied())
        .into_iter()
        .filter_map(|p| ed.doc.point(p).ok())
        .collect();
    let toward = middle - extent(&grabbed).0;
    let (path, closed) = pointer_path(k, size, toward, share);
    let start_arc_radii: Vec<f64> = watch
        .arcs
        .iter()
        .map(|&([c, s, _], _)| start.points[c].distance(start.points[s]))
        .collect();
    let floor = 1e-9 * size;
    let mut first: Vec<String> = Vec::new();
    let fail = |first: &mut Vec<String>, count: usize, what: String| {
        if count == 1 {
            first.push(what);
        }
    };

    let _ = drift_solver::exits::take();
    ed.doc.begin();
    let mut applied = DVec2::ZERO;
    let mut last = start.clone();
    let mut stopped = false;
    let mut jumped: Vec<bool> = Vec::new();
    for (n, &target) in path.iter().enumerate() {
        let n = n + 1;
        let went = ed.drag(&ids, target - applied, &dragged);
        out.frames += 1;
        out.solves += ed.drag_solves;
        let now = watch.state(&ed.doc);
        if !went {
            out.refused += 1;
            stopped = true;
            if now != last {
                out.stop_moved += 1;
                fail(
                    &mut first,
                    out.stop_moved,
                    format!("frame {n}: refused, and geometry moved"),
                );
            }
            if trace {
                println!(
                    "  frame {n} to {target:?}: refused ({} solves)",
                    ed.drag_solves
                );
            }
            continue;
        }
        let resumed = std::mem::take(&mut stopped);
        if resumed {
            out.resumes += 1;
        }
        let travel = (target - applied).length();
        applied = target;
        if let Some(what) = broken(&ed.doc, lowering.as_deref()) {
            out.rows += 1;
            fail(&mut first, out.rows, format!("frame {n}: {what}"));
        }
        // The farthest any point went, against the pointer; and a circle the drag moves, by
        // how much its radius changed (no other check sees its own radius).
        let (mut most, mut mover) = (0.0f64, Mover::Point(0));
        for (i, (a, b)) in last.points.iter().zip(&now.points).enumerate() {
            let d = a.distance(*b);
            if d > most || d.is_nan() {
                (most, mover) = (d, Mover::Point(i));
            }
        }
        for (i, &(_, moved)) in watch.circles.iter().enumerate() {
            let d = (now.radii[i] - last.radii[i]).abs();
            if moved && (d > most || d.is_nan()) {
                (most, mover) = (d, Mover::Radius(i));
            }
        }
        let mover = match mover {
            Mover::Point(i) => watch.points[i].to_string(),
            Mover::Radius(i) => format!("{}'s radius", watch.circles[i].0),
        };
        // (Not where the pointer hardly moved: a frame back onto a place a refused frame
        // left it is a move of round-off.)
        if travel > floor {
            out.worst = out.worst.max(most / travel);
        }
        if most.is_nan() || most > JUMP * travel + floor {
            out.jumps += 1;
            fail(
                &mut first,
                out.jumps,
                format!(
                    "frame {n}: {mover} moved {most:.6}, {:.1} times the pointer",
                    most / travel
                ),
            );
        }
        for (i, &([c, s, e], own)) in watch.arcs.iter().enumerate() {
            let was = sweep(last.points[c], last.points[s], last.points[e]);
            let is = sweep(now.points[c], now.points[s], now.points[e]);
            if (is - was).abs() > std::f64::consts::FRAC_PI_2 {
                if own {
                    out.own_sweeps += 1;
                } else {
                    out.sweeps += 1;
                    fail(
                        &mut first,
                        out.sweeps,
                        format!(
                            "frame {n}: an arc swept {:.1}° and now {:.1}°",
                            was.to_degrees(),
                            is.to_degrees()
                        ),
                    );
                }
            }
            if !own {
                let (r0, r) = (start_arc_radii[i], now.points[c].distance(now.points[s]));
                if r - r0 > HELD * r0 {
                    out.grew += 1;
                    fail(
                        &mut first,
                        out.grew,
                        format!("frame {n}: a held arc grew {r0} to {r}"),
                    );
                } else if r0 - r > HELD * r0 {
                    out.shrank += 1;
                }
            }
        }
        for (i, &(circle, moved)) in watch.circles.iter().enumerate() {
            let (r0, r) = (start.radii[i], now.radii[i]);
            if moved {
                continue;
            }
            if r - r0 > HELD * r0 {
                out.grew += 1;
                fail(
                    &mut first,
                    out.grew,
                    format!("frame {n}: held {circle} grew {r0} to {r}"),
                );
            } else if r0 - r > HELD * r0 {
                out.shrank += 1;
            }
        }
        // Each line that points the other way: squeezed through no length (see
        // `TURNED_PACE`), or turned end for end, and counted (`L`) where the drag doesn't
        // hold it.
        let mut turned_round = vec![false; watch.lines.len()];
        jumped.resize(watch.lines.len(), false);
        for (i, &(line, [a, b], moved)) in watch.lines.iter().enumerate() {
            let (was, is) = (
                last.points[b] - last.points[a],
                now.points[b] - now.points[a],
            );
            if was.dot(is).is_nan() || was.dot(is) >= 0.0 {
                continue;
            }
            let began = start.points[a].distance(start.points[b]);
            // (With the pointer back where the drag began, a line turned round came home: not a
            // flip. Judged by the pointer, which the drag's rule doesn't look at.)
            let home = target.length() <= CREEP * size;
            let long = was.length().min(is.length()) > ROUND_SHARE * began;
            jumped[i] |= long;
            if resumed && !moved && long && !home {
                out.late += 1;
                fail(
                    &mut first,
                    out.late,
                    format!("frame {n}: {line} turned round after a stop, {was:?} to {is:?}"),
                );
            }
            let turned = long && was.distance(is) > TURNED_PACE * travel;
            if !turned {
                turned_round[i] = true;
                out.through += 1;
                if trace {
                    println!("  frame {n}: {line} squeezed through, {was:?} to {is:?}");
                }
            } else if !moved && home {
                turned_round[i] = true;
                out.home_jumps += 1;
            } else if !moved {
                turned_round[i] = true;
                out.reversed += 1;
                fail(
                    &mut first,
                    out.reversed,
                    format!("frame {n}: {line} turned end for end, {was:?} to {is:?}"),
                );
            }
        }
        for (i, (was, is)) in last.ways.iter().zip(&now.ways).enumerate() {
            if let (Some(was), Some(is)) = (was, is)
                && was.flipped(*is)
            {
                // (A way measured along a line that was squeezed through no length, or turned
                // end for end and counted as `L`, turned with it: that is the line's flip, not
                // the relation's.)
                if along(&watch.relations[i])
                    .into_iter()
                    .flatten()
                    .any(|e| watch.line_place.get(&e).is_some_and(|l| turned_round[*l]))
                {
                    continue;
                }
                out.ways += 1;
                fail(
                    &mut first,
                    out.ways,
                    format!(
                        "frame {n}: {:?} went from {was:?} to {is:?}",
                        watch.relations[i]
                    ),
                );
            }
        }
        if trace {
            println!(
                "  frame {n} to {target:?}: went ({} solves), most {mover} by {:.3} x the pointer",
                ed.drag_solves,
                most / travel
            );
        }
        last = now;
    }
    let came_back = closed && applied == DVec2::ZERO;
    let moved = last != start;
    let committed = ed.commit("Move");
    let end = watch.state(&ed.doc);
    out.mirrored = watch
        .lines
        .iter()
        .enumerate()
        .filter(|&(i, &(_, [a, b], moved))| {
            let (was, is) = (
                start.points[b] - start.points[a],
                end.points[b] - end.points[a],
            );
            !moved
                && jumped.get(i).copied().unwrap_or(false)
                && was.dot(is) < 0.0
                && is.length() > ROUND_SHARE * was.length()
        })
        .count();
    // (A commit refused with nothing to keep is no failure: nothing was accepted.)
    out.commit = (!committed && moved) || broken(&ed.doc, ed.lowering().as_deref()).is_some();
    if out.commit {
        first.push(format!(
            "the release: committed {committed}, {:?}",
            broken(&ed.doc, ed.lowering().as_deref())
        ));
    }
    if closed {
        out.back = Some(came_back && committed);
    }
    if closed {
        out.creep = start
            .points
            .iter()
            .zip(&end.points)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0, f64::max)
            / size;
    }
    let scope: HashSet<EntityId> = watch.points.iter().copied().collect();
    out.outside = base.iter().any(|(id, e)| match e.kind {
        EntityKind::Point(p) => !scope.contains(&id) && ed.doc.point(id).ok() != Some(p),
        _ => false,
    });
    out.end = digest(&end);
    let n = drift_solver::exits::take();
    out.exits = n.drag;
    if out.refused > 0 {
        let home = walked_home(base, &ids, &dragged, &path, &watch, &start);
        out.home = Some(home.end.max(home.short.unwrap_or(0.0)) / size);
        out.held_back = home.held_back;
        let _ = drift_solver::exits::take();
    }
    out.first = first;
    out
}

/// [`sweep_with`]'s drag of `ids` along `path` played again, then walked back the same frames to
/// where it began (`H`): how far the watched points end from `start`, and how far, one path
/// frame short of home, from where the first frame out left them.
fn walked_home(
    base: &Document,
    ids: &[EntityId],
    dragged: &[Param],
    path: &[DVec2],
    watch: &Watch,
    start: &State,
) -> Home {
    let apart = |a: &State, b: &State| {
        a.points
            .iter()
            .zip(&b.points)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0, f64::max)
    };
    let mut ed = Editor::new(base.clone());
    ed.doc.begin();
    let mut applied = DVec2::ZERO;
    let (mut first, mut short, mut refused) = (None, None, [0usize; 2]);
    let back = path.iter().rev().skip(1).copied();
    let frames = path.iter().copied().chain(back);
    let out = path.len();
    for (n, target) in frames.chain([DVec2::ZERO]).enumerate() {
        let went = ed.drag(ids, target - applied, dragged);
        if went {
            applied = target;
        } else if n < out {
            refused[0] += 1;
        } else {
            refused[1] += 1;
        }
        // (The first frame out, and the same offset on the way back: one path frame short of
        // home. Every frame solves from the drag's start, so the two should be one shape.)
        if n == 0 && went {
            first = Some(watch.state(&ed.doc));
        } else if n + 2 == 2 * out && n > 0 {
            short = first.as_ref().map(|f| apart(f, &watch.state(&ed.doc)));
        }
    }
    Home {
        end: apart(start, &watch.state(&ed.doc)),
        short,
        held_back: refused[1].saturating_sub(refused[0]),
    }
}

/// [`walked_home`]'s measure, in millimetres.
struct Home {
    /// How far the watched points end from their start, the pointer back at it.
    end: f64,
    /// One path frame short of home, how far the watched points are from where the first frame
    /// out left them (none where the first frame out was refused, or the path is one frame).
    short: Option<f64>,
    /// Frames refused on the way back beyond those refused going out (noted).
    held_back: usize,
}

/// One line of the record.
fn record(sketch: &str, id: EntityId, curve: bool, k: usize, o: &Outcome) -> String {
    format!(
        "D {sketch} {id}{} {} {} frames {} ref {} res {} rows {} sweep {} own {} way {} rev {} late {} mir {} homej {} home {} hback {} \
         thru {} grew {} shrank {} jumps {} worst {:.3e} stop {} back {} creep {:.3e} solves {} \
         ex {} end {:016x}",
        if curve { "c" } else { "p" },
        PATHS[k],
        o.verdict(),
        o.frames,
        o.refused,
        o.resumes,
        o.rows,
        o.sweeps,
        o.own_sweeps,
        o.ways,
        o.reversed,
        o.late,
        o.mirrored,
        o.home_jumps,
        match o.home {
            Some(h) if h > CREEP => "n",
            Some(_) => "y",
            None => "-",
        },
        o.held_back,
        o.through,
        o.grew,
        o.shrank,
        o.jumps,
        o.worst,
        o.stop_moved,
        match o.back {
            Some(true) => "y",
            Some(false) => "n",
            None => "-",
        },
        o.creep,
        o.solves,
        o.exits.map(|n| n.to_string()).join(","),
        o.end,
    )
}

/// The sweep: every target of every sketch along every path, one `D` line a drag, and one
/// `H` line a sketch (its size and what is dragged). See the module's notes for the
/// environment.
#[test]
#[ignore = "the corpus sweep: run in release with --ignored --exact --nocapture (scripts/solver-bar/corpus.py)"]
fn corpus_sweep() {
    let (shard, of) = std::env::var("CORPUS_SHARD")
        .ok()
        .and_then(|v| {
            let (k, n) = v.split_once('/')?;
            Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?))
        })
        .unwrap_or((0, 1));
    let only = std::env::var("CORPUS_ONLY").ok();
    let only_target = std::env::var("CORPUS_TARGET").ok();
    let only_path = std::env::var("CORPUS_PATH").ok();
    let trace = std::env::var_os("CORPUS_TRACE").is_some();
    let private: usize = env_or("CORPUS_PRIVATE_ONLY", 0);
    let mut unit = 0;
    // (The harness has printed the test's name with no line end.)
    println!();
    for sketch in sketches(true) {
        if only.as_ref().is_some_and(|o| *o != sketch.name) || (private > 0 && !sketch.private) {
            continue;
        }
        let doc = match opened(&sketch.doc) {
            Ok(doc) => doc,
            Err(what) => {
                if shard == 0 {
                    println!(
                        "H {} LOAD {}",
                        sketch.name,
                        if sketch.private { "" } else { &what }
                    );
                }
                continue;
            }
        };
        let (targets, skipped) = targets(&doc, sketch.private);
        if shard == 0 {
            println!(
                "H {} entities {} relations {} targets {} skipped {skipped}",
                sketch.name,
                doc.iter().count(),
                doc.constraints().count(),
                targets.len(),
            );
        }
        for (id, curve) in targets {
            unit += 1;
            if (unit - 1) % of != shard
                || only_target.as_ref().is_some_and(|t| *t != id.to_string())
            {
                continue;
            }
            for (k, path) in PATHS.iter().enumerate() {
                if only_path.as_ref().is_some_and(|p| p != path) {
                    continue;
                }
                let outcome = sweep_one(&doc, id, k, trace);
                println!("{}", record(&sketch.name, id, curve, k, &outcome));
                if trace {
                    for what in &outcome.first {
                        println!("  {what}");
                    }
                }
            }
        }
    }
}

/// The committed corpus is fit to sweep: at least 40 drawings, each opening with its relations
/// met and something to drag; and one short drag of each drawing's first target breaks none of
/// the hard rules (rows met, a refused frame changes nothing, the release keeps the relations,
/// nothing outside the part moves).
#[test]
fn the_corpus_opens_and_drags() {
    let all = sketches(false);
    assert!(all.len() >= 40, "{} sketches", all.len());
    for sketch in all {
        let doc = opened(&sketch.doc).unwrap_or_else(|e| panic!("{}: {e}", sketch.name));
        let (targets, _) = targets(&doc, false);
        assert!(!targets.is_empty(), "{}: nothing to drag", sketch.name);
        let (id, _) = targets[0];
        let o = sweep_one(&doc, id, 0, false);
        assert!(
            o.rows == 0 && o.stop_moved == 0 && !o.commit && !o.outside,
            "{} {id}: {} ({:?})",
            sketch.name,
            o.verdict(),
            o.first
        );
    }
}

/// #526: drags of the corpus that, on main at b92d400, turned a line end for end in one frame
/// (a slider's 20 mm side, a flange's end, a wall face beside an opening, a linkage's arm), or
/// swung an arc's sweep from 206.5° to 63.1° (`arcs-coradial`). Each now stops rather than turn
/// the shape round, and holds while the pointer is past the fold (`Editor::turns_held_shape`):
/// no line the drag doesn't hold by an end is turned end for end in a frame (`L`) or in the
/// first frame after a stop (`T`), none ends the drag pointing the other way from how it began
/// after a frame turned it round at length (`mir`), no arc's sweep flips, no hard rule breaks,
/// and each goes some of its frames.
#[test]
fn drags_that_turned_a_line_round_keep_it() {
    let all = sketches(false);
    for (name, target, path) in [
        ("linkage-crank-slider", "e9", "long-nw"),
        ("linkage-crank-slider", "e14", "long-nw"),
        ("profile-t-section", "e4", "through"),
        ("plan-three-rooms", "e53", "long-ne"),
        ("linkage-piston", "e8", "through"),
        ("linkage-pantograph", "e9", "long-ne"),
        ("real-bar-shelves", "e277", "long-sw"),
        ("arcs-coradial", "e11", "through"),
    ] {
        let sketch = all.iter().find(|s| s.name == name).unwrap();
        let doc = opened(&sketch.doc).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (targets, _) = targets(&doc, false);
        let (id, _) = *targets
            .iter()
            .find(|(id, _)| id.to_string() == target)
            .unwrap_or_else(|| panic!("{name}: no target {target}"));
        let k = PATHS.iter().position(|p| *p == path).unwrap();
        let o = sweep_one(&doc, id, k, false);
        assert!(
            o.reversed == 0
                && o.late == 0
                && o.mirrored == 0
                && o.sweeps == 0
                && o.rows == 0
                && o.stop_moved == 0
                && !o.commit
                && !o.outside
                && o.refused < o.frames,
            "{name} {target} {path}: {} with {} of {} frames refused, {} lines ending the other way round ({:?})",
            o.verdict(),
            o.refused,
            o.frames,
            o.mirrored,
            o.first
        );
    }
}

/// The same judgment in a drag of several parts: the crank-slider's crank end dragged together
/// with eight free lines drawn after it (higher ids, parts that go whole). A frame's points are
/// then gathered whole parts first, the solved part after; looked up by id they must be found
/// all the same (the Opus review of #561: from the second frame on they weren't, and the check
/// did nothing), so the crank-slider holds its slider side and refuses as many of its frames as
/// dragged alone.
#[test]
fn a_drag_of_several_parts_keeps_a_line_round_too() {
    let all = sketches(false);
    let sketch = all
        .iter()
        .find(|s| s.name == "linkage-crank-slider")
        .unwrap();
    let doc = opened(&sketch.doc).unwrap();
    let (targets, _) = targets(&doc, false);
    let (crank, _) = *targets
        .iter()
        .find(|(id, _)| id.to_string() == "e9")
        .unwrap();
    let k = PATHS.iter().position(|p| *p == "long-nw").unwrap();
    let alone = sweep_one(&doc, crank, k, false);
    let mut ed = Editor::new(doc.clone());
    ed.doc.begin();
    let mut ids = vec![crank];
    for i in 0..8 {
        let at = DVec2::new(-500.0, -500.0 - 20.0 * f64::from(i));
        let a = ed.doc.add_point(at);
        let b = ed.doc.add_point(at + DVec2::new(20.0, 10.0));
        ids.push(ed.doc.add_line(a, b).unwrap());
    }
    assert!(ed.commit("Sketch"));
    assert!(ids[1] > crank);
    let both = sweep_with(&ed.doc, &ids, k, false);
    assert!(
        both.reversed == 0
            && both.late == 0
            && both.mirrored == 0
            && both.rows == 0
            && both.stop_moved == 0
            && !both.outside,
        "several parts: {} ({:?})",
        both.verdict(),
        both.first
    );
    assert_eq!(
        (both.frames, both.refused),
        (alone.frames, alone.refused),
        "several parts stop where one does"
    );
}

/// One of the corpus's drags, as `sketch target path`, with the pointer moving `share` of the
/// part's size a frame.
fn corpus_drag_at(name: &str, target: &str, path: &str, share: f64) -> Outcome {
    let all = sketches(false);
    let sketch = all.iter().find(|s| s.name == name).unwrap();
    let doc = opened(&sketch.doc).unwrap_or_else(|e| panic!("{name}: {e}"));
    let (targets, _) = targets(&doc, false);
    let (id, _) = *targets
        .iter()
        .find(|(id, _)| id.to_string() == target)
        .unwrap_or_else(|| panic!("{name}: no target {target}"));
    let k = PATHS.iter().position(|p| *p == path).unwrap();
    sweep_at(&doc, &[id], k, share, false)
}

/// The corpus's frames are 2% of the part's size; a pointer's are far finer. At a quarter and
/// a twentieth of that frame (#526, the owner's decision on the re-reviews at 6c59c9b):
///
/// - `bracket-l-holes` `e6` and `e15 long-nw` squeeze `e8` (30 mm) slowly through no length,
///   stopped there for a while by the solve at the point of no length (not by the turn rule).
///   The line's change since the last frame that went is judged against the pointer's move
///   over the same span, so the drag goes on through, refusing no more frames than main (5 and
///   25, 13 and 68). Judged against one frame's move, it was held to the end of the drag.
/// - `ellipse-in-frame e14 long-sw` stops where the turn rule refuses `e6`/`e8` (80 mm) going
///   129 mm the other way at a fraction of a millimetre long, and holds there to the end of the
///   path: never goes again, so never shows the lines turned round after a hold.
#[test]
fn a_stop_at_finer_frames_lets_a_squeeze_through_and_holds_a_turn() {
    for (share, e6, e15) in [(FRAME / 4.0, 5, 13), (FRAME / 20.0, 25, 68)] {
        for (target, most) in [("e6", e6), ("e15", e15)] {
            let o = corpus_drag_at("bracket-l-holes", target, "long-nw", share);
            assert!(
                o.refused <= most
                    && o.resumes > 0
                    && o.reversed == 0
                    && o.late == 0
                    && o.rows == 0
                    && o.stop_moved == 0,
                "bracket-l-holes {target} long-nw at {share}: {} with {} of {} frames refused \
                 ({most} on main), {} resumes ({:?})",
                o.verdict(),
                o.refused,
                o.frames,
                o.resumes,
                o.first
            );
        }
        let o = corpus_drag_at("ellipse-in-frame", "e14", "long-sw", share);
        assert!(
            o.refused > 0
                && o.resumes == 0
                && o.reversed == 0
                && o.late == 0
                && o.mirrored == 0
                && o.rows == 0
                && o.stop_moved == 0,
            "ellipse-in-frame e14 long-sw at {share}: {} with {} of {} frames refused, {} \
             resumes ({:?})",
            o.verdict(),
            o.refused,
            o.frames,
            o.resumes,
            o.first
        );
    }
}

/// The drawing's points, in order.
fn points_of(doc: &Document) -> Vec<DVec2> {
    doc.iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Point(p) => Some(p),
            _ => None,
        })
        .collect()
}

/// A modal move (G) of a corpus drawing's geometry under way.
struct Modal {
    ed: Editor,
    tool: crate::tools::SelectTool,
    id: EntityId,
    /// The way out of one of [`PATHS`], an offset a frame.
    way: Vec<DVec2>,
    start: Vec<DVec2>,
}

impl Modal {
    /// G on `target` of drawing `name`, about to go along `path`.
    fn begin(name: &str, target: &str, path: &str) -> Self {
        use crate::tools::{SelectTool, Tool, ToolKey};
        let all = sketches(false);
        let sketch = all.iter().find(|s| s.name == name).unwrap();
        let doc = opened(&sketch.doc).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (targets, _) = targets(&doc, false);
        let (id, _) = *targets
            .iter()
            .find(|(id, _)| id.to_string() == target)
            .unwrap_or_else(|| panic!("{name}: no target {target}"));
        let mut ed = Editor::new(doc);
        let part = Watch::new(&ed.doc, &[id]).state(&ed.doc).points;
        let middle = part.iter().sum::<DVec2>() / part.len() as f64;
        let size = 2.0 * part.iter().map(|p| p.distance(middle)).fold(0.0, f64::max);
        let grabbed: Vec<DVec2> = ed
            .doc
            .defining_points([id])
            .into_iter()
            .filter_map(|p| ed.doc.point(p).ok())
            .collect();
        let toward = middle - grabbed.iter().sum::<DVec2>() / grabbed.len() as f64;
        let k = PATHS.iter().position(|p| *p == path).unwrap();
        let (mut way, closed) = pointer_path(k, size, toward, FRAME);
        if closed {
            way.truncate(way.len() / 2);
        }
        let start = points_of(&ed.doc);
        ed.selection = [id].into();
        let mut tool = SelectTool::default();
        assert!(tool.key(ToolKey::G, Some(&Self::pointer(DVec2::ZERO)), &mut ed));
        Self {
            ed,
            tool,
            id,
            way,
            start,
        }
    }

    /// The pointer `offset` from where the move began, far from anything to snap to.
    fn pointer(offset: DVec2) -> crate::editor::Pointer {
        crate::editor::Pointer::new(DVec2::splat(-1e4) + offset, 1e-6)
    }

    fn hover(&mut self, offset: DVec2) {
        use crate::tools::{Input, Tool};
        self.tool
            .handle(Input::Hover(Self::pointer(offset)), &mut self.ed);
    }

    /// A hover a frame, all the way.
    fn go(&mut self) {
        for offset in self.way.clone() {
            self.hover(offset);
        }
    }

    fn key(&mut self, key: crate::tools::ToolKey) {
        use crate::tools::Tool;
        let at = Self::pointer(self.end());
        assert!(self.tool.key(key, Some(&at), &mut self.ed));
    }

    fn click(&mut self, offset: DVec2) {
        use crate::tools::{Input, Modifiers, Tool};
        let click = Input::Click(Self::pointer(offset), Modifiers::default());
        self.tool.handle(click, &mut self.ed);
        assert!(!self.tool.is_modal());
    }

    fn end(&self) -> DVec2 {
        *self.way.last().unwrap()
    }

    fn points(&self) -> Vec<DVec2> {
        points_of(&self.ed.doc)
    }
}

/// A modal move (G) whose preview a drag rule stopped is confirmed where the preview was, as
/// a mouse drag is on letting go (the drag stop rule), and undone whole. The confirm moved again
/// from the start, judged at the whole move's pace, and put a flange or a linkage the other
/// way round that the preview had refused to turn (a wall of plan-three-rooms, e53 long-ne,
/// went 4 m off it).
#[test]
fn a_stopped_modal_move_confirms_its_preview() {
    for (name, target, path) in [
        ("linkage-crank-slider", "e9", "long-nw"),
        ("profile-t-section", "e4", "through"),
        ("linkage-piston", "e8", "through"),
        ("linkage-pantograph", "e9", "long-nw"),
        ("profile-c-channel", "e1", "through"),
        ("profile-dovetail", "e13", "through"),
    ] {
        let mut m = Modal::begin(name, target, path);
        m.go();
        assert!(m.ed.drag_stopped_in_move(), "{name} {target}: not stopped");
        let previewed = m.points();
        assert_ne!(previewed, m.start, "{name} {target}");
        m.click(m.end());
        assert_eq!(m.points(), previewed, "{name} {target} {path}");
        assert!(m.ed.undo());
        assert_eq!(m.points(), m.start, "{name} {target} {path}: undo");
    }
}

/// The confirming place is judged as a frame too, though nothing stopped before it: the click
/// may come where no hover was (a slow frame's release).
#[test]
fn a_modal_click_where_a_frame_is_refused_confirms_the_preview() {
    for (name, target, path) in [
        ("linkage-crank-slider", "e9", "long-nw"),
        ("profile-t-section", "e4", "through"),
        ("linkage-piston", "e8", "through"),
        ("linkage-pantograph", "e9", "long-nw"),
    ] {
        // How many frames go before the first refused.
        let mut m = Modal::begin(name, target, path);
        let mut went = 0;
        let mut before = m.points();
        for offset in m.way.clone() {
            m.hover(offset);
            if m.ed.drag_stopped_in_move() {
                break;
            }
            went += 1;
            before = m.points();
        }
        let mut m = Modal::begin(name, target, path);
        for k in 0..went {
            m.hover(m.way[k]);
        }
        assert!(!m.ed.drag_stopped_in_move(), "{name} {target}");
        assert_eq!(m.points(), before, "{name} {target}");
        m.click(m.end());
        assert_eq!(m.points(), before, "{name} {target} {path}");
    }
}

/// The confirming click's own place counts after a stop: clicked back near where the move
/// began, the move goes there, as one drag from the start does.
#[test]
fn a_stopped_modal_move_still_goes_to_the_click() {
    let click = DVec2::new(0.5, 0.25);
    let mut m = Modal::begin("profile-c-channel", "e1", "through");
    m.go();
    assert!(m.ed.drag_stopped_in_move());
    m.click(click);
    let confirmed = m.points();
    assert!(m.ed.undo());
    let mut fresh = Editor::new(m.ed.doc.clone());
    let dragged: Vec<Param> = fresh
        .doc
        .defining_points([m.id])
        .into_iter()
        .flat_map(Param::point)
        .collect();
    fresh.doc.begin();
    assert!(fresh.drag(&[m.id], click, &dragged));
    for (a, b) in points_of(&fresh.doc).iter().zip(&confirmed) {
        assert!(a.distance(*b) < 1e-9, "{a} against {b}");
    }
}

/// A move stopped from its first frame moves nothing on the click, makes no undo step and says
/// so.
#[test]
fn a_modal_move_stopped_at_once_says_so() {
    let mut m = Modal::begin("linkage-crank-slider", "e9", "long-nw");
    let end = m.end();
    m.hover(end);
    assert!(m.ed.drag_stopped_in_move());
    m.click(end);
    assert_eq!(m.points(), m.start);
    assert!(m.ed.out.notice.is_some());
    assert!(!m.ed.doc.in_transaction() && !m.ed.undo());
}

/// A typed offset after a stop is moved to from the start, as it always was.
#[test]
fn a_modal_move_typed_after_a_stop_goes_from_the_start() {
    use crate::tools::Tool;
    let typed = |stop: bool| {
        let mut m = Modal::begin("profile-c-channel", "e1", "through");
        if stop {
            m.go();
            assert!(m.ed.drag_stopped_in_move());
        }
        let held = m.points();
        let end = m.end();
        m.tool.set_typed([Some(end.x), Some(end.y)]);
        m.tool.commit_typed(&Modal::pointer(end), &mut m.ed);
        (held, m.points())
    };
    let (held, after) = typed(true);
    assert_ne!(after, held);
    assert_eq!(after, typed(false).1);
}

/// X or Y pressed after a stop on another way: the move starts again along the axis, so the
/// confirm doesn't keep what the stop left off it.
#[test]
fn an_axis_lock_after_a_stop_keeps_to_the_axis() {
    use crate::tools::ToolKey;
    for (name, target, path, key) in [
        ("bracket-lug", "e8", "long-sw", ToolKey::Y),
        ("bracket-lug", "e10", "long-sw", ToolKey::Y),
        ("profile-stepped-shaft", "e14", "long-sw", ToolKey::X),
    ] {
        let mut m = Modal::begin(name, target, path);
        m.go();
        assert!(m.ed.drag_stopped_in_move(), "{name} {target}: not stopped");
        m.key(key);
        m.click(m.end());
        let grabbed = m.ed.doc.defining_points([m.id]);
        let ids: Vec<EntityId> =
            m.ed.doc
                .iter()
                .filter(|(_, e)| matches!(e.kind, EntityKind::Point(_)))
                .map(|(id, _)| id)
                .collect();
        let after = m.points();
        let mut moved = 0.0f64;
        for (i, id) in ids
            .iter()
            .enumerate()
            .filter(|(_, id)| grabbed.contains(id))
        {
            let d = after[i] - m.start[i];
            let (along, off) = match key {
                ToolKey::X => (d.x, d.y),
                _ => (d.y, d.x),
            };
            assert!(off.abs() < 1e-6, "{name} {target} {id}: {off} off the axis");
            moved = moved.max(along.abs());
        }
        assert!(moved > 0.0, "{name} {target}: went nowhere");
    }
}

/// The way along the axis is walked, as hovers would go, and stops where one is refused; a
/// mouse drag's lock isn't (it stays where its frames left it, as it always did).
#[test]
fn an_axis_lock_after_a_stop_goes_as_hovers_do() {
    use crate::tools::{Input, Modifiers, Tool, ToolKey};
    let mut walked = 0;
    for (name, target, path, key, axis) in LOCKS {
        let mut m = Modal::begin(name, target, path);
        m.go();
        let to = m.end() * axis;
        let mut direct = Modal::begin(name, target, path);
        direct.hover(to);
        let mut slow = Modal::begin(name, target, path);
        for k in 1..=16 {
            slow.hover(to * (f64::from(k) / 16.0));
            if slow.ed.drag_stopped_in_move() {
                break;
            }
        }
        walked += u32::from(slow.points() != direct.points());
        m.key(key);
        for (a, b) in m.points().iter().zip(slow.points()) {
            assert!(a.distance(b) < 1e-6, "{name} {target}: {a} against {b}");
        }
    }
    assert!(walked > 0, "no case here needs the steps");

    // By the mouse.
    let mut m = Modal::begin("bracket-lug", "e8", "long-sw");
    m.tool = Default::default();
    m.ed.doc.rollback();
    m.ed.sync();
    let p = m.ed.doc.point(m.id).unwrap_or_else(|_| {
        let ends: Vec<DVec2> =
            m.ed.doc
                .defining_points([m.id])
                .into_iter()
                .filter_map(|p| m.ed.doc.point(p).ok())
                .collect();
        ends.iter().sum::<DVec2>() / ends.len() as f64
    });
    let pointer = |at: DVec2| crate::editor::Pointer::new(at, 1e-3);
    m.tool.handle(
        Input::DragStart(pointer(p), Modifiers::default()),
        &mut m.ed,
    );
    for offset in m.way.clone() {
        m.tool.handle(Input::Drag(pointer(p + offset)), &mut m.ed);
    }
    assert!(m.ed.drag_stopped_in_move());
    let held = m.points();
    assert_ne!(held, m.start);
    let at = pointer(p + m.end());
    assert!(m.tool.key(ToolKey::Y, Some(&at), &mut m.ed));
    assert_eq!(m.points(), held, "a mouse drag's lock walked");
}

/// Stopped, then clicked back at the start: nothing moved, as asked, so nothing is said.
#[test]
fn a_stopped_modal_move_put_back_says_nothing() {
    let mut m = Modal::begin("profile-c-channel", "e1", "through");
    m.go();
    assert!(m.ed.drag_stopped_in_move());
    m.click(DVec2::ZERO);
    assert_eq!(m.points(), m.start);
    assert!(m.ed.out.notice.is_none() && !m.ed.undo());
}

/// X or Y pressed after a stop that has cleared (the preview is at the pointer): toggled on and
/// off, it ends where it was.
#[test]
fn an_axis_lock_toggled_after_a_recovered_stop_loses_nothing() {
    use crate::tools::ToolKey;
    let mut m = Modal::begin("bracket-l-holes", "e5", "long-nw");
    m.go();
    assert!(m.ed.drag_stopped_in_move());
    let before = m.points();
    m.key(ToolKey::X);
    m.key(ToolKey::X);
    for (a, b) in m.points().iter().zip(&before) {
        assert!(a.distance(*b) < 1e-6, "{a} against {b}");
    }
}

/// Stopped moves with a lock pressed at the end of their way: the key and its axis.
const LOCKS: [(&str, &str, &str, crate::tools::ToolKey, DVec2); 4] = [
    (
        "bracket-lug",
        "e8",
        "long-sw",
        crate::tools::ToolKey::Y,
        DVec2::Y,
    ),
    (
        "bracket-lug",
        "e10",
        "long-sw",
        crate::tools::ToolKey::Y,
        DVec2::Y,
    ),
    (
        "profile-stepped-shaft",
        "e14",
        "long-sw",
        crate::tools::ToolKey::X,
        DVec2::X,
    ),
    (
        "bracket-gusset",
        "e4",
        "through",
        crate::tools::ToolKey::Y,
        DVec2::Y,
    ),
];

/// Dimension `dim` of corpus sketch `name` typed at `factor` times its value: the drawing
/// before, and after where the edit went.
fn typed_longer(name: &str, dim: &str, factor: f64) -> (Document, Option<Document>) {
    let sketch = sketches(false)
        .into_iter()
        .find(|s| s.name == name)
        .unwrap();
    let doc = opened(&sketch.doc).unwrap();
    let (id, value) = doc
        .constraints()
        .find(|(id, _)| id.to_string() == dim)
        .map(|(id, c)| (id, c.value().unwrap()))
        .unwrap();
    let mut ed = Editor::new(doc.clone());
    let went = ed.set_dimension(id, value * factor).is_ok();
    (doc, went.then_some(ed.doc))
}

/// The lines of `before` that point the other way in `after`.
fn turned_round(before: &Document, after: &Document) -> Vec<EntityId> {
    before
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Line { a, b } => {
                let was = before.point(b).ok()? - before.point(a).ok()?;
                let now = after.point(b).ok()? - after.point(a).ok()?;
                (was.dot(now) < 0.0).then_some(id)
            }
            _ => None,
        })
        .collect()
}

/// plan-two-rooms: a bedroom and a bathroom sharing a wall, a room's depth (4 m) typed as
/// 40 m: the other walls stay the way round they were. (A solve whose steps may go as far as
/// the typed length, tried for #768, carried corners held a Distance from a point past it:
/// the bedroom's depth (c6) mirrored the bathroom below its south wall, the bathroom's (c20)
/// turned ten lines end for end.)
#[test]
fn a_room_typed_longer_leaves_its_neighbour_the_right_way_up() {
    for dim in ["c6", "c20"] {
        let (before, after) = typed_longer("plan-two-rooms", dim, 10.0);
        let Some(after) = after else { continue };
        let turned = turned_round(&before, &after);
        assert!(
            turned.is_empty(),
            "{dim} x10: lines turned end for end: {turned:?}"
        );
    }
}

/// bracket-lug: its 60 mm base typed as 1.8 m, the head stays the way round it was drawn.
/// (The wider step bound tried for #768 landed it inside out: a flank tangent on the other
/// side, the arc swept 305° instead of 154°, the flanks crossing.)
#[test]
fn a_base_typed_longer_keeps_the_lug_head_the_right_way_round() {
    let (before, after) = typed_longer("bracket-lug", "c6", 30.0);
    let after = after.expect("lands on main and on the PR");
    for (_, c) in before.constraints() {
        if let (Some(was), Some(now)) = (way_round(&before, c), way_round(&after, c)) {
            assert!(!was.flipped(now), "{c:?} changed side: {was:?} -> {now:?}");
        }
    }
}

/// The typed-size sweep (#768): every length dimension of every corpus sketch typed at
/// each of `FACTORS` times its value, one edit from the drawing as saved. One line per edit:
/// `T sketch dim factor result turned_round flipped turned stretched swapped moved travel`,
/// where `result` is ok
/// or the refusal, `turned_round` the lines pointing the other way after, `flipped` the
/// relations met the other way round (`way_round`), `turned` the lines whose direction
/// changed by over 1e-5 rad, and `stretched` those whose length changed by over 1e-5 of it
/// (coarser than the solver's bar, so round-off isn't counted), and `swapped` the
/// distances between points that now point the other way, `moved` and `travel` how many
/// points moved and how far in all. Two builds' runs are compared line by line.
#[test]
#[ignore]
fn typed_size_sweep() {
    const FACTORS: [f64; 11] = [
        0.2, 0.5, 0.8, 1.2, 1.5, 3.0, 10.0, 30.0, 100.0, 300.0, 1000.0,
    ];
    let lines_of = |doc: &Document| -> Vec<(EntityId, DVec2)> {
        doc.iter()
            .filter_map(|(id, e)| match e.kind {
                EntityKind::Line { a, b } => Some((id, doc.point(b).ok()? - doc.point(a).ok()?)),
                _ => None,
            })
            .collect()
    };
    for sketch in sketches(false) {
        let Ok(doc) = opened(&sketch.doc) else {
            continue;
        };
        let dims: Vec<(drift_core::ConstraintId, f64)> = doc
            .constraints()
            .filter(|(id, c)| {
                !doc.is_driven(*id)
                    && matches!(
                        c,
                        Constraint::Distance { .. }
                            | Constraint::HorizontalDistance { .. }
                            | Constraint::VerticalDistance { .. }
                            | Constraint::PointLineDistance { .. }
                    )
            })
            .filter_map(|(id, c)| Some((id, c.value()?)))
            .filter(|(_, v)| *v > 0.0)
            .collect();
        let before = lines_of(&doc);
        for (id, value) in dims {
            for factor in FACTORS {
                let mut ed = Editor::new(doc.clone());
                let result = match ed.set_dimension(id, value * factor) {
                    Ok(()) => "ok".to_owned(),
                    Err(e) => format!("{e:?}")
                        .split(['(', ' '])
                        .next()
                        .unwrap_or("err")
                        .to_owned(),
                };
                let after: HashMap<EntityId, DVec2> = lines_of(&ed.doc).into_iter().collect();
                let (mut round, mut turned, mut stretched) = (0, 0, 0);
                for (line, was) in &before {
                    let Some(now) = after.get(line) else {
                        continue;
                    };
                    let (lw, ln) = (was.length(), now.length());
                    if lw == 0.0 || ln == 0.0 {
                        continue;
                    }
                    if was.dot(*now) < 0.0 {
                        round += 1;
                    }
                    if (was / lw).perp_dot(*now / ln).abs() > 1e-5 {
                        turned += 1;
                    }
                    if (ln - lw).abs() > 1e-5 * lw {
                        stretched += 1;
                    }
                }
                let flipped = doc
                    .constraints()
                    .filter(|(_, c)| {
                        matches!((way_round(&doc, c), way_round(&ed.doc, c)),
                            (Some(was), Some(now)) if was.flipped(now))
                    })
                    .count();
                // (A distance between points is met from either side: its points swapped.)
                let ends = |d: &Document, a: EntityId, b: EntityId| -> Option<DVec2> {
                    Some(d.ref_point(b)? - d.ref_point(a)?)
                };
                let swapped = doc
                    .constraints()
                    .filter(|(other, c)| match **c {
                        Constraint::Distance { a, b, .. } if *other != id => {
                            matches!((ends(&doc, a, b), ends(&ed.doc, a, b)),
                                (Some(was), Some(now)) if was.dot(now) < 0.0)
                        }
                        _ => false,
                    })
                    .count();
                // (How many points moved, and how far in all: a neighbour pushed whole
                // reshapes nothing, but moves.)
                let (mut moved, mut travel) = (0, 0.0);
                for (p, e) in doc.iter() {
                    if let (EntityKind::Point(was), Ok(now)) = (e.kind, ed.doc.point(p)) {
                        let d = was.distance(now);
                        if d > 1e-6 * (1.0 + was.length()) {
                            moved += 1;
                            travel += d;
                        }
                    }
                }
                println!(
                    "T {} {id} {factor} {result} {round} {flipped} {turned} {stretched} {swapped} \
                     {moved} {travel:.3}",
                    sketch.name
                );
            }
        }
    }
}
