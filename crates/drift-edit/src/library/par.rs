//! Library families authored by code as parametric blocks (#610).
//!
//! A family's generator draws with coordinates that are formulas of the family's values
//! (`width / 2.0 - 2.0`): each coordinate is a [`Lin`], a constant plus a multiple of each
//! value. From one such drawing ([`Par`]) come both
//!
//! - the block's sketch ([`master`]): its curves as entities, with the relations and
//!   dimensions that hold every coordinate to its formula, and
//! - the block drawn with any values ([`Par::items`]), worked out directly.
//!
//! The sketch is derived, not entered. Points whose formulas for x agree stand on one
//! vertical (a `Vertical` relation where a line joins them, else `VerticalPoints`), and the
//! same for y. Each such row or column is then placed by one dimension: from the base point
//! with its formula as the dimension's expression (`Width/2`), or, where it differs from
//! another by a constant, by a plain dimension from that one (a pillow 2″ in from the
//! mattress's edge). A relation or dimension that the ones before it already imply is left
//! out (an arc's centre follows from its ends and one of its coordinates), so the sketch is
//! fully defined and nothing in it is redundant.
//!
//! The base point is the sketch's origin. Where no curve has a point there, a lone
//! construction point marks it: a reference the dimensions measure from, which is part of
//! the sketch and not one of the block's curves (see `parametric::sketch_entities`).

use std::collections::BTreeMap;
use std::ops::{Add, Div, Mul, Neg, Sub};

use drift_core::blocks::{SHAPE_FILL, exact_rotor};
use drift_core::{
    Block, BlockItem, Constraint, DVec2, Document, EntityId, Fill, FillKind, Kind, LineKind, Shape,
    Units, ValueSet, Variable, VariableId,
};

use super::{INCH, Pen};

/// The most values a family has.
const MAX_VALUES: usize = 3;

/// Two formulas (or two of their coefficients) are the same within this.
const SAME: f64 = 1e-9;

/// A length in inches as a formula of a family's values: a constant plus a multiple of each.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Lin {
    c: f64,
    k: [f64; MAX_VALUES],
}

/// A family's value `i`, as a formula.
pub fn value(i: usize) -> Lin {
    let mut k = [0.0; MAX_VALUES];
    k[i] = 1.0;
    Lin { c: 0.0, k }
}

impl Lin {
    fn eval(&self, values: &[f64]) -> f64 {
        self.c + self.k.iter().zip(values).map(|(k, v)| k * v).sum::<f64>()
    }

    fn same(&self, other: &Lin) -> bool {
        (self.c - other.c).abs() < SAME && self.same_slope(other)
    }

    /// Whether the two differ by a constant only.
    fn same_slope(&self, other: &Lin) -> bool {
        self.k
            .iter()
            .zip(&other.k)
            .all(|(a, b)| (a - b).abs() < SAME)
    }

    fn is_constant(&self) -> bool {
        self.k.iter().all(|k| k.abs() < SAME)
    }

    /// The formula as a dimension's expression, the values by `names`: `Width/2 - 16 in`.
    fn text(&self, names: &[&str]) -> String {
        // (A positive term first, so the text doesn't open with a sign.)
        let mut terms: Vec<(f64, String)> = Vec::new();
        for (k, name) in self.k.iter().zip(names) {
            if k.abs() < SAME {
                continue;
            }
            let a = k.abs();
            let ratio = (1..=64u32).find_map(|q| {
                let p = (a * f64::from(q)).round();
                ((a * f64::from(q) - p).abs() < SAME && p >= 1.0).then_some((p as u32, q))
            });
            let term = match ratio {
                Some((1, 1)) => (*name).to_owned(),
                Some((p, 1)) => format!("{p}*{name}"),
                Some((1, q)) => format!("{name}/{q}"),
                Some((p, q)) => format!("{p}*{name}/{q}"),
                None => format!("{a}*{name}"),
            };
            terms.push((k.signum(), term));
        }
        if self.c.abs() >= SAME {
            terms.push((self.c.signum(), format!("{} in", self.c.abs())));
        }
        terms.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out = String::new();
        for (n, (sign, term)) in terms.iter().enumerate() {
            match (n, *sign < 0.0) {
                (0, false) => {}
                (0, true) => out.push('-'),
                (_, false) => out.push_str(" + "),
                (_, true) => out.push_str(" - "),
            }
            out.push_str(term);
        }
        out
    }
}

