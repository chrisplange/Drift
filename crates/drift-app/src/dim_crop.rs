//! Sheet dimensions at a view's frame. What a view crops away isn't there to measure to, so a
//! dimension line that runs off to a cropped end stops at the frame with a break mark (its
//! value stays the true one), and a dimension with nothing left in the frame isn't drawn. A
//! dimension line or label *placed* outside the frame, of ends inside it, is left alone.

use eframe::egui::{Pos2, Rect};

use crate::annotations::{DimLayout, DimShape};

/// The part of `a`–`b` inside `r`, as fractions along it.
pub(crate) fn inside(a: Pos2, b: Pos2, r: Rect) -> Option<[f32; 2]> {
    let d = b - a;
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for (from, step, min, max) in [(a.x, d.x, r.min.x, r.max.x), (a.y, d.y, r.min.y, r.max.y)] {
        if step.abs() < 1e-6 {
            if from < min || from > max {
                return None;
            }
            continue;
        }
        let (s, t) = ((min - from) / step, (max - from) / step);
        lo = lo.max(s.min(t));
        hi = hi.min(s.max(t));
    }
    (lo <= hi).then_some([lo, hi])
}

/// `l` as seen through a view whose frame is `frame` (both on screen): `None` if no part of
/// what it measures across is in the frame.
pub(crate) fn crop(mut l: DimLayout, frame: Rect) -> Option<DimLayout> {
    // (Geometry on the frame itself is in it.)
    let frame = frame.expand(0.5);
    let mut label_on = None;
    match &mut l.shape {
        DimShape::Linear { p, d, start, ends } => {
            let cut = p.map(|q| !frame.contains(q));
            if cut == [false; 2] {
                return Some(l);
            }
            let t = inside(p[0], p[1], frame)?;
            let (from, span) = (p[0], p[1] - p[0]);
            let (d0, along) = (d[0], d[1] - d[0]);
            if along.length() < 1e-3 {
                return Some(l);
            }
            let u = along.normalized();
            for i in 0..2 {
                if cut[i] {
                    // Abreast of where what it measures across leaves the frame.
                    d[i] = d0 + u * (span * t[i]).dot(u);
                    p[i] = from + span * t[i];
                    start[i] = f32::INFINITY;
                    ends[i] = None;
                }
            }
            l.cut = cut;
            label_on = Some(*d);
        }
        DimShape::Diameter { ends } => {
            let cut = ends.map(|q| !frame.contains(q));
            if cut == [false; 2] {
                return Some(l);
            }
            let t = inside(ends[0], ends[1], frame)?;
            let (from, span) = (ends[0], ends[1] - ends[0]);
            for i in 0..2 {
                if cut[i] {
                    ends[i] = from + span * t[i];
                }
            }
            l.cut = cut;
            label_on = Some(*ends);
        }
        DimShape::Radius { tip, from, .. } => {
            if frame.contains(*tip) {
                return Some(l);
            }
            let t = inside(*from, *tip, frame)?;
            let (a, span) = (*from, *tip - *from);
            let outside = !frame.contains(*from);
            *from = a + span * t[0];
            *tip = a + span * t[1];
            l.cut = [outside, true];
            label_on = outside.then_some([*from, *tip]);
        }
        DimShape::Angular { .. } => {}
    }
    // The break marks stand inside the frame, not across it.
    let mark = l.style.arrow_len.max(1.0) * 0.5;
    let cut = l.cut;
    let inset = |[a, b]: [Pos2; 2]| {
        let span = b - a;
        let n = cut.iter().filter(|c| **c).count() as f32;
        if span.length() <= mark * (n + 1.0) {
            return [a, b];
        }
        let by = span.normalized() * mark;
        [
            if cut[0] { a + by } else { a },
            if cut[1] { b - by } else { b },
        ]
    };
    match &mut l.shape {
        DimShape::Linear { p, d, .. } => {
            *d = inset(*d);
            *p = inset(*p);
        }
        DimShape::Diameter { ends } => *ends = inset(*ends),
        DimShape::Radius { tip, from, .. } => [*from, *tip] = inset([*from, *tip]),
        DimShape::Angular { .. } => {}
    }
    // A label past a cut end comes back to the middle of what is left (not one dragged off
    // its line, which stays where it was put: #780).
    if let Some([a, b]) = label_on.filter(|_| l.off_line.is_none()) {
        let len = (b - a).length();
        let u = if len > 1e-3 {
            (b - a) / len
        } else {
            return Some(l);
        };
        let along = (l.text_pos - a).dot(u);
        if (l.cut[0] && along < 0.0) || (l.cut[1] && along > len) {
            let by = u * (len / 2.0 - along);
            l.text_pos += by;
            l.handle += by;
            l.text_rect = l.text_rect.translate(by);
        }
    }
    Some(l)
}
