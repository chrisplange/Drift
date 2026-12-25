//! Linear dimensions that end up on one line, drawn as one chain (#781). Laid out alone, each
//! dimension draws its own extension lines, arrowheads and dimension line, so where two meet
//! the parts are drawn twice: a narrow one's flipped arrow on its neighbour's, two extension
//! lines at one point, a label's stub along the next dimension's line. This goes by what is
//! drawn, not by what the dimensions are attached to, so dimensions that only happen to line
//! up are merged too.
//!
//! Lined up: parallel dimension lines at the same offset (within [`TOL`], on the map they are
//! laid out on), in the same style, and alike by the caller's key (colour, driven, shown).
//! Among them:
//! - one extension line where two meet, as long as all of them together;
//! - one arrowhead per side at a point (back-to-back arrows both stay, and so do two
//!   different heads);
//! - each stretch of dimension line drawn once, and a gap shorter than an arrow closed.
//!
//! Which dimension draws a shared part depends only on the layout and the order given, never
//! on what is picked or hovered: a dimension drawn in a state of its own is drawn whole (see
//! [`crate::annotations::paint_dimension`]), on top.

use eframe::egui::{Pos2, Vec2};

use crate::annotations::{DimLayout, DimShape, head_inset};
use drift_core::ArrowStyle;

/// How near (points on the layout's map) two parts are to count as one.
pub const TOL: f32 = 0.75;

/// What a linear dimension in a chain draws itself: the rest its neighbours draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChainPlan {
    /// The end marks it leaves to a neighbour that draws the same one.
    pub skip_arrow: [bool; 2],
    /// Its extension lines, overshoot and all (`None`: drawn by a neighbour, or none).
    pub ext: [Option<[Pos2; 2]>; 2],
    /// The stretches of dimension line it draws, already stopped short inside closed heads.
    pub line: Vec<[Pos2; 2]>,
}

impl ChainPlan {
    /// Taken through `f` (onto the screen, or back onto paper).
    pub fn mapped(&self, f: impl Fn(Pos2) -> Pos2) -> Self {
        Self {
            skip_arrow: self.skip_arrow,
            ext: self.ext.map(|e| e.map(|e| e.map(&f))),
            line: self.line.iter().map(|s| s.map(&f)).collect(),
        }
    }
}

/// One linear dimension's line, seen along a canonical direction.
struct Line {
    index: usize,
    /// The canonical direction (x ≥ 0) and the side square to it.
    u: Vec2,
    n: Vec2,
    angle: f32,
    offset: f32,
}

fn canonical(u: Vec2) -> Vec2 {
    if u.x < -1e-6 || (u.x.abs() <= 1e-6 && u.y < 0.0) {
        -u
    } else {
        u
    }
}

fn dir(a: Pos2, b: Pos2) -> Vec2 {
    let v = b - a;
    if v.length() > 1e-6 {
        v / v.length()
    } else {
        Vec2::X
    }
}

/// Dimensions on one line, drawn as one chain: their places in the slice given (in that
/// order), and the line's canonical direction and the side square to it.
pub struct LinedUp {
    pub members: Vec<usize>,
    u: Vec2,
    n: Vec2,
}