impl From<f64> for Lin {
    fn from(c: f64) -> Self {
        Lin {
            c,
            k: [0.0; MAX_VALUES],
        }
    }
}

impl Add for Lin {
    type Output = Lin;
    fn add(self, o: Lin) -> Lin {
        let mut k = self.k;
        for (a, b) in k.iter_mut().zip(o.k) {
            *a += b;
        }
        Lin { c: self.c + o.c, k }
    }
}

impl Neg for Lin {
    type Output = Lin;
    fn neg(self) -> Lin {
        self * -1.0
    }
}

impl Sub for Lin {
    type Output = Lin;
    fn sub(self, o: Lin) -> Lin {
        self + -o
    }
}

impl Add<f64> for Lin {
    type Output = Lin;
    fn add(self, o: f64) -> Lin {
        self + Lin::from(o)
    }
}

impl Sub<f64> for Lin {
    type Output = Lin;
    fn sub(self, o: f64) -> Lin {
        self + Lin::from(-o)
    }
}

impl Mul<f64> for Lin {
    type Output = Lin;
    fn mul(self, f: f64) -> Lin {
        Lin {
            c: self.c * f,
            k: self.k.map(|k| k * f),
        }
    }
}

impl Div<f64> for Lin {
    type Output = Lin;
    fn div(self, f: f64) -> Lin {
        self * (1.0 / f)
    }
}

/// A point whose coordinates are formulas.
pub type Pt = (Lin, Lin);

/// A point at plain coordinates, or at formulas.
pub fn pt(x: impl Into<Lin>, y: impl Into<Lin>) -> Pt {
    (x.into(), y.into())
}

#[derive(Clone, Copy, Debug)]
enum Curve {
    Line {
        a: Pt,
        b: Pt,
    },
    /// Counter-clockwise from `start` degrees over `sweep` degrees.
    Arc {
        c: Pt,
        r: Lin,
        start: f64,
        sweep: f64,
    },
    Circle {
        c: Pt,
        r: Lin,
    },
}

/// The direction at `degrees`, exact for quarter turns.
fn unit(degrees: f64) -> DVec2 {
    exact_rotor(degrees)
}

fn on_circle(c: Pt, r: Lin, degrees: f64) -> Pt {
    let u = unit(degrees);
    (c.0 + r * u.x, c.1 + r * u.y)
}

/// A family drawn with formulas for coordinates: what [`super::Sketch`] is for plain ones.
#[derive(Clone, Debug, Default)]
pub struct Par {
    /// Each with its pen, and whether it is drawn under the fill.
    curves: Vec<(Curve, Pen, bool)>,
    pen: Option<Pen>,
    /// Where its paper fills are: a point inside each area, of the curves not under them
    /// (false) or of those under them (true).
    paper: Vec<(Pt, bool)>,
}

impl Par {
    pub fn new() -> Self {
        Self::default()
    }

    /// Draw what follows with `pen`.
    pub fn pen(&mut self, pen: Pen) -> &mut Self {
        self.pen = Some(pen);
        self
    }

    fn push(&mut self, curve: Curve) -> &mut Self {
        self.curves
            .push((curve, self.pen.unwrap_or(Pen::Normal), false));
        self
    }

    pub fn line(&mut self, a: Pt, b: Pt) -> &mut Self {
        self.push(Curve::Line { a, b })
    }

    /// Lines through `points`, in order.
    pub fn polyline(&mut self, points: &[Pt]) -> &mut Self {
        for w in points.windows(2) {
            self.line(w[0], w[1]);
        }
        self
    }

