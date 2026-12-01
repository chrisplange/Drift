//! A glyph whose outline panics in read-fonts (#583) is left out of text, and is no crash:
//! the panic hook under it (the app's crash log) never sees that panic, and the glyph isn't
//! drawn again, since text is outlined every frame. Its own test binary: it sets panic hooks.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use drift_core::DVec2;
use drift_draft::outline::{builtin_font, contours_in};

/// The built-in sans with six byte edits (found by drift-edit's `mutated_font_never_panics`):
/// it loads, but outlining one of its glyphs panics inside read-fonts.
fn damaged_sans() -> Vec<u8> {
    let mut bytes = builtin_font(false).to_vec();
    let edits: [(usize, u8, u8); 6] = [
        (1823046490283421517, 99, 0),
        (143604049210230448, 225, 0),
        (3079173110175982546, 255, 0),
        (10546608045420592336, 14, 0),
        (4630267321163896457, 10, 0),
        (15123628567582883, 140, 0),
    ];
    // As hostile_inputs.rs mutates (only the kinds these edits use).
    for (at, kind, value) in edits {
        let i = at % bytes.len();
        match kind % 6 {
            2 => {
                bytes.remove(i);
            }
            3 => bytes.insert(i, value),
            4 => bytes.truncate(i),
            _ => unreachable!(),
        }
    }
    bytes
}

/// Put a hook over the one there that counts panics, then hands them on.
fn count_panics(count: &Arc<AtomicUsize>) {
    let count = count.clone();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        count.fetch_add(1, Ordering::SeqCst);
        before(info);
    }));
}

#[test]
fn a_damaged_glyph_is_left_out_quietly_and_once() {
    let text = "Hello, wörld 0123 ÆŒ€ ﬁ\u{FFFD}";
    // The crash log's place: under everything.
    let crash_log = Arc::new(AtomicUsize::new(0));
    count_panics(&crash_log);
    // Outlining puts its hook over it.
    let sans = builtin_font(false);
    assert!(!contours_in(&sans, 0, "H", 10.0, DVec2::ZERO, 0.0, 0.0).is_empty());
    // A hook over that one sees every panic.
    let all = Arc::new(AtomicUsize::new(0));
    count_panics(&all);

    let damaged = damaged_sans();
    let first = contours_in(&damaged, 0, text, 10.0, DVec2::ZERO, 0.0, 0.0);
    let panicked = all.load(Ordering::SeqCst);
    assert!(
        panicked > 0,
        "a glyph of the damaged font panics read-fonts"
    );
    assert!(!first.is_empty(), "the other letters are still drawn");

    // The next frame draws the same text: the damaged glyph isn't drawn again.
    let again = contours_in(&damaged, 0, text, 10.0, DVec2::ZERO, 0.0, 0.0);
    assert_eq!(
        all.load(Ordering::SeqCst),
        panicked,
        "no glyph panics twice"
    );
    assert_eq!(again, first);

    // The crash log never heard of it, but still hears of any other panic.
    assert_eq!(crash_log.load(Ordering::SeqCst), 0);
    let _ = std::panic::catch_unwind(|| std::panic::panic_any("a real bug"));
    assert_eq!(crash_log.load(Ordering::SeqCst), 1);
}
