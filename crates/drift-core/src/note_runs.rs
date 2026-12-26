//! Parts of a note's text set otherwise than the rest: bold, italic or underlined, or not.

use std::ops::Range;

use crate::NoteStyle;

/// A part of a note's text that is set its own way. Places and lengths are in characters of the
/// text as it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoteRun {
    pub at: usize,
    pub len: usize,
    /// What it is, whatever the note is; `None`: as the note is.
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
}

impl NoteRun {
    pub fn end(&self) -> usize {
        self.at.saturating_add(self.len)
    }

    fn sets_nothing(&self) -> bool {
        self.bold.is_none() && self.italic.is_none() && self.underline.is_none()
    }

    fn alike(&self, o: &Self) -> bool {
        (self.bold, self.italic, self.underline) == (o.bold, o.italic, o.underline)
    }

    /// Whether it is `kind`, where it says.
    pub fn is(&self, kind: RunKind) -> Option<bool> {
        *self.clone().of(kind)
    }

    fn of(&mut self, kind: RunKind) -> &mut Option<bool> {
        match kind {
            RunKind::Bold => &mut self.bold,
            RunKind::Italic => &mut self.italic,
            RunKind::Underline => &mut self.underline,
        }
    }
}

/// What a part of a note can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Bold,
    Italic,
    Underline,
}

/// A stretch of a note's text all set alike, as bytes of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub bytes: Range<usize>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// The most parts a note has.
pub const MOST_RUNS: usize = 500;

/// `runs` in order, within `chars` characters, none over another, none that sets nothing, and
/// neighbours alike made one.
pub fn settled_runs(mut runs: Vec<NoteRun>, chars: usize) -> Vec<NoteRun> {
    runs.sort_by_key(|r| r.at);
    let mut out: Vec<NoteRun> = Vec::new();
    for mut r in runs {
        let from = out.last().map_or(0, NoteRun::end).max(r.at);
        r.len = r.end().min(chars).saturating_sub(from);
        r.at = from;
        if r.len == 0 || r.sets_nothing() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.end() == r.at && last.alike(&r) => last.len += r.len,
            _ => out.push(r),
        }
    }
    out.truncate(MOST_RUNS);
    out
}

/// What became of `runs` when the text `old` was made `new`, the caret then after `caret`
/// characters: what is typed takes the style of what it was typed after, or over.
pub fn followed_runs(runs: &[NoteRun], old: &str, new: &str, caret: Option<usize>) -> Vec<NoteRun> {
    let (was, now): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let same = |a: &mut dyn Iterator<Item = (&char, &char)>| a.take_while(|(a, b)| a == b).count();
    let prefix = same(&mut was.iter().zip(&now));
    let suffix = same(&mut was.iter().rev().zip(now.iter().rev()));
    let short = was.len().min(now.len());
    // (Of repeated letters, any could be the one typed or taken out: where the caret is says.)
    let (prefix, suffix) = if prefix + suffix <= short {
        (prefix, suffix)
    } else {
        let after = caret.map_or(suffix.min(short - prefix.min(short)), |c| {
            now.len().saturating_sub(c)
        });
        let suffix = after.clamp(short.saturating_sub(prefix), suffix.min(short));
        (short - suffix, suffix)
    };
    replaced_runs(
        runs,
        prefix..was.len() - suffix,
        now.len() - prefix - suffix,
        now.len(),
    )
}

/// What became of `runs` when the characters `part` of a text were made `with` others, `count`
/// characters in all then: those take the style of the first of what they are in place of, or of
/// what they come after.
pub fn replaced_runs(
    runs: &[NoteRun],
    part: Range<usize>,
    with: usize,
    count: usize,
) -> Vec<NoteRun> {
    let (p, q, r) = (part.start, part.end, part.start + with);
    let past = |i: usize| i - q + r;
    let start = |s: usize| match s {
        s if s < p => s,
        s if s == p && (q > p || p == 0) => s,
        s if s < q || s == p => r,
        s => past(s),
    };
    let end = |e: usize| match e {
        e if e < p => e,
        e if e == p => {
            if q == p {
                r
            } else {
                e
            }
        }
        e if e < q => r,
        e => past(e),
    };
    let moved = runs.iter().map(|run| {
        let (a, b) = (start(run.at), end(run.end()));
        NoteRun {
            at: a,
            len: b.saturating_sub(a),
            ..*run
        }
    });
    settled_runs(moved.collect(), count)
}

impl NoteStyle {
    /// As a note with `text` keeps it, so that equal ones compare equal.
    pub fn settle(&mut self, text: &str) {
        self.settle_rest();
        if !self.runs.is_empty() {
            let runs = std::mem::take(&mut self.runs);
            self.runs = settled_runs(runs, text.chars().count());
        }
    }

    /// What it sets of the whole note, as it is kept.
    pub(crate) fn settle_rest(&mut self) {
        // (As the font has it is what it is with nothing set.)
        self.spacing = self.spacing.filter(|s| (s - 1.0).abs() > 1e-9);
        let turn = self.angle.rem_euclid(360.0);
        self.angle = if turn < 360.0 { turn } else { 0.0 };
    }