    /// A rectangle between two corners (`x0 < x1`, `y0 < y1`).
    pub fn rect(
        &mut self,
        x0: impl Into<Lin>,
        y0: impl Into<Lin>,
        x1: impl Into<Lin>,
        y1: impl Into<Lin>,
    ) -> &mut Self {
        let (x0, y0, x1, y1) = (x0.into(), y0.into(), x1.into(), y1.into());
        self.polyline(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)])
    }

    /// A rectangle with rounded corners of radius `r` (`x0 < x1`, `y0 < y1`, and larger
    /// than its corners).
    pub fn rounded(
        &mut self,
        x0: impl Into<Lin>,
        y0: impl Into<Lin>,
        x1: impl Into<Lin>,
        y1: impl Into<Lin>,
        r: f64,
    ) -> &mut Self {
        self.rounded_sides(x0.into(), y0.into(), x1.into(), y1.into(), r, true)
    }

    /// [`rounded`](Self::rounded) without the straight part of its top side (see
    /// `Sketch::rounded_open_top`).
    pub fn rounded_open_top(
        &mut self,
        x0: impl Into<Lin>,
        y0: impl Into<Lin>,
        x1: impl Into<Lin>,
        y1: impl Into<Lin>,
        r: f64,
    ) -> &mut Self {
        self.rounded_sides(x0.into(), y0.into(), x1.into(), y1.into(), r, false)
    }

    fn rounded_sides(
        &mut self,
        x0: Lin,
        y0: Lin,
        x1: Lin,
        y1: Lin,
        r: f64,
        top: bool,
    ) -> &mut Self {
        self.line((x0 + r, y0), (x1 - r, y0));
        self.arc((x1 - r, y0 + r), r, -90.0, 90.0);
        self.line((x1, y0 + r), (x1, y1 - r));
        self.arc((x1 - r, y1 - r), r, 0.0, 90.0);
        if top {
            self.line((x1 - r, y1), (x0 + r, y1));
        }
        self.arc((x0 + r, y1 - r), r, 90.0, 90.0);
        self.line((x0, y1 - r), (x0, y0 + r));
        self.arc((x0 + r, y0 + r), r, 180.0, 90.0)
    }

    /// A counter-clockwise arc from `start` degrees over `sweep` degrees.
    pub fn arc(&mut self, c: Pt, r: impl Into<Lin>, start: f64, sweep: f64) -> &mut Self {
        assert!(sweep > 0.0, "arcs run counter-clockwise");
        self.push(Curve::Arc {
            c,
            r: r.into(),
            start,
            sweep,
        })
    }

    pub fn circle(&mut self, c: Pt, r: impl Into<Lin>) -> &mut Self {
        self.push(Curve::Circle { c, r: r.into() })
    }

    /// Another drawing's curves, turned by `angle` degrees about its base point and moved
    /// to `at`.
    pub fn place(&mut self, other: &Par, at: Pt, angle: f64) -> &mut Self {
        self.placed(other, at, angle, false)
    }

    /// [`place`](Self::place), drawn under the [paper](Self::paper) fill, with the other
    /// drawing's own paper fills: beneath its curves there, so what sticks out past this
    /// drawing's fill is opaque too (a chair at a table).
    pub fn place_under(&mut self, other: &Par, at: Pt, angle: f64) -> &mut Self {
        let u = unit(angle);
        for (p, _) in &other.paper {
            let p = (at.0 + p.0 * u.x - p.1 * u.y, at.1 + p.0 * u.y + p.1 * u.x);
            self.paper.push((p, true));
        }
        self.placed(other, at, angle, true)
    }

    /// A paper fill of the area around `at` (a point that stays inside it, whatever the
    /// values), which hides what is beneath the block: the curves [placed
    /// under](Self::place_under) it, and a floor's hatch or the grid under a copy. A piece
    /// whose curves part it into several areas has one in each.
    pub fn paper(&mut self, at: Pt) -> &mut Self {
        self.paper.push((at, false));
        self
    }

    /// The block's fills with `values`: those under its curves under them first.
    fn fills(&self, values: &[f64]) -> Vec<Fill> {
        // (Exploded, one area's outline is a shape again; several areas share curves,
        // which a curve can't do in two shapes.)
        let shape = self.paper.iter().filter(|(_, under)| !under).count() == 1;
        let (under, over): (Vec<_>, Vec<_>) = self.paper.iter().partition(|(_, under)| *under);
        under
            .into_iter()
            .chain(over)
            .map(|(p, under)| {
                let seed = DVec2::new(p.0.eval(values), p.1.eval(values)) * INCH;
                let mut fill = Fill::new(Vec::new(), seed, FillKind::Paper);
                fill.path = (shape && !under).then_some(SHAPE_FILL);
                fill.under = under;
                fill
            })
            .collect()
    }

    fn placed(&mut self, other: &Par, at: Pt, angle: f64, under: bool) -> &mut Self {
        let u = unit(angle);
        let turn = |p: Pt| -> Pt { (at.0 + p.0 * u.x - p.1 * u.y, at.1 + p.0 * u.y + p.1 * u.x) };
        for (curve, pen, beneath) in &other.curves {
            let curve = match *curve {
                Curve::Line { a, b } => Curve::Line {
                    a: turn(a),
                    b: turn(b),
                },
                Curve::Arc { c, r, start, sweep } => Curve::Arc {
                    c: turn(c),
                    r,
                    start: start + angle,
                    sweep,
                },
                Curve::Circle { c, r } => Curve::Circle { c: turn(c), r },
            };
            self.curves.push((curve, *pen, under || *beneath));
        }
        self
    }

    /// The drawing with `values` (inches), as a block's curves (millimetres), curve for
    /// curve with the sketch [`master`] makes of it.
    pub fn items(&self, values: &[f64]) -> Vec<BlockItem> {
        let at = |p: Pt| DVec2::new(p.0.eval(values), p.1.eval(values)) * INCH;
        self.curves
            .iter()
            .map(|(curve, pen, under)| BlockItem {
                hidden: false,
                shape: match *curve {
                    Curve::Line { a, b } => Shape::Line { a: at(a), b: at(b) },
                    Curve::Arc { c, r, start, sweep } => Shape::Arc {
                        center: at(c),
                        radius: r.eval(values) * INCH,
                        start: start.to_radians(),
                        sweep: sweep.to_radians(),
                    },
                    Curve::Circle { c, r } => Shape::Circle {
                        center: at(c),
                        radius: r.eval(values) * INCH,
                    },
                },
                style: LineKind::Solid,
                appearance: pen.appearance(),
                under: *under,
            })
            .collect()
    }
}

