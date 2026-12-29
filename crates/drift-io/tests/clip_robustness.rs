//! Clipping imported artwork (`drift_io::clip`) never panics, hangs or blows the stack,
//! whatever the paths and clips are: points far out, at infinity or NaN, rings that cross
//! themselves or have no area, paths of one point, many segments. A PDF or SVG decides all of
//! this, so the clipper sees it as it comes (#441).
//!
//! In the style of `import_robustness.rs` (time box, stack size), but the inputs are made
//! from a synthetic set of coordinates rather than mutated files: the importers'
//! own mutation tests reach the clipper only through what survives their parsers.

use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use drift_core::DVec2;
use drift_io::clip::{Clip, ClipCount, FillRule, clip_paint, clip_painted, shows_text, uncovered};
use drift_io::vector::{Seg, Subpath};
use proptest::prelude::*;

/// How long one clipping may take (debug builds are slow).
const TIME_BOX: Duration = Duration::from_secs(20);
/// The stack the app's main thread has on Windows (1 MB); debug builds get more.
const STACK: usize = if cfg!(debug_assertions) {
    16 << 20
} else {
    1 << 20
};

/// Run `f` on a thread with the app's stack, failing the test if it panics or overruns.
fn survives(what: &str, f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            f();
            let _ = tx.send(());
        })
        .expect("thread starts");
    match rx.recv_timeout(TIME_BOX) {
        Ok(()) => {
            let _ = handle.join();
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = handle.join();
            panic!("{what}: clipping panicked");
        }
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("{what}: took longer than {TIME_BOX:?}"),
    }
}

/// Coordinates a file can hold: ordinary ones, and the hostile ones.
fn coord(n: u8) -> f64 {
    const ODD: [f64; 12] = [
        0.0,
        -0.0,
        1e-300,
        5e-324,
        1e308,
        -1e308,
        f64::MAX,
        f64::MIN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        1e15,
    ];
    if n < 200 {
        // Mostly a small grid, so paths meet, cross and run along each other.
        f64::from(n % 20) * 10.0 - 50.0
    } else {
        ODD[usize::from(n - 200) % ODD.len()]
    }
}

fn point(x: u8, y: u8) -> DVec2 {
    DVec2::new(coord(x), coord(y))
}