/// The linear dimensions of `dims` that line up, two or more to a group. `key` tells apart
/// dimensions that must not share parts though their style is the same (their colour,
/// whether driven, whether shown); it is given each one's index in `dims`.
pub fn lined_up<K: PartialEq>(
    dims: &[DimLayout],
    key: impl Fn(usize, &DimLayout) -> K,
) -> Vec<LinedUp> {
    let mut lines: Vec<Line> = dims
        .iter()
        .enumerate()
        .filter_map(|(index, l)| {
            let DimShape::Linear { d, .. } = &l.shape else {
                return None;
            };
            if (d[1] - d[0]).length() < 1e-3 {
                return None;
            }
            let u = canonical(dir(d[0], d[1]));
            let n = u.rot90();
            Some(Line {
                index,
                u,
                n,
                angle: u.y.atan2(u.x),
                offset: d[0].to_vec2().dot(n),
            })
        })
        .collect();
    let mut out = Vec::new();
    if lines.len() < 2 {
        return out;
    }
    lines.sort_by(|a, b| {
        a.angle
            .total_cmp(&b.angle)
            .then(a.offset.total_cmp(&b.offset))
    });
    // Runs of lines on one line (direction and offset alike, each to the one before).
    let mut runs: Vec<Vec<&Line>> = Vec::new();
    for l in &lines {
        match runs
            .last_mut()
            .and_then(|r| r.last().copied().map(|p| (r, p)))
        {
            Some((run, prev))
                if (l.angle - prev.angle).abs() < 1e-3
                    && (l.offset - run[0].offset).abs() < TOL =>
            {
                run.push(l);
            }
            _ => runs.push(vec![l]),
        }
    }
    for run in runs.into_iter().filter(|r| r.len() > 1) {
        // Within a run, the ones alike in style and key.
        let mut left: Vec<&Line> = run;
        left.sort_by_key(|l| l.index);
        while let Some(first) = left.first().copied() {
            let (group, rest): (Vec<&Line>, Vec<&Line>) = left.into_iter().partition(|l| {
                dims[l.index].style.in_chain() == dims[first.index].style.in_chain()
                    && key(l.index, &dims[l.index]) == key(first.index, &dims[first.index])
            });
            left = rest;
            if group.len() > 1 {
                out.push(LinedUp {
                    members: group.iter().map(|l| l.index).collect(),
                    u: first.u,
                    n: first.n,
                });
            }
        }
    }
    out
}

/// Give every linear dimension in `dims` that lines up with another a [`ChainPlan`] (and
/// clear any other's). `key` is as for [`lined_up`].
pub fn merge_lined_up<K: PartialEq>(dims: &mut [DimLayout], key: impl Fn(usize, &DimLayout) -> K) {
    for d in dims.iter_mut() {
        d.chain = None;
    }
    for group in lined_up(dims, key) {
        let plans = plan_group(dims, &group.members, group.u, group.n);
        for (i, plan) in group.members.into_iter().zip(plans) {
            dims[i].chain = Some(Box::new(plan));
        }
    }
}

/// A drawn end mark along the chain's line: where it is, and which way it points (+1 along
/// `u`).
struct Mark {
    t: f32,
    sign: f32,
    head: ArrowStyle,
}

impl Mark {
    /// Whether one of the two stands for both.
    fn same(&self, o: &Mark) -> bool {
        (self.t - o.t).abs() < TOL
            && self.head == o.head
            && (self.head.centred() || self.sign == o.sign)
    }
}