/// A point of the sketch being made.
struct SketchPoint {
    at: Pt,
    id: EntityId,
    /// Only arcs' centres stand on it: what it is placed by comes last, so that it is the
    /// centre (not an end, which lines share) that an arc's own shape decides.
    centre_only: bool,
}

/// Rows of the sketch's equations found independent so far, each reduced by those before it
/// and scaled so its pivot is 1.
#[derive(Default)]
struct Basis {
    rows: Vec<(usize, Vec<f64>)>,
}

impl Basis {
    /// Take `row` (over `n` unknowns) unless the rows before it imply it.
    fn take(&mut self, n: usize, row: &[(usize, f64)]) -> bool {
        let mut v = vec![0.0; n];
        for (i, x) in row {
            v[*i] += x;
        }
        let scale = v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        if scale == 0.0 {
            return false;
        }
        v.iter_mut().for_each(|x| *x /= scale);
        for (pivot, b) in &self.rows {
            let f = v[*pivot];
            if f != 0.0 {
                for (x, y) in v.iter_mut().zip(b) {
                    *x -= f * y;
                }
                v[*pivot] = 0.0;
            }
        }
        let (pivot, top) = v.iter().enumerate().fold((0, 0.0f64), |(pi, pm), (i, x)| {
            if x.abs() > pm { (i, x.abs()) } else { (pi, pm) }
        });
        if top < 1e-7 {
            return false;
        }
        let f = v[pivot];
        v.iter_mut().for_each(|x| *x /= f);
        self.rows.push((pivot, v));
        true
    }
}

/// One of a family's values: its name, and what it is in the block as drawn (inches).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    pub name: &'static str,
    pub drawn: f64,
}

/// A length in inches as a variable's expression.
fn inches_text(v: f64) -> String {
    format!("{v} in")
}