type Coords = (u8, u8);
type SegSpec = (u8, Coords, Coords, Coords);
type PathSpec = (Coords, Vec<SegSpec>, bool);
/// A named case: what is painted, and the clips it is painted through.
type Case = (&'static str, Vec<Subpath>, Vec<Vec<Subpath>>);

/// A subpath from a start, segments (a line, or a cubic when `kind` says) and a closed flag.
fn subpath(start: Coords, segs: &[SegSpec], closed: bool) -> Subpath {
    Subpath {
        start: point(start.0, start.1),
        segs: segs
            .iter()
            .map(|&(kind, a, b, p)| {
                if kind % 3 == 0 {
                    Seg::Cubic(point(a.0, a.1), point(b.0, b.1), point(p.0, p.1))
                } else {
                    Seg::Line(point(p.0, p.1))
                }
            })
            .collect(),
        closed,
    }
}

fn path_spec() -> impl Strategy<Value = PathSpec> {
    (
        any::<Coords>(),
        prop::collection::vec(any::<SegSpec>(), 0..12),
        any::<bool>(),
    )
}

fn paths(specs: &[PathSpec]) -> Vec<Subpath> {
    specs.iter().map(|(s, g, c)| subpath(*s, g, *c)).collect()
}

/// What an import does with a painted path: clip it through every clip it was drawn
/// through, then split each stroke by an opaque fill painted over it.
fn clip_all(painted: &[Subpath], clips: &[Vec<Subpath>], rect: (DVec2, DVec2), margin: f64) {
    let mut chain: Vec<Rc<Clip>> = vec![Rc::new(Clip::rect(rect.0, rect.1))];
    for c in clips {
        for clip in [Clip::from_subpaths(c), Clip::from_subpaths_winding(c)]
            .into_iter()
            .flatten()
        {
            let _ = clip.bounds();
            let _ = clip.contains(DVec2::ZERO);
            let _ = clip.covers(DVec2::new(5.0, 5.0), margin);
            chain.push(Rc::new(clip));
        }
    }
    let mut count = ClipCount::default();
    let (stroke, fill, clipped) = clip_paint(painted, &chain);
    count.add(clipped);
    let _ = clip_painted(painted, &chain, true, None);
    for rule in [FillRule::EvenOdd, FillRule::Winding] {
        let _ = clip_painted(painted, &chain, false, Some(rule));
    }
    for s in painted {
        let end = s.segs.last().map_or(s.start, Seg::end);
        let _ = shows_text(&chain, s.start, end, DVec2::new(0.0, 5.0));
        let _ = shows_text(&chain, end, end, end);
    }
    for cover in &chain {
        for s in stroke.iter().chain(&fill) {
            let _ = uncovered(s, cover, margin);
        }
    }
}

#[test]
fn odd_paths_and_clips_clip_cleanly() {
    let square = |a: f64, b: f64| Subpath {
        start: DVec2::new(a, a),
        segs: vec![
            Seg::Line(DVec2::new(b, a)),
            Seg::Line(DVec2::new(b, b)),
            Seg::Line(DVec2::new(a, b)),
        ],
        closed: true,
    };
    let (inf, nan) = (f64::INFINITY, f64::NAN);
    let cases: Vec<Case> = vec![
        ("nothing", vec![], vec![vec![]]),
        (
            "square in square",
            vec![square(0.0, 10.0)],
            vec![vec![square(2.0, 8.0)]],
        ),
        (
            "far out",
            vec![square(-1e308, 1e308)],
            vec![vec![square(-1e308, 1e308)]],
        ),
        (
            "to infinity",
            vec![square(-inf, inf)],
            vec![vec![square(0.0, inf)]],
        ),
        ("nan", vec![square(nan, 10.0)], vec![vec![square(0.0, nan)]]),
        (
            "no area",
            vec![square(5.0, 5.0)],
            vec![vec![square(3.0, 3.0)]],
        ),
        (
            "one point",
            vec![Subpath {
                start: DVec2::new(1.0, 1.0),
                segs: vec![],
                closed: true,
            }],
            vec![vec![square(0.0, 10.0)]],
        ),
        (
            "many segments",
            vec![Subpath {
                start: DVec2::ZERO,
                segs: (0..20_000)
                    .map(|i| Seg::Line(DVec2::new(f64::from(i % 97), f64::from(i % 89))))
                    .collect(),
                closed: true,
            }],
            vec![vec![square(10.0, 50.0)], vec![square(20.0, 60.0)]],
        ),
    ];
    for (name, painted, clips) in cases {
        for rect in [
            (DVec2::ZERO, DVec2::splat(100.0)),
            (DVec2::splat(nan), DVec2::splat(inf)),
            (DVec2::splat(5.0), DVec2::splat(5.0)),
        ] {
            let (painted, clips) = (painted.clone(), clips.clone());
            survives(name, move || clip_all(&painted, &clips, rect, 0.5));
        }
    }
}

proptest! {
    // 48 cases by default; `PROPTEST_CASES=5000` for a longer run.
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(48),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_paths_and_clips_clip_cleanly(
        painted in prop::collection::vec(path_spec(), 0..4),
        clips in prop::collection::vec(prop::collection::vec(path_spec(), 1..3), 0..3),
        rect in any::<(Coords, Coords)>(),
        margin in prop::sample::select(vec![0.0, 0.5, 1e-300, 1e308, f64::NAN, -1.0]),
    ) {
        let painted = paths(&painted);
        let clips: Vec<Vec<Subpath>> = clips.iter().map(|c| paths(c)).collect();
        let rect = (point(rect.0.0, rect.0.1), point(rect.1.0, rect.1.1));
        survives("random paths", move || clip_all(&painted, &clips, rect, margin));
    }
}