/// The plans for `members` (indices into `dims`, in drawing order) on one line along `u`.
fn plan_group(dims: &[DimLayout], members: &[usize], u: Vec2, n: Vec2) -> Vec<ChainPlan> {
    let style = dims[members[0]].style;
    let along = |p: Pos2| p.to_vec2().dot(u);
    let across = |p: Pos2| p.to_vec2().dot(n);
    let mut plans = vec![ChainPlan::default(); members.len()];

    // End marks: one per point and side.
    let mut kept: Vec<Mark> = Vec::new();
    for (m, &i) in members.iter().enumerate() {
        let dim = &dims[i];
        let DimShape::Linear { d, .. } = &dim.shape else {
            continue;
        };
        let ud = dir(d[0], d[1]);
        let out = if style.roomy((d[1] - d[0]).length()) {
            ud
        } else {
            -ud
        };
        for (end, direction) in [(0, -out), (1, out)] {
            if dim.cut[end] {
                continue;
            }
            let mark = Mark {
                t: along(d[end]),
                sign: direction.dot(u).signum(),
                head: style.arrows[end],
            };
            if kept.iter().any(|k| k.same(&mark)) {
                plans[m].skip_arrow[end] = true;
            } else {
                kept.push(mark);
            }
        }
    }

    // Extension lines: one where several meet, over all of their length.
    struct Ext {
        member: usize,
        end: usize,
        t: f32,
        lo: f32,
        hi: f32,
        at: Pos2,
    }
    let mut exts: Vec<Ext> = Vec::new();
    for (m, &i) in members.iter().enumerate() {
        let dim = &dims[i];
        for end in 0..2 {
            let Some([from, to]) = dim.shape.extension_line(end) else {
                continue;
            };
            let tip = to + dir(from, to) * style.overshoot;
            let (a, b) = (across(from), across(tip));
            let t = along(to);
            match exts.iter_mut().find(|e| (e.t - t).abs() < TOL) {
                Some(e) => {
                    e.lo = e.lo.min(a.min(b));
                    e.hi = e.hi.max(a.max(b));
                }
                None => exts.push(Ext {
                    member: m,
                    end,
                    t,
                    lo: a.min(b),
                    hi: a.max(b),
                    at: to,
                }),
            }
        }
    }
    for e in &exts {
        let base = e.at - n * across(e.at);
        plans[e.member].ext[e.end] = Some([base + n * e.lo, base + n * e.hi]);
    }

    // Dimension lines: each stretch once, in drawing order.
    let mut covered: Vec<(f32, f32)> = Vec::new();
    let mut pieces: Vec<Vec<(f32, f32)>> = vec![Vec::new(); members.len()];
    let mut origin: Vec<Pos2> = Vec::with_capacity(members.len());
    for (m, &i) in members.iter().enumerate() {
        let dim = &dims[i];
        let DimShape::Linear { d, .. } = &dim.shape else {
            origin.push(Pos2::ZERO);
            continue;
        };
        origin.push(d[0] - u * along(d[0]));
        let (t0, t1) = (along(d[0]), along(d[1]));
        let mut own = vec![(t0.min(t1), t0.max(t1))];
        // The stub out to a label placed beyond an end.
        let ud = dir(d[0], d[1]);
        let len = (d[1] - d[0]).length();
        let foot = (dim.text_pos - d[0]).dot(ud);
        let tf = along(d[0] + ud * foot);
        if dim.off_line.is_some() {
            // Off its line: a leader, no stub.
        } else if foot < 0.0 {
            own.push((tf.min(t0), tf.max(t0)));
        } else if foot > len {
            own.push((tf.min(t1), tf.max(t1)));
        }
        for (a, b) in own {
            for piece in subtract((a, b), &covered) {
                pieces[m].push(piece);
            }
            covered.push((a, b));
        }
    }
    // A gap shorter than an arrow, between stretches, closes: the stretch before it reaches
    // across.
    let mut all: Vec<(f32, f32, usize)> = pieces
        .iter()
        .enumerate()
        .flat_map(|(m, p)| p.iter().map(move |&(a, b)| (a, b, m)))
        .collect();
    all.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut reach = f32::NEG_INFINITY;
    let mut reach_by: Option<usize> = None;
    for &(a, b, m) in &all {
        if let Some(by) = reach_by
            && a > reach + 1e-3
            && a - reach < style.arrow_len
        {
            pieces[by].push((reach, a));
        }
        if b > reach {
            reach = b;
            reach_by = Some(m);
        }
    }
    // What is under a label that sits on the line is that dimension's own: it stops there, and
    // no neighbour's runs through its text.
    for (m, &i) in members.iter().enumerate() {
        let Some(label) = dims[i].on_line_box() else {
            continue;
        };
        let (at, far) = (along(label.center), label.half.x + label.half.y);
        let line = [at - far, at + far].map(|t| origin[m] + u * t);
        let Some((a, b)) = label.over(line[0], line[1]) else {
            continue;
        };
        let (from, to) = (at - far + a * 2.0 * far, at - far + b * 2.0 * far);
        let mut under = Vec::new();
        for (_, theirs) in pieces.iter_mut().enumerate().filter(|(k, _)| *k != m) {
            let rest = |&(a, b): &(f32, f32)| (a.max(from), b.min(to));
            under.extend(theirs.iter().map(rest).filter(|(a, b)| b - a > 1e-3));
            *theirs = theirs
                .iter()
                .flat_map(|p| subtract(*p, &[(from, to)]))
                .collect();
        }
        pieces[m].extend(under);
    }
    // Into the heads at their ends, as a lone dimension's line is, and out of every open one
    // (a neighbour's line may run on through it).
    let inset = |t: f32, sign: f32| {
        kept.iter()
            .filter(|k| (k.t - t).abs() < TOL && k.sign == sign && k.head != ArrowStyle::OpenDot)
            .map(|k| head_inset(k.head, style.arrow_len))
            .fold(0.0, f32::max)
    };
    let open: Vec<(f32, f32)> = kept
        .iter()
        .filter_map(|k| {
            let reach = head_inset(k.head, style.arrow_len);
            match k.head {
                ArrowStyle::OpenDot => Some((k.t - reach, k.t + reach)),
                // (Back from its tip, the way it doesn't point.)
                ArrowStyle::Loop if k.sign > 0.0 => Some((k.t - reach, k.t)),
                ArrowStyle::Loop => Some((k.t, k.t + reach)),
                _ => None,
            }
        })
        .collect();
    for (m, p) in pieces.into_iter().enumerate() {
        let p = p
            .into_iter()
            .map(|(a, b)| (a + inset(a, -1.0), b - inset(b, 1.0)));
        for (a, b) in p.flat_map(|piece| subtract(piece, &open)) {
            if b - a > 1e-3 {
                let o = origin[m];
                plans[m].line.push([o + u * a, o + u * b]);
            }
        }
    }
    plans
}