/// The parametric block of a family: `par` as a sketch drawn with `values` as they are
/// given, and one named type for each of `types` (its name, and its values in the order of
/// `values`). A type with the values the block is drawn with is the block as drawn.
#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "builds the compiled-in library's blocks from constant data, once; the library \
              tests build every family (library::all), so a bad entry fails them, not a user"
)]
pub fn master(name: String, par: &Par, values: &[Value], types: &[(String, Vec<f64>)]) -> Block {
    assert!(values.len() <= MAX_VALUES);
    let drawn: Vec<f64> = values.iter().map(|v| v.drawn).collect();
    let names: Vec<&str> = values.iter().map(|v| v.name).collect();
    let mut doc = Document::new();
    doc.set_units(Units::architectural());
    let variables: Vec<VariableId> = values
        .iter()
        .map(|v| {
            doc.add_variable(Variable {
                name: v.name.to_owned(),
                expr: inches_text(v.drawn),
                kind: Kind::Length,
            })
            .expect("a library value's name is free")
        })
        .collect();

    // The curves, their points shared where their formulas agree.
    let mut points: Vec<SketchPoint> = Vec::new();
    let drawn_at = drawn.clone();
    let point = |points: &mut Vec<SketchPoint>, doc: &mut Document, at: Pt, centre: bool| {
        if let Some(i) = points
            .iter()
            .position(|p| p.at.0.same(&at.0) && p.at.1.same(&at.1))
        {
            points[i].centre_only &= centre;
            return i;
        }
        let id = doc.add_point(DVec2::new(at.0.eval(&drawn_at), at.1.eval(&drawn_at)) * INCH);
        points.push(SketchPoint {
            at,
            id,
            centre_only: centre,
        });
        points.len() - 1
    };
    // (Each as its points' indices: lines by their ends; arcs by centre, start and end;
    // circles by centre, with their entity and radius.)
    let mut lines: Vec<(EntityId, usize, usize)> = Vec::new();
    let mut arcs: Vec<(usize, usize, usize)> = Vec::new();
    let mut circles: Vec<(EntityId, Lin)> = Vec::new();
    for (curve, pen, _) in &par.curves {
        let id = match *curve {
            Curve::Line { a, b } => {
                let (a, b) = (
                    point(&mut points, &mut doc, a, false),
                    point(&mut points, &mut doc, b, false),
                );
                let id = doc
                    .add_line(points[a].id, points[b].id)
                    .expect("a library line has two ends");
                lines.push((id, a, b));
                id
            }
            Curve::Arc { c, r, start, sweep } => {
                let s = point(&mut points, &mut doc, on_circle(c, r, start), false);
                let e = point(&mut points, &mut doc, on_circle(c, r, start + sweep), false);
                let c = point(&mut points, &mut doc, c, true);
                arcs.push((c, s, e));
                doc.add_arc(points[c].id, points[s].id, points[e].id)
                    .expect("a library arc has a centre and two ends")
            }
            Curve::Circle { c, r } => {
                let c = point(&mut points, &mut doc, c, false);
                let id = doc
                    .add_circle(points[c].id, r.eval(&drawn) * INCH)
                    .expect("a library circle has a radius");
                circles.push((id, r));
                id
            }
        };
        let _ = doc.set_appearance(id, pen.appearance());
    }
    // The base point: a point of the curves at the origin, else a reference point there.
    let zero = Lin::default();
    let origin = match points
        .iter()
        .position(|p| p.at.0.same(&zero) && p.at.1.same(&zero))
    {
        Some(i) => {
            points[i].centre_only = false;
            i
        }
        None => {
            let id = doc.add_point(DVec2::ZERO);
            doc.set_style(id, LineKind::Construction);
            points.push(SketchPoint {
                at: (zero, zero),
                id,
                centre_only: false,
            });
            points.len() - 1
        }
    };

    // Unknowns: each point's x and y, then each circle's radius.
    let n = 2 * points.len() + circles.len();
    let mut basis = Basis::default();
    let at = |i: usize| DVec2::new(points[i].at.0.eval(&drawn), points[i].at.1.eval(&drawn));
    // An arc's ends are as far from its centre as each other, whatever else holds.
    for &(c, s, e) in &arcs {
        let (ds, de) = (at(s) - at(c), at(e) - at(c));
        basis.take(
            n,
            &[
                (2 * s, ds.x),
                (2 * s + 1, ds.y),
                (2 * e, -de.x),
                (2 * e + 1, -de.y),
                (2 * c, de.x - ds.x),
                (2 * c + 1, de.y - ds.y),
            ],
        );
    }
    let add = |doc: &mut Document, c: Constraint, expr: Option<String>| {
        let id = doc
            .add_constraint(c)
            .unwrap_or_else(|e| panic!("library sketch: {c:?}: {e}"));
        if expr.is_some() {
            doc.set_expression(id, expr);
        }
    };
    basis.take(n, &[(2 * origin, 1.0)]);
    basis.take(n, &[(2 * origin + 1, 1.0)]);
    add(
        &mut doc,
        Constraint::Fix {
            point: points[origin].id,
            at: DVec2::ZERO,
        },
        None,
    );
    // Lines that stand upright or lie flat by their formulas.
    for &(line, a, b) in &lines {
        if points[a].at.0.same(&points[b].at.0) && basis.take(n, &[(2 * a, 1.0), (2 * b, -1.0)]) {
            add(&mut doc, Constraint::Vertical { line }, None);
        }
        if points[a].at.1.same(&points[b].at.1)
            && basis.take(n, &[(2 * a + 1, 1.0), (2 * b + 1, -1.0)])
        {
            add(&mut doc, Constraint::Horizontal { line }, None);
        }
    }
    // For x then y: the points that share a formula (a column, or a row), the first of each
    // standing for it. The base point stands for its own; arcs' centres stand last.
    for axis in 0..2 {
        let form = |i: usize| {
            if axis == 0 {
                points[i].at.0
            } else {
                points[i].at.1
            }
        };
        let mut order: Vec<usize> = (0..points.len()).collect();
        order.sort_by_key(|i| (*i != origin, points[*i].centre_only));
        let mut classes: Vec<Vec<usize>> = Vec::new();
        for i in order {
            match classes.iter_mut().find(|c| form(c[0]).same(&form(i))) {
                Some(c) => c.push(i),
                None => classes.push(vec![i]),
            }
        }
        for class in &classes {
            for &m in &class[1..] {
                let (a, b) = (class[0], m);
                if basis.take(n, &[(2 * a + axis, 1.0), (2 * b + axis, -1.0)]) {
                    let (a, b) = (points[a].id, points[b].id);
                    add(
                        &mut doc,
                        if axis == 0 {
                            Constraint::VerticalPoints { a, b }
                        } else {
                            Constraint::HorizontalPoints { a, b }
                        },
                        None,
                    );
                }
            }
        }
        // Where each stands: those that differ by a constant are measured from the one of
        // them nearest the base point's, and that one from the base point by its formula.
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (k, class) in classes.iter().enumerate() {
            match groups
                .iter_mut()
                .find(|g| form(classes[g[0]][0]).same_slope(&form(class[0])))
            {
                Some(g) => g.push(k),
                None => groups.push(vec![k]),
            }
        }
        let mut measure = |doc: &mut Document, a: usize, b: usize, expr: Option<String>| {
            let apart = (form(b).eval(&drawn) - form(a).eval(&drawn)).abs() * INCH;
            if !basis.take(n, &[(2 * a + axis, 1.0), (2 * b + axis, -1.0)]) {
                return;
            }
            assert!(apart > 1e-6, "{name}: a dimension of nothing");
            let (a, b) = (points[a].id, points[b].id);
            add(
                doc,
                if axis == 0 {
                    Constraint::HorizontalDistance { a, b, value: apart }
                } else {
                    Constraint::VerticalDistance { a, b, value: apart }
                },
                expr,
            );
        };
        for group in &mut groups {
            group.sort_by(|a, b| {
                form(classes[*a][0])
                    .c
                    .abs()
                    .total_cmp(&form(classes[*b][0]).c.abs())
            });
            let base = classes[group[0]][0];
            if !form(base).same(&zero) {
                let f = form(base);
                let f = if f.eval(&drawn) < 0.0 { -f } else { f };
                let expr = (!f.is_constant()).then(|| f.text(&names));
                measure(&mut doc, origin, base, expr);
            }
            for k in &group[1..] {
                measure(&mut doc, base, classes[*k][0], None);
            }
        }
    }
    for (k, (curve, r)) in circles.iter().enumerate() {
        if basis.take(n, &[(2 * points.len() + k, 1.0)]) {
            let expr = (!r.is_constant()).then(|| r.text(&names));
            add(
                &mut doc,
                Constraint::Radius {
                    curve: *curve,
                    value: r.eval(&drawn) * INCH,
                },
                expr,
            );
        }
    }
    assert_eq!(
        basis.rows.len(),
        n,
        "{name}: the sketch isn't fully defined"
    );

    let mut items = crate::parametric::sketch_items(&doc);
    assert_eq!(items.len(), par.curves.len(), "{name}");
    for (item, (_, _, under)) in items.iter_mut().zip(&par.curves) {
        item.under = *under;
    }
    let mut sets = BTreeMap::new();
    for (k, (type_name, type_values)) in types.iter().enumerate() {
        assert_eq!(type_values.len(), values.len(), "{name} – {type_name}");
        // A type says every value, so the block as drawn edited later doesn't change it.
        let says: BTreeMap<VariableId, String> = variables
            .iter()
            .zip(type_values)
            .map(|(id, v)| (*id, inches_text(*v)))
            .collect();
        let set = ValueSet {
            name: type_name.clone(),
            base: None,
            order: k as u32,
            items: if *type_values == drawn {
                items.clone()
            } else {
                par.items(type_values)
            },
            values: says,
            fills: par.fills(type_values),
            failed: None,
            height: None,
        };
        sets.insert(k as u32 + 1, set);
    }
    Block {
        name,
        items,
        fills: par.fills(&drawn),
        sketch: Some(doc.into()),
        sets,
        ..Default::default()
    }
}