    /// It without what is each note's own: the width it wraps to, how it is turned, and its
    /// parts.
    pub fn shared(&self) -> Self {
        Self {
            wrap: None,
            angle: 0.0,
            runs: Vec::new(),
            ..self.clone()
        }
    }

    /// It with all but what is each note's own as `from` has it.
    pub fn like(&self, from: &Self) -> Self {
        Self {
            wrap: self.wrap,
            angle: self.angle,
            runs: self.runs.clone(),
            ..from.clone()
        }
    }

    fn whole(&self, kind: RunKind) -> bool {
        match kind {
            RunKind::Bold => self.bold,
            RunKind::Italic => self.italic,
            RunKind::Underline => self.underline,
        }
    }

    /// Whether the characters `part` of the text are `kind`: all, none, or some (`None`).
    pub fn is_all(&self, kind: RunKind, part: Range<usize>) -> Option<bool> {
        let whole = self.whole(kind);
        let (mut any, mut on, mut at) = (false, true, part.start);
        let mut seen = |v: bool| {
            any |= v;
            on &= v;
        };
        for r in &self.runs {
            let mut r = *r;
            let (a, b) = (r.at.max(part.start), r.end().min(part.end));
            if a >= b {
                continue;
            }
            if a > at {
                seen(whole);
            }
            seen(r.of(kind).unwrap_or(whole));
            at = b;
        }
        if at < part.end || part.is_empty() {
            seen(whole);
        }
        (any == on).then_some(on)
    }

    /// The whole note made `kind`, or not, its parts with it.
    pub fn set_whole(&mut self, kind: RunKind, on: bool) {
        *match kind {
            RunKind::Bold => &mut self.bold,
            RunKind::Italic => &mut self.italic,
            RunKind::Underline => &mut self.underline,
        } = on;
        for r in &mut self.runs {
            *r.of(kind) = None;
        }
        let far = self.runs.last().map_or(0, NoteRun::end);
        self.runs = settled_runs(std::mem::take(&mut self.runs), far);
    }

    /// The characters `part` made `kind`, or not.
    pub fn set_part(&mut self, kind: RunKind, part: Range<usize>, on: bool) {
        let set = Some(on).filter(|on| *on != self.whole(kind));
        // Every stretch cut at the part's ends, and those between that have no run given one.
        let mut out = Vec::new();
        let mut at = part.start;
        let plain = |from: usize, to: usize, out: &mut Vec<NoteRun>| {
            if from < to {
                let mut r = NoteRun {
                    at: from,
                    len: to - from,
                    ..Default::default()
                };
                *r.of(kind) = set;
                out.push(r);
            }
        };
        for r in std::mem::take(&mut self.runs) {
            let cuts = [
                (r.at, r.end().min(part.start), false),
                (r.at.max(part.start), r.end().min(part.end), true),
                (r.at.max(part.end), r.end(), false),
            ];
            for (a, b, inside) in cuts {
                if a >= b {
                    continue;
                }
                let mut piece = NoteRun {
                    at: a,
                    len: b - a,
                    ..r
                };
                if inside {
                    plain(at, a, &mut out);
                    at = b;
                    *piece.of(kind) = set;
                }
                out.push(piece);
            }
        }
        plain(at, part.end, &mut out);
        let far = out.iter().map(NoteRun::end).max().unwrap_or(0);
        self.runs = settled_runs(out, far);
    }

    /// `text` in stretches each set alike, in order: all of it, whatever its parts say, and one
    /// even if there is no text.
    pub fn spans(&self, text: &str) -> Vec<Span> {
        let of = |r: Option<&NoteRun>, bytes: Range<usize>| Span {
            bytes,
            bold: r.and_then(|r| r.bold).unwrap_or(self.bold),
            italic: r.and_then(|r| r.italic).unwrap_or(self.italic),
            underline: r.and_then(|r| r.underline).unwrap_or(self.underline),
        };
        if self.runs.is_empty() {
            return vec![of(None, 0..text.len())];
        }
        let places: Vec<usize> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        let chars = places.len() - 1;
        let runs = settled_runs(self.runs.clone(), chars);
        let mut out: Vec<Span> = Vec::new();
        let mut push = |s: Span| match out.last_mut() {
            Some(l) if (l.bold, l.italic, l.underline) == (s.bold, s.italic, s.underline) => {
                l.bytes.end = s.bytes.end;
            }
            _ => out.push(s),
        };
        let mut at = 0;
        for r in &runs {
            if r.at > at {
                push(of(None, places[at]..places[r.at]));
            }
            push(of(Some(r), places[r.at]..places[r.end()]));
            at = r.end();
        }
        if at < chars || chars == 0 {
            push(of(None, places[at]..text.len()));
        }
        out
    }
}