/// The parts of `(a, b)` that none of `covered` covers.
fn subtract((a, b): (f32, f32), covered: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = vec![(a, b)];
    for &(c, d) in covered {
        out = out
            .into_iter()
            .flat_map(|(x, y)| {
                let mut keep = Vec::new();
                if c > x + 1e-3 {
                    keep.push((x, y.min(c)));
                }
                if d < y - 1e-3 {
                    keep.push((x.max(d), y));
                }
                if c >= y || d <= x {
                    return vec![(x, y)];
                }
                keep
            })
            .filter(|(x, y)| y - x > 1e-3)
            .collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::{AnnotationColors, AnnotationState, DimStyle, Recorded, Recorder};
    use drift_core::{Constraint, EntityId};
    use eframe::egui::{Rect, pos2, vec2};

    fn painter() -> eframe::egui::Painter {
        let ctx = eframe::egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(eframe::egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        eframe::egui::Painter::new(
            ctx,
            eframe::egui::LayerId::background(),
            Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
        )
    }

    /// A horizontal dimension between x `a` and `b`, its line at y 0 and its label at `label`
    /// along it, measured from points at y 40.
    fn dim(a: f32, b: f32, label: f32) -> DimLayout {
        let style = DimStyle::default();
        DimLayout {
            id: None,
            property: None,
            constraint: Constraint::Distance {
                a: EntityId(0),
                b: EntityId(0),
                value: f64::from(b - a),
            },
            label: Default::default(),
            text_pos: pos2(label, 0.0),
            handle: pos2(label, 0.0),
            text_rect: Rect::from_center_size(pos2(label, 0.0), vec2(10.0, 8.0)),
            text_size: vec2(10.0, 8.0),
            pushed: None,
            bar: false,
            angle: 0.0,
            shape: DimShape::Linear {
                p: [pos2(a, 40.0), pos2(b, 40.0)],
                d: [pos2(a, 0.0), pos2(b, 0.0)],
                start: [style.gap; 2],
                ends: [None; 2],
            },
            driven: false,
            cut: [false; 2],
            style,
            chain: None,
            off_line: None,
        }
    }

    fn paint(dims: &[DimLayout]) -> Vec<Recorded> {
        let painter = painter();
        let rec = Recorder::new(&painter);
        let colors = AnnotationColors::new(false);
        for d in dims {
            crate::annotations::paint_dimension(&rec, d, AnnotationState::Normal, &colors);
        }
        rec.take()
    }

    fn heads(rec: &[Recorded]) -> Vec<Vec<Pos2>> {
        rec.iter()
            .filter_map(|r| match r {
                Recorded::Polygon(p) => Some(p.clone()),
                _ => None,
            })
            .collect()
    }

    fn lines(rec: &[Recorded]) -> Vec<Vec<Pos2>> {
        rec.iter()
            .filter_map(|r| match r {
                Recorded::Line(p, _) => Some(p.clone()),
                _ => None,
            })
            .collect()
    }

    /// Vertical lines (extension lines) through x.
    fn verticals_at(rec: &[Recorded], x: f32) -> usize {
        lines(rec)
            .iter()
            .filter(|l| l.len() == 2 && (l[0].x - x).abs() < 0.1 && (l[1].x - x).abs() < 0.1)
            .count()
    }

    fn same_head(a: &[Pos2], b: &[Pos2]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.distance(*q) < 0.1)
    }

    fn duplicated(hs: &[Vec<Pos2>]) -> usize {
        let mut n = 0;
        for i in 0..hs.len() {
            for j in i + 1..hs.len() {
                if same_head(&hs[i], &hs[j]) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Total length drawn along y = 0, and the longest stretch drawn twice.
    fn along_line(rec: &[Recorded]) -> (f32, f32) {
        let segs: Vec<(f32, f32)> = lines(rec)
            .iter()
            .filter(|l| l.iter().all(|p| p.y.abs() < 0.1))
            .flat_map(|l| {
                l.windows(2)
                    .map(|w| (w[0].x.min(w[1].x), w[0].x.max(w[1].x)))
                    .collect::<Vec<_>>()
            })
            .collect();
        let total = segs.iter().map(|(a, b)| b - a).sum();
        let mut twice: f32 = 0.0;
        for i in 0..segs.len() {
            for j in i + 1..segs.len() {
                let o = segs[i].1.min(segs[j].1) - segs[i].0.max(segs[j].0);
                twice = twice.max(o);
            }
        }
        (total, twice)
    }

    #[test]
    fn a_chain_draws_each_shared_part_once() {
        // 2" narrow with its label out to the left over the dimension before, then a wide
        // one, then another narrow one: as in #781's picture.
        let mut dims = vec![
            dim(0.0, 200.0, 100.0),
            dim(200.0, 206.0, 170.0),
            dim(206.0, 400.0, 300.0),
            dim(400.0, 408.0, 440.0),
        ];
        let before = paint(&dims);
        assert!(
            duplicated(&heads(&before)) > 0,
            "the case draws heads twice unmerged"
        );
        assert!(verticals_at(&before, 200.0) > 1);
        merge_lined_up(&mut dims, |_, _| ());
        let after = paint(&dims);
        assert_eq!(duplicated(&heads(&after)), 0);
        for x in [0.0, 200.0, 206.0, 400.0, 408.0] {
            assert_eq!(verticals_at(&after, x), 1, "one extension line at {x}");
        }
        let (_, twice) = along_line(&after);
        assert!(twice < 0.5, "dimension line drawn twice over {twice}");
        // Back-to-back arrows at a point two wide dimensions share both stay.
        let mut two = vec![dim(0.0, 100.0, 50.0), dim(100.0, 200.0, 150.0)];
        merge_lined_up(&mut two, |_, _| ());
        assert_eq!(heads(&paint(&two)).len(), 4);
    }

    #[test]
    fn a_lone_dimension_or_one_off_the_line_is_drawn_as_before() {
        let alone = vec![dim(0.0, 100.0, 50.0)];
        let mut merged = alone.clone();
        merge_lined_up(&mut merged, |_, _| ());
        assert!(merged[0].chain.is_none());
        let mut off = vec![dim(0.0, 100.0, 50.0), dim(100.0, 200.0, 150.0)];
        if let DimShape::Linear { d, .. } = &mut off[1].shape {
            d[0].y = 5.0;
            d[1].y = 5.0;
        }
        merge_lined_up(&mut off, |_, _| ());
        assert!(off.iter().all(|d| d.chain.is_none()));
    }

    #[test]
    fn a_different_style_or_key_is_not_merged() {
        let mut dims = vec![dim(0.0, 100.0, 50.0), dim(100.0, 200.0, 150.0)];
        dims[1].style.arrow_len += 2.0;
        merge_lined_up(&mut dims, |_, _| ());
        assert!(dims.iter().all(|d| d.chain.is_none()));
        let mut dims = vec![dim(0.0, 100.0, 50.0), dim(100.0, 200.0, 150.0)];
        merge_lined_up(&mut dims, |_, d| d.text_pos.x < 100.0);
        assert!(dims.iter().all(|d| d.chain.is_none()));
    }

    #[test]
    fn a_gap_shorter_than_an_arrow_closes() {
        let mut dims = vec![dim(0.0, 100.0, 50.0), dim(102.0, 200.0, 150.0)];
        merge_lined_up(&mut dims, |_, _| ());
        let rec = paint(&dims);
        let segs: Vec<Vec<Pos2>> = lines(&rec)
            .into_iter()
            .filter(|l| l.iter().all(|p| p.y.abs() < 0.1))
            .collect();
        assert!(
            segs.iter()
                .any(|l| l.iter().any(|p| (p.x - 100.0).abs() < 0.1)
                    && l.iter().any(|p| (p.x - 102.0).abs() < 0.1)),
            "the 2-point gap is closed: {segs:?}"
        );
        // A real gap stays open.
        let mut far = vec![dim(0.0, 100.0, 50.0), dim(140.0, 200.0, 170.0)];
        merge_lined_up(&mut far, |_, _| ());
        let (total, _) = along_line(&paint(&far));
        assert!(total < 100.0 + 60.0 + 1.0);
    }

    fn with_heads(dims: &mut [DimLayout], arrows: [ArrowStyle; 2]) {
        for d in dims.iter_mut() {
            d.style.arrows = arrows;
        }
        merge_lined_up(dims, |_, _| ());
        assert!(dims.iter().all(|d| d.chain.is_some()));
    }

    #[test]
    fn a_chain_with_different_ends_draws_both_heads_where_they_meet() {
        let pair = || vec![dim(0.0, 100.0, 50.0), dim(100.0, 200.0, 150.0)];
        // A box at each first end and a heavy tick at each second: both where they meet.
        let mut dims = pair();
        with_heads(&mut dims, [ArrowStyle::Box, ArrowStyle::HeavyTick]);
        let near = |rec: &[Recorded]| {
            heads(rec)
                .iter()
                .filter(|h| {
                    let sum = h.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2());
                    (sum / h.len() as f32 - vec2(100.0, 0.0)).length() < 0.1
                })
                .count()
        };
        assert_eq!(near(&paint(&dims)), 2);
        // The same head at both ends is drawn once there.
        let mut dims = pair();
        with_heads(&mut dims, [ArrowStyle::Box; 2]);
        assert_eq!(near(&paint(&dims)), 1);
    }

    #[test]
    fn an_open_dot_stays_open_in_a_chain() {
        let mut dims = vec![
            dim(0.0, 100.0, 50.0),
            dim(100.0, 200.0, 150.0),
            // One over both: its line runs past the ring in the middle.
            dim(0.0, 200.0, 100.0),
        ];
        with_heads(&mut dims, [ArrowStyle::OpenDot; 2]);
        let rec = paint(&dims);
        let r = head_inset(ArrowStyle::OpenDot, dims[0].style.arrow_len);
        assert!(r > 1.0);
        let along: Vec<Vec<Pos2>> = lines(&rec)
            .into_iter()
            .filter(|l| l.len() == 2 && l.iter().all(|p| p.y.abs() < 0.1))
            .collect();
        assert!(!along.is_empty());
        for l in &along {
            let (a, b) = (l[0].x.min(l[1].x), l[0].x.max(l[1].x));
            for ring in [0.0, 100.0, 200.0] {
                assert!(
                    b <= ring - r + 0.01 || a >= ring + r - 0.01,
                    "{a}..{b} in the ring at {ring}"
                );
            }
        }
        // One ring at each of the three points.
        assert_eq!(lines(&rec).iter().filter(|l| l.len() > 10).count(), 3);
    }

    #[test]
    fn no_line_runs_through_a_loop_in_a_chain_whatever_the_order() {
        let set = [
            dim(0.0, 200.0, 100.0),
            dim(0.0, 100.0, 50.0),
            dim(100.0, 200.0, 150.0),
        ];
        for order in [[0, 1, 2], [1, 2, 0], [2, 0, 1]] {
            let mut dims: Vec<DimLayout> = order.iter().map(|i| set[*i].clone()).collect();
            with_heads(&mut dims, [ArrowStyle::Loop; 2]);
            let len = dims[0].style.arrow_len;
            for l in lines(&paint(&dims)).iter().filter(|l| l.len() == 2) {
                if l.iter().any(|p| p.y.abs() > 0.1) {
                    continue;
                }
                let (a, b) = (l[0].x.min(l[1].x), l[0].x.max(l[1].x));
                assert!(
                    b <= 100.0 - len + 0.01 || a >= 100.0 + len - 0.01,
                    "{order:?}: {a}..{b}"
                );
            }
        }
    }

    #[test]
    fn a_label_off_its_line_has_a_leader_and_no_stub_in_a_chain() {
        // The narrow one's label moved off its line, out to the left over its neighbour.
        let mut dims = vec![dim(0.0, 200.0, 100.0), dim(200.0, 206.0, 170.0)];
        dims[1].off_line = Some(true);
        dims[1].text_pos = pos2(170.0, -40.0);
        dims[1].text_rect = Rect::from_center_size(dims[1].text_pos, vec2(10.0, 8.0));
        merge_lined_up(&mut dims, |_, _| ());
        let rec = paint(&dims);
        let (total, twice) = along_line(&rec);
        assert!(twice < 0.5);
        assert!(total <= 206.0 + 0.5, "no stub out to the label: {total}");
        let leaders = lines(&rec)
            .into_iter()
            .filter(|l| l.iter().any(|p| (p.y + 36.0).abs() < 0.1))
            .count();
        assert_eq!(leaders, 1, "a leader from the label's edge");
    }

    #[test]
    fn a_picked_dimension_is_drawn_whole() {
        let mut dims = vec![dim(0.0, 200.0, 100.0), dim(200.0, 206.0, 170.0)];
        merge_lined_up(&mut dims, |_, _| ());
        let painter = painter();
        let colors = AnnotationColors::new(false);
        let whole = Recorder::new(&painter);
        let mut alone = dims[1].clone();
        alone.chain = None;
        crate::annotations::paint_dimension(&whole, &alone, AnnotationState::Selected, &colors);
        let picked = Recorder::new(&painter);
        crate::annotations::paint_dimension(&picked, &dims[1], AnnotationState::Selected, &colors);
        assert_eq!(whole.take(), picked.take());
    }

    #[test]
    fn extension_lines_meeting_reach_as_far_as_both() {
        let mut dims = vec![dim(0.0, 100.0, 50.0), dim(100.0, 200.0, 150.0)];
        // The second measures from lower down.
        if let DimShape::Linear { p, .. } = &mut dims[1].shape {
            p[0].y = 80.0;
        }
        merge_lined_up(&mut dims, |_, _| ());
        let rec = paint(&dims);
        let at: Vec<Vec<Pos2>> = lines(&rec)
            .into_iter()
            .filter(|l| l.len() == 2 && l.iter().all(|p| (p.x - 100.0).abs() < 0.1))
            .collect();
        assert_eq!(at.len(), 1);
        let low = at[0].iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!(low > 75.0, "reaches down toward the lower point: {at:?}");
    }

    #[test]
    fn a_hidden_end_or_text_below_keeps_the_chain_and_a_weight_of_its_own_does_not() {
        use drift_core::{DimTextAt, ExtensionLines, LineWeight};
        let two = |f: &dyn Fn(&mut DimLayout)| {
            let mut dims = vec![dim(0.0, 200.0, 100.0), dim(200.0, 400.0, 300.0)];
            f(&mut dims[1]);
            merge_lined_up(&mut dims, |_, _| ());
            dims.iter().filter(|d| d.chain.is_some()).count()
        };
        assert_eq!(two(&|_| {}), 2);
        assert_eq!(two(&|d| d.style.text_at = DimTextAt::Below), 2);
        assert_eq!(two(&|d| d.style.extensions = ExtensionLines::End), 2);
        assert_eq!(two(&|d| d.style.weight = LineWeight(50)), 0);
    }

    #[test]
    fn no_neighbours_line_runs_through_a_value_pushed_onto_it() {
        use drift_core::DimTextAt;
        // The narrow one's value is over its neighbour's line, and neither fills behind it.
        let mut dims = vec![dim(0.0, 200.0, 40.0), dim(200.0, 215.0, 150.0)];
        for d in &mut dims {
            d.label.before = "15".into();
            d.style.text_at = DimTextAt::InLine;
            d.style.mask = false;
        }
        merge_lined_up(&mut dims, |_, _| ());
        let rec = paint(&dims);
        let mut level = 0;
        for r in &rec {
            let Recorded::Line(p, _) = r else { continue };
            if p[0].y.abs() < 0.01 && p[p.len() - 1].y.abs() < 0.01 {
                level += 1;
                for d in &dims {
                    let (a, b) = (p[0].x.min(p[1].x), p[0].x.max(p[1].x));
                    let x = d.text_pos.x;
                    assert!(b < x - 5.0 || a > x + 5.0, "{a}..{b} through {x}");
                }
            }
        }
        assert!(level >= 3, "{rec:?}");
    }

    #[test]
    fn a_neighbours_line_stays_whole_when_the_one_beside_it_is_picked() {
        // The narrow one's value is pushed onto its neighbour's line; shown as a bar, it goes
        // back to its middle, and picked it is drawn whole there.
        let mut dims = vec![dim(0.0, 200.0, 40.0), dim(200.0, 215.0, 150.0)];
        for d in &mut dims {
            d.label.before = "15".into();
            d.style.text_at = drift_core::DimTextAt::InLine;
        }
        dims[1].pushed = Some(crate::annotations::Pushed::ShownOnly);
        merge_lined_up(&mut dims, |_, _| ());
        dims[1].make_bar();
        dims[1].bar = false;
        let painter = painter();
        let rec = Recorder::new(&painter);
        let colors = AnnotationColors::new(false);
        for (d, state) in dims
            .iter()
            .zip([AnnotationState::Normal, AnnotationState::Selected])
        {
            crate::annotations::paint_dimension(&rec, d, state, &colors);
        }
        let on = |x: f32| {
            rec.items.borrow().iter().any(|r| match r {
                Recorded::Line(p, _) => {
                    let (a, b) = (p[0], p[p.len() - 1]);
                    a.y.abs() < 0.01
                        && b.y.abs() < 0.01
                        && (a.x.min(b.x)..=a.x.max(b.x)).contains(&x)
                }
                _ => false,
            })
        };
        for x in [100.0, 145.0, 150.0, 155.0, 180.0] {
            assert!(on(x), "a hole at {x}");
        }
    }
}