/// A library block for a drawing in `units`: its sketch reads plain numbers in them (so
/// `900` typed for a width in a metric drawing is 900 mm), and its values are written in
/// the inches it was built in (millimetres for its metric sizes). The block draws the same.
pub fn localized(block: &Block, units: Units) -> Block {
    let mut block = block.clone();
    let Some(sketch) = &block.sketch else {
        return block;
    };
    let mut doc = sketch.sketch_copy();
    // The library is drawn in inches, and says so in any drawing: a queen is 60 in wide in
    // a metric drawing too, never 1524 mm. (An imperial drawing's own unit where that is
    // exact: feet, say.) Only a metric size says millimetres: 1400 mm, not 55.118 in.
    let written = |metric: bool, doc: &Document, id: VariableId| -> Option<String> {
        let kind = doc.variable(id)?.kind;
        let value = drift_core::params::evaluate(doc).value(doc, id)?.ok()?;
        // (76 in is 1930.3999999999999 mm in binary: written as the 1930.4 it is.)
        let value = (value * 1e6).round() / 1e6;
        if kind != drift_core::Kind::Length {
            return Some(units.literal(kind, value));
        }
        if metric {
            return Some(Units::metric().literal(kind, value));
        }
        let own = units.literal(kind, value);
        Some(if units.length.is_metric() || own.ends_with(" mm") {
            format!("{} in", (value / INCH * 1e6).round() / 1e6)
        } else {
            own
        })
    };
    for set in block.sets.values_mut() {
        let mut with = doc.clone();
        for (id, expr) in &set.values {
            let _ = with.set_variable_expr(*id, expr);
        }
        let metric = is_metric_name(&set.name);
        for (id, expr) in &mut set.values {
            if let Some(text) = written(metric, &with, *id) {
                *expr = text;
            }
        }
    }
    let ids: Vec<VariableId> = doc.variables().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(text) = written(false, &doc, id) {
            let _ = doc.set_variable_expr(id, &text);
        }
    }
    doc.set_units(units);
    block.sketch = Some(doc.into());
    // The types in the drawing's own units come first (metric sizes in a metric drawing),
    // each run in the order it had.
    let metric = units.length.is_metric();
    let mut types: Vec<(bool, u32, u32)> = block
        .sets
        .iter()
        .filter(|(_, s)| s.is_type())
        .map(|(id, s)| (is_metric_name(&s.name) != metric, s.order, *id))
        .collect();
    types.sort();
    for (order, (_, _, id)) in types.into_iter().enumerate() {
        if let Some(set) = block.sets.get_mut(&id) {
            set.order = order as u32;
        }
    }
    block
}