/// The angle on the paper (degrees) of a note set at `angle` in a model turned by `turn` there: a
/// level note stays level, and one set to follow something still does, never upside down.
pub fn angle_on_paper(angle: f64, turn: crate::QuarterTurn) -> f64 {
    if angle == 0.0 || turn == crate::QuarterTurn::None {
        return angle;
    }
    let a = (angle + turn.degrees() + 90.0).rem_euclid(180.0) - 90.0;
    if a <= -90.0 + 1e-9 { a + 180.0 } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(at: usize, len: usize) -> NoteRun {
        NoteRun {
            at,
            len,
            bold: Some(true),
            ..Default::default()
        }
    }

    fn style(runs: &[NoteRun]) -> NoteStyle {
        NoteStyle {
            runs: runs.to_vec(),
            ..Default::default()
        }
    }

    /// The bold words of `new`, from those of "SEE DETAIL 5" with DETAIL bold.
    fn typed(new: &str, caret: Option<usize>) -> String {
        let runs = followed_runs(&[bold(4, 6)], "SEE DETAIL 5", new, caret);
        let c: Vec<char> = new.chars().collect();
        runs.iter()
            .map(|r| c[r.at..r.end()].iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn a_bold_word_stays_bold_as_the_text_round_it_is_typed() {
        assert_eq!(typed("PLEASE SEE DETAIL 5", Some(7)), "DETAIL");
        assert_eq!(typed("SEE DETAIL 5 AND 6", Some(18)), "DETAIL");
        // At its end it goes on; at its start what is typed is as what is before it.
        assert_eq!(typed("SEE DETAILS 5", Some(11)), "DETAILS");
        assert_eq!(typed("SEE A DETAIL 5", Some(6)), "DETAIL");
        assert_eq!(typed("SEE DETIL 5", Some(7)), "DETIL");
        assert_eq!(typed("SEE É DETAIL 5", Some(6)), "DETAIL");
        // Typed over, whole or in part, it is as its first letter was.
        assert_eq!(typed("SEE NOTE 5", Some(8)), "NOTE");
        assert_eq!(typed("SEE  5", Some(4)), "");
        assert_eq!(typed("", Some(0)), "");
        // A change taken back, the caret anywhere.
        let was = "XSEE DETAIL 5";
        let back = followed_runs(&[bold(5, 6)], was, "SEE DETAIL 5", Some(12));
        assert_eq!(back, [bold(4, 6)]);
        // One more of the same letters: the caret says which it is.
        let more = |caret| followed_runs(&[bold(0, 2)], "AAB", "AAAB", caret);
        assert_eq!(more(Some(3)), [bold(0, 3)]);
        let after = followed_runs(&[bold(0, 1)], "AAB", "AAAB", Some(3));
        assert_eq!(after, [bold(0, 1)], "typed after the plain one");
    }

    #[test]
    fn a_part_is_set_and_taken_back() {
        let mut s = NoteStyle::default();
        s.set_part(RunKind::Bold, 4..10, true);
        assert_eq!(s.runs, [bold(4, 6)]);
        s.set_part(RunKind::Italic, 8..12, true);
        assert_eq!(s.runs.len(), 3);
        assert_eq!(s.is_all(RunKind::Bold, 4..10), Some(true));
        assert_eq!(s.is_all(RunKind::Bold, 3..10), None);
        assert_eq!(s.is_all(RunKind::Bold, 0..4), Some(false));
        assert_eq!(s.is_all(RunKind::Italic, 8..12), Some(true));
        s.set_part(RunKind::Italic, 8..12, false);
        assert_eq!(s.runs, [bold(4, 6)]);
        // In a bold note a part is made plain; and the whole, set, takes its parts with it.
        let mut s = NoteStyle {
            bold: true,
            ..Default::default()
        };
        s.set_part(RunKind::Bold, 0..3, false);
        assert_eq!(s.is_all(RunKind::Bold, 0..3), Some(false));
        s.set_whole(RunKind::Bold, true);
        assert!(s.runs.is_empty() && s.bold);
    }

    #[test]
    fn whatever_its_parts_are_the_text_is_all_there_once() {
        let odd = [
            bold(3, usize::MAX),
            bold(0, 2),
            bold(1, 5),
            NoteRun::default(),
            bold(90, 4),
            NoteRun {
                underline: Some(true),
                ..bold(usize::MAX, 1)
            },
        ];
        for text in ["", "é", "ÅÄÖ\nåäö", "PLAIN TEXT"] {
            let s = style(&odd);
            let mut at = 0;
            for span in s.spans(text) {
                assert_eq!(span.bytes.start, at);
                assert!(text.get(span.bytes.clone()).is_some());
                at = span.bytes.end;
            }
            assert_eq!(at, text.len());
            let mut kept = s.clone();
            kept.settle(text);
            assert_eq!(kept.spans(text), s.spans(text));
            assert!(kept.runs.iter().all(|r| r.end() <= text.chars().count()));
        }
        assert_eq!(style(&[]).spans("").len(), 1);
    }
}