/// Whether a type is one of the library's metric sizes, by its name (`160 × 200 cm`,
/// `150 mm`).
fn is_metric_name(name: &str) -> bool {
    name.ends_with(" cm") || name.ends_with(" mm")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_written_as_expressions() {
        let (w, d) = (value(0), value(1));
        let names = ["Width", "Depth"];
        assert_eq!((w / 2.0).text(&names), "Width/2");
        assert_eq!((w / 2.0 - 16.0).text(&names), "Width/2 - 16 in");
        assert_eq!((-w / 3.0 + 4.5).text(&names), "4.5 in - Width/3");
        assert_eq!((w * 2.0 + d * 0.75).text(&names), "2*Width + 3*Depth/4");
        assert_eq!((d + 2.0).text(&names), "Depth + 2 in");
    }

    #[test]
    fn a_family_drawn_with_formulas_is_a_fully_defined_sketch() {
        let (w, d) = (value(0), value(1));
        let mut par = Par::new();
        par.rounded(-w / 2.0, -d, w / 2.0, 0.0, 2.0);
        par.pen(Pen::Thin).circle(pt(0.0, -d / 2.0), w / 4.0);
        let values = [
            Value {
                name: "Width",
                drawn: 30.0,
            },
            Value {
                name: "Depth",
                drawn: 20.0,
            },
        ];
        let block = master(
            "Test".into(),
            &par,
            &values,
            &[
                ("Small".into(), vec![30.0, 20.0]),
                ("Large".into(), vec![60.0, 40.0]),
            ],
        );
        let sketch = block.sketch.as_ref().expect("a sketch");
        let report = drift_solver::analyze(sketch);
        assert!(report.converged && report.conflicts.is_empty());
        assert_eq!(report.dof, Some(0));
        assert!(report.redundant.is_empty(), "{:?}", report.redundant);
        // The base point is a reference, not one of the block's curves.
        assert_eq!(block.items.len(), 9);
        assert!(
            block
                .items
                .iter()
                .all(|i| !matches!(i.shape, Shape::Point(_)))
        );
        // The type drawn with the block's own values is the block; the other is solved to
        // what the formulas give.
        assert_eq!(block.sets[&1].values.len(), 2);
        assert!(block.sets[&1].is_type() && block.sets[&1].base.is_none());
        assert_eq!(block.sets[&1].items, block.items);
        let solved = crate::parametric::draw_with(sketch, &block.sets[&2].values).unwrap();
        for (a, b) in solved.iter().zip(&block.sets[&2].items) {
            let (a, b) = (a.shape.bounds(), b.shape.bounds());
            assert!((a.min - b.min).length() < 1e-6 && (a.max - b.max).length() < 1e-6);
        }
        // In a metric drawing too the values read in the inches they were built in.
        let metric = localized(&block, Units::metric());
        let sketch = metric.sketch.as_ref().unwrap();
        let width = sketch.variable_named("Width").unwrap();
        assert_eq!(sketch.variable(width).unwrap().expr, "30 in");
        assert_eq!(metric.sets[&2].values[&width], "60 in");
        assert_eq!(metric.items, block.items);
    }

    #[test]
    fn values_in_an_imperial_drawing_have_no_trailing_decimals() {
        // 46 in is 1168.4 mm, which is 46.00000000000001 in by division.
        let mut par = Par::new();
        par.rounded(-value(0) / 2.0, -10.0, value(0) / 2.0, 0.0, 2.0);
        let values = [Value {
            name: "Width",
            drawn: 46.0,
        }];
        let block = master("Test".into(), &par, &values, &[("A".into(), vec![46.0])]);
        let inches = Units {
            length: drift_core::LengthFormat::Inch,
            ..Units::default()
        };
        for units in [inches, Units::architectural(), Units::metric()] {
            let local = localized(&block, units);
            let sketch = local.sketch.as_ref().unwrap();
            let width = sketch.variable_named("Width").unwrap();
            assert_eq!(sketch.variable(width).unwrap().expr, "46 in");
            assert_eq!(local.sets[&1].values[&width], "46 in");
        }
    }
}
