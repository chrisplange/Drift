//! What each dimension on the drawing is to CAD (see [`drift_draft::dims`]): the points it
//! measures between, exactly as the sketch has them, and what it says, from the layout it is
//! drawn by.

use std::ops::Range;

use drift_core::{
    Annotation, AnnotationRef, Constraint, DVec2, DimNote, Document, DraftStyle, OrdinateAxis,
    Tolerance,
};
use drift_draft::dims::{Dimension, Measures, TextPlace};
use drift_edit::labels::{center_of, dimension_anchor, line_points};

use crate::annotations::{
    AnnoSpace, DimLayout, DimShape, dimension_style, measured_ends, point_sector,
};
use crate::notes::{NoteLayout, ordinate_value};

/// A label this near (points) to where CAD puts it is there.
const NEAR_PT: f32 = 1.0;

/// What a dimension measures that is of no curves of the drawing's.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Own {
    /// The ends of an offset's distance, or of an array's spacing.
    Gap([DVec2; 2]),
    /// The angle of a circular array.
    Sweep(drift_edit::array_dims::Sweep),
}

/// The dimension drawn by `layout` with the drawing's `items` (laid out on `space`), if CAD
/// has one like it. `own` is what it measures if it has no curves to name.
pub(crate) fn dimension(
    doc: &Document,
    layout: &DimLayout,
    own: Option<Own>,
    space: &AnnoSpace,
    items: Range<usize>,
) -> Option<Dimension> {
    let world = |p| space.map.to_world(p);
    let c = &layout.constraint;
    let (what, middle) = match &layout.shape {
        DimShape::Linear { d, .. } => {
            let middle = d[0] + (d[1] - d[0]) * 0.5;
            // (A gap between circles is measured the way its line goes.)
            let ([from, to], across) = match own {
                Some(Own::Gap([from, to])) => ([from, to], (to - from).perp()),
                _ => measured_ends(doc, c, world(d[1]))?,
            };
            let across = across.try_normalize()?;
            let line = to + across * (world(d[1]) - to).dot(across);
            let turn = match c {
                Constraint::HorizontalDistance { .. } => Some(0.0),
                Constraint::VerticalDistance { .. } => Some(std::f64::consts::FRAC_PI_2),
                _ => None,
            };
            let what = Measures::Linear {
                from,
                to,
                line,
                turn,
            };
            (what, Some(middle))
        }
        DimShape::Radius { tip, .. } => {
            let (center, r) = circle(doc, c)?;
            let on = center + (world(*tip) - center).try_normalize()? * r;
            (Measures::Radius { center, on }, None)
        }
        DimShape::Diameter { ends } => {
            let (center, r) = circle(doc, c)?;
            let half = (world(ends[1]) - center).try_normalize()? * r;
            let ends = [center - half, center + half];
            (Measures::Diameter { ends }, None)
        }
        DimShape::Angular {
            center,
            radius,
            start,
            sweep,
            ..
        } => {
            let out = eframe::egui::Vec2::angled(start + sweep * 0.5) * *radius;
            let middle = *center + out;
            if let Some(Own::Sweep(s)) = own {
                // (CAD has no angle of more than a turn: it is drawn as lines.)
                if s.sweep.abs() > 360.0 {
                    return None;
                }
                let long = (s.label - s.center).length();
                let on = |degrees: f64, far: f64| {
                    s.center + DVec2::from_angle(degrees.to_radians()) * far
                };
                let end = |degrees| on(degrees, s.start.unwrap_or(long));
                // (Counterclockwise from the first to the second.)
                let (a, b) = (s.from + s.sweep.min(0.0), s.from + s.sweep.max(0.0));
                let what = Measures::PointAngle {
                    at: s.center,
                    a: end(a),
                    b: end(b),
                    arc: on(s.from + s.sweep * 0.5, long),
                };
                return finish(doc, layout, what, Some(middle), space, items);
            }
            // (From the vertex itself, the same way and as far.)
            let vertex = dimension_anchor(doc, c)?;
            let far = world(middle) - world(*center);
            let line = |l| line_points(doc, l).map(|(p, q)| [p, q]);
            let what = match *c {
                Constraint::Angle { a, b, .. } => Measures::Angle {
                    a: line(a)?,
                    b: line(b)?,
                    arc: vertex + far,
                },
                // (Not by the drawn arc's own way: on a turn of 0 a hair off it is round the
                // other side.)
                Constraint::PointAngle { at, a, b, .. } => Measures::PointAngle {
                    at: vertex,
                    a: doc.point(a).ok()?,
                    b: doc.point(b).ok()?,
                    arc: vertex + point_sector(doc, [at, a, b])?.bisector() * far.length(),
                },
                _ => return None,
            };
            (what, Some(middle))
        }
    };
    finish(doc, layout, what, middle, space, items)
}

/// The rest of a dimension once what it measures is known.
fn finish(
    doc: &Document,
    layout: &DimLayout,
    what: Measures,
    middle: Option<eframe::egui::Pos2>,
    space: &AnnoSpace,
    items: Range<usize>,
) -> Option<Dimension> {
    let world = |p| space.map.to_world(p);
    let place = match (layout.off_line, middle) {
        (Some(leader), _) => TextPlace::Off { leader },
        (None, Some(m)) if layout.handle.distance(m) <= NEAR_PT => TextPlace::Middle,
        _ => TextPlace::Moved,
    };
    let id = layout.id;
    let style = dimension_style(doc, id);
    let units = doc.units();
    // The value as CAD measures it, whether or not its constraint has it to the last place.
    let value = what.value()?;
    let exact = match what {
        _ if what.is_angle() => style.is_exact_angle(&units, value.to_degrees()),
        _ => style.is_exact(&units, value),
    };
    let note = id
        .and_then(|id| doc.dim_note(id))
        .cloned()
        .unwrap_or_default();
    // (Limits are drawn without it: they aren't the value.)
    let exact = exact || matches!(note.tolerance, Tolerance::Limits { .. });
    let linked = !layout.driven && id.is_some_and(|id| doc.expression(id).is_some());
    Some(Dimension {
        items,
        what,
        text: world(layout.text_pos),
        place,
        note,
        lead: if linked { "Σ" } else { "" },
        sign: if exact { "" } else { "~" },
        driven: layout.driven,
        named: id.and_then(|id| named(doc, AnnotationRef::Dimension(id))),
        style,
    })
}

/// An ordinate dimension, likewise.
pub(crate) fn ordinate(
    doc: &Document,
    layout: &NoteLayout,
    space: &AnnoSpace,
    items: Range<usize>,
) -> Option<Dimension> {
    let Some(&Annotation::Ordinate {
        origin,
        point,
        axis,
        at,
    }) = doc.annotation(layout.id)
    else {
        return None;
    };
    let value = ordinate_value(doc, origin, point, axis)?;
    let (o, p) = (doc.ref_point(origin)?, doc.ref_point(point)?);
    let x = axis == OrdinateAxis::X;
    let end = if x {
        DVec2::new(p.x, o.y + at)
    } else {
        DVec2::new(o.x + at, p.y)
    };
    let r = AnnotationRef::Annotation(layout.id);
    let style = doc.draft_style_for(r);
    // As it is drawn: rounded only by a step is said, and nothing is on neither side.
    let written = style.stepped_length(&doc.units(), value);
    let about = written.starts_with('~');
    // (Not the dash of feet and inches.)
    let behind = written.trim_start_matches('~').starts_with('-');
    Some(Dimension {
        items,
        what: Measures::Ordinate {
            origin: o,
            point: p,
            end,
            x,
        },
        text: space.map.to_world(layout.text.as_ref()?.center),
        place: TextPlace::Middle,
        note: DimNote::default(),
        lead: "",
        // (CAD writes how far it is, and not to which side.)
        sign: match (about, behind) {
            (false, false) => "",
            (false, true) => "-",
            (true, false) => "~",
            (true, true) => "~-",
        },
        driven: false,
        named: named(doc, r),
        style,
    })
}

/// The centre and radius of the curve a radius or diameter is of.
fn circle(doc: &Document, c: &Constraint) -> Option<(DVec2, f64)> {
    let (Constraint::Radius { curve, .. } | Constraint::Diameter { curve, .. }) = *c else {
        return None;
    };
    Some((center_of(doc, curve)?, drift_solver::radius_of(doc, curve)?))
}

/// The named style `r` follows, and how that looks in this drawing.
fn named(doc: &Document, r: AnnotationRef) -> Option<(String, DraftStyle)> {
    let style = doc.named_style(doc.style_override(r).named?)?;
    Some((style.name.clone(), style.look.apply(&doc.draft_style())))
}

#[cfg(feature = "dwg")]
#[cfg(test)]
mod tests {
    use drift_core::{
        ArrowStyle, ConstraintId, LabelSpot, LengthFormat, NamedStyle, StyleOverride, Units,
    };
    use drift_draft::page::Drawing;
    use drift_edit::editor::Editor;
    use drift_edit::fills::PatternLibrary;
    use drift_io::dxf::{DxfImport, DxfUnits};

    use super::*;
    use crate::output::{CadFormat, cad_drawing, cad_file, cad_file_noting};
    use crate::sheet_notes::tests::painter;

    /// Two lines, a circle and one of each kind of dimension on them: across, up, straight,
    /// a radius, a diameter, an angle, and two ordinates.
    fn drawing() -> (Document, Vec<ConstraintId>) {
        let mut doc = Document::new();
        let p = |doc: &mut Document, x: f64, y: f64| doc.add_point(DVec2::new(x, y));
        let (a, b, c) = (
            p(&mut doc, 0.0, 0.0),
            p(&mut doc, 400.0, 0.0),
            p(&mut doc, 500.0, 300.0),
        );
        let base = doc.add_line(a, b).unwrap();
        let side = doc.add_line(b, c).unwrap();
        let centre = p(&mut doc, 200.0, 150.0);
        let hole = doc.add_circle(centre, 60.0).unwrap();
        let turn = 300f64.atan2(100.0).to_degrees();
        let dims = [
            Constraint::HorizontalDistance {
                a,
                b: c,
                value: 500.0,
            },
            Constraint::VerticalDistance {
                a: b,
                b: c,
                value: 300.0,
            },
            Constraint::Distance {
                a: b,
                b: c,
                value: 100_000f64.sqrt(),
            },
            Constraint::Radius {
                curve: hole,
                value: 60.0,
            },
            Constraint::Diameter {
                curve: hole,
                value: 120.0,
            },
            Constraint::Angle {
                a: base,
                b: side,
                degrees: turn,
            },
        ];
        let ids = dims
            .into_iter()
            .map(|d| doc.add_constraint(d).unwrap())
            .collect();
        for (axis, at) in [(OrdinateAxis::X, -40.0), (OrdinateAxis::Y, -60.0)] {
            doc.add_annotation(Annotation::Ordinate {
                origin: b,
                point: centre,
                axis,
                at,
            })
            .unwrap();
        }
        (doc, ids)
    }

    fn cad(doc: Document) -> Drawing {
        let mut ed = Editor::new(doc);
        cad_drawing(&mut ed, &PatternLibrary::default(), &painter())
    }

    fn file(doc: &Document, format: CadFormat) -> Vec<u8> {
        let mut ed = Editor::new(doc.clone());
        let bytes = cad_file(&mut ed, &PatternLibrary::default(), &painter(), format).unwrap();
        // (To open in AutoCAD: see `scripts/cad-check.ps1`.)
        if let Some(dir) = std::env::var_os("DRIFT_CAD_OUT") {
            let name = format!("dimensions.{}", format.extension());
            let _ = std::fs::write(std::path::Path::new(&dir).join(name), &bytes);
        }
        bytes
    }

    fn read(bytes: &[u8]) -> DxfImport {
        if bytes.starts_with(b"AC10") {
            drift_io::dwg_import::read(bytes, 1.0).unwrap()
        } else {
            drift_io::dxf::read(std::str::from_utf8(bytes).unwrap(), 1.0).unwrap()
        }
    }

    #[test]
    fn each_kind_says_what_it_measures() {
        let (doc, _) = drawing();
        let d = cad(doc);
        assert_eq!(d.dims.drawn, 0);
        let values: Vec<f64> = d
            .dims
            .list
            .iter()
            .map(|d| d.what.value().unwrap())
            .collect();
        let want = [
            500.0,
            300.0,
            100_000f64.sqrt(),
            60.0,
            120.0,
            300f64.atan2(100.0),
            200.0,
            150.0,
        ];
        assert_eq!(values.len(), want.len());
        for (v, w) in values.iter().zip(want) {
            assert!((v - w).abs() < 1e-9, "{v} for {w}");
        }
        let kinds: Vec<_> = d.dims.list.iter().map(|d| d.what).collect();
        assert!(
            matches!(kinds[0], Measures::Linear { turn: Some(0.0), line, .. }
            if line.x == 500.0)
        );
        assert!(matches!(kinds[1], Measures::Linear { turn: Some(_), .. }));
        assert!(matches!(kinds[2], Measures::Linear { turn: None, .. }));
        assert!(matches!(kinds[3], Measures::Radius { .. }));
        assert!(matches!(kinds[4], Measures::Diameter { .. }));
        assert!(matches!(kinds[5], Measures::Angle { .. }));
        assert!(matches!(kinds[6], Measures::Ordinate { x: true, .. }));
        // (The circle is left of the ordinates' origin, and above it.)
        assert_eq!(d.dims.list[6].sign, "-");
        assert_eq!(d.dims.list[7].sign, "");
        // Every item of the dimensions is some one's, and nothing else is.
        let mut end = 0;
        for dim in &d.dims.list {
            assert!(dim.items.start >= end && !dim.items.is_empty());
            end = dim.items.end;
        }
        assert!(end <= d.items.len());
    }

    /// Everything a dimension can have round its value and of its own.
    fn dressed() -> Document {
        let (mut doc, ids) = drawing();
        doc.set_draft_style(DraftStyle {
            scale: 5.0,
            ..doc.draft_style()
        });
        let note = |f: &dyn Fn(&mut DimNote)| {
            let mut n = DimNote::default();
            f(&mut n);
            Some(n)
        };
        doc.set_dim_note(
            ids[0],
            note(&|n| {
                n.prefix = "4×".into();
                n.suffix = "TYP".into();
                n.below = "TO FACE {A}".into();
            }),
        );
        doc.set_dim_note(ids[1], note(&|n| n.text = "EQ".into()));
        doc.set_dim_note(
            ids[3],
            note(&|n| {
                n.tolerance = Tolerance::Deviation {
                    upper: 0.1,
                    lower: 0.05,
                };
            }),
        );
        doc.set_dim_note(ids[4], note(&|n| n.tolerance = Tolerance::Fit("H7".into())));
        doc.set_dim_note(ids[5], note(&|n| n.tolerance = Tolerance::Symmetric(0.5)));
        doc.set_driven(ids[2], true).unwrap();
        doc.set_label_spot(
            ids[0],
            Some(LabelSpot {
                at: DVec2::new(10.0, 12.0),
                leader: true,
            }),
        )
        .unwrap();
        let ticks = StyleOverride {
            arrow: Some(ArrowStyle::Tick),
            text_height: Some(5.0),
            ..Default::default()
        };
        let named = doc
            .add_named_style(NamedStyle {
                name: "Ticks".into(),
                look: ticks,
                note: None,
            })
            .unwrap();
        doc.set_style_override(
            AnnotationRef::Dimension(ids[1]),
            StyleOverride {
                named: Some(named),
                ..ticks
            },
        );
        doc
    }

    /// The text (group 1) of every DIMENSION of an ASCII DXF, in order, and the names of
    /// their styles.
    fn dimensions(dxf: &str) -> Vec<(String, String)> {
        let lines: Vec<&str> = dxf.lines().map(str::trim).collect();
        let pairs: Vec<(&str, &str)> = lines
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| (p[0], p[1]))
            .collect();
        let mut out = Vec::new();
        for (k, pair) in pairs.iter().enumerate() {
            if *pair != ("0", "DIMENSION") {
                continue;
            }
            let of = |code| {
                pairs[k + 1..]
                    .iter()
                    .take_while(|(c, _)| *c != "0")
                    .find(|(c, _)| *c == code)
                    .map(|(_, v)| (*v).to_owned())
                    .unwrap_or_default()
            };
            out.push((of("1"), of("3")));
        }
        out
    }

    #[test]
    fn what_is_written_round_a_value_goes_with_it() {
        let doc = dressed();
        let want = [
            ("4× <> TYP\\XTO FACE \\{A\\}", "Drift"),
            ("EQ", "Ticks"),
            ("(~<>)", "Drift"),
            ("", "Drift"),
            ("<> H7", "Drift"),
            ("~<>", "Drift"),
            ("-<>", "Drift"),
            ("", "Drift"),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()));
        let dxf = String::from_utf8(file(&doc, CadFormat::Dxf)).unwrap();
        assert_eq!(dimensions(&dxf), want);
        let (dwg, partial) = drift_io::dwg_import::to_dxf(&file(&doc, CadFormat::Dwg)).unwrap();
        assert!(!partial);
        assert_eq!(dimensions(&dwg), want);
    }

    /// Read back into Drift, the drawing looks as it did when its dimensions went out as
    /// lines and text.
    #[test]
    fn it_reads_back_as_it_was_drawn() {
        for (doc, units) in [
            (drawing().0, DxfUnits::MM),
            (dressed(), DxfUnits::MM),
            (dressed(), DxfUnits::of(&Units::architectural())),
        ] {
            let with = cad(doc);
            let mut without = with.clone();
            without.dims = Default::default();
            for write in [drift_io::cad::write_dxf, drift_io::cad::write_dwg] {
                let (now, before) = (
                    read(&write(&with, units).unwrap()),
                    read(&write(&without, units).unwrap()),
                );
                assert_eq!((now.dimensions, before.dimensions), (8, 0));
                // (In what order hardly matters: a dimension's lines come where it does.)
                assert_eq!(now.entities, before.entities);
                assert_eq!(now.texts, before.texts);
                assert_eq!(now.hatches, before.hatches);
                assert_eq!(now.layers, before.layers);
                assert_eq!(now.skipped, before.skipped);
                // Neither the dimensions' blocks nor their heads' are left as blocks.
                assert_eq!(now.blocks.len(), 0, "{:?}", now.blocks);
            }
        }
    }

    /// An angle between lines that run alongside each other isn't one CAD can hold.
    #[test]
    fn what_cad_cannot_hold_stays_drawn_and_is_counted() {
        let mut doc = Document::new();
        let p = |doc: &mut Document, x: f64, y: f64| doc.add_point(DVec2::new(x, y));
        let ends =
            [(0.0, 0.0), (100.0, 0.0), (0.0, 50.0), (100.0, 50.0)].map(|(x, y)| p(&mut doc, x, y));
        let a = doc.add_line(ends[0], ends[1]).unwrap();
        let b = doc.add_line(ends[2], ends[3]).unwrap();
        doc.add_constraint(Constraint::Angle { a, b, degrees: 0.0 })
            .unwrap();
        doc.add_constraint(Constraint::Distance {
            a: ends[0],
            b: ends[2],
            value: 50.0,
        })
        .unwrap();
        let d = cad(doc.clone());
        assert_eq!((d.dims.list.len(), d.dims.drawn), (1, 1));
        let mut ed = Editor::new(doc);
        let mut note = |format| {
            cad_file_noting(&mut ed, &PatternLibrary::default(), &painter(), format)
                .unwrap()
                .1
        };
        for format in [CadFormat::Dwg, CadFormat::Dxf] {
            let said = note(format).expect("a note");
            assert!(said.starts_with("1 dimension went out as lines"), "{said}");
        }
        assert_eq!(note(CadFormat::DxfR12), None);
    }

    /// A drawing of its own units, and a dimension in others.
    #[test]
    fn a_dimension_in_its_own_units_says_so() {
        let (mut doc, ids) = drawing();
        doc.set_style_override(
            AnnotationRef::Dimension(ids[0]),
            StyleOverride {
                unit: Some(LengthFormat::Architectural),
                ..Default::default()
            },
        );
        let dxf = String::from_utf8(file(&doc, CadFormat::Dxf)).unwrap();
        let pairs: Vec<&str> = dxf.lines().map(str::trim).collect();
        // DIMLUNIT (277) 4 among the first one's own settings, and DIMLFAC (144).
        let at = pairs.iter().position(|l| *l == "DSTYLE").expect("settings");
        let own = &pairs[at..at + 80];
        let after = |code: &str| {
            let k = own.iter().position(|l| *l == code)?;
            own.get(k + 2).copied()
        };
        assert_eq!(after("277"), Some("4"), "{own:?}");
        let factor: f64 = after("144").unwrap().parse().unwrap();
        assert!((factor - 1.0 / 25.4).abs() < 1e-9);
    }

    /// An ordinate says what is drawn: `~` only for one a step rounds, and no side for one
    /// that comes to nothing.
    #[test]
    fn an_ordinate_says_what_is_drawn() {
        let (mm, feet) = (Units::metric(), Units::architectural());
        for (units, x, step, want) in [
            (mm, 100.0 / 3.0, None, ""),
            (mm, -0.0004, None, ""),
            (mm, -25.0, None, "-"),
            (mm, 32.0, Some(5.0), "~"),
            (mm, -32.0, Some(5.0), "~-"),
            // 2'-6", whose dash is no minus.
            (feet, 762.0, None, ""),
            (feet, -762.0, None, "-"),
        ] {
            let mut doc = Document::new();
            doc.set_units(units);
            let origin = doc.add_point(DVec2::ZERO);
            let point = doc.add_point(DVec2::new(x, 50.0));
            let axis = OrdinateAxis::X;
            let at = -40.0;
            let id = doc
                .add_annotation(Annotation::Ordinate {
                    origin,
                    point,
                    axis,
                    at,
                })
                .unwrap();
            doc.set_style_override(
                AnnotationRef::Annotation(id),
                StyleOverride {
                    round: step,
                    ..Default::default()
                },
            );
            assert_eq!(cad(doc).dims.list[0].sign, want, "{x} {step:?}");
        }
    }

    /// Limits are drawn without the `~` of a rounded value.
    #[test]
    fn limits_of_a_rounded_value_say_no_about() {
        let (mut doc, ids) = drawing();
        assert_eq!(cad(doc.clone()).dims.list[2].sign, "~");
        let tolerance = Tolerance::Limits {
            upper: 0.1,
            lower: 0.1,
        };
        doc.set_dim_note(
            ids[2],
            Some(DimNote {
                tolerance,
                ..Default::default()
            }),
        );
        assert_eq!(cad(doc).dims.list[2].sign, "");
    }

    /// An angle about a point goes out as one, past half a turn and at none too, and reads back as
    /// it was drawn. (R12 has every dimension as lines and text.)
    #[test]
    fn a_point_angle_goes_out_as_a_dimension() {
        for degrees in [0.0, 60.0, 180.0, 210.0, 212.345_678_f64] {
            let mut doc = Document::new();
            let corner = DVec2::new(120.0, -40.0);
            let way = |d: f64, out: f64| corner + DVec2::from_angle(d.to_radians()) * out;
            let [at, a, b] =
                [corner, way(20.0, 30.0), way(20.0 + degrees, 70.0)].map(|p| doc.add_point(p));
            let c = Constraint::PointAngle { at, a, b, degrees };
            let id = doc.add_constraint(c).unwrap();
            let out = (way(20.0 + degrees / 2.0, 50.0) - corner) / doc.draft_style().scale;
            doc.set_placement(id, out).unwrap();
            let with = cad(doc.clone());
            assert_eq!((with.dims.list.len(), with.dims.drawn), (1, 0), "{degrees}");
            let dim = &with.dims.list[0];
            assert!(matches!(dim.what, Measures::PointAngle { .. }));
            let value = dim.what.value().unwrap().to_degrees();
            assert!((value - degrees).abs() < 1e-9, "{value} for {degrees}");
            let rounded = degrees.fract() != 0.0;
            assert_eq!(dim.sign, if rounded { "~" } else { "" }, "{degrees}");
            assert_eq!(dim.place, TextPlace::Middle);
            let mut without = with.clone();
            without.dims = Default::default();
            for write in [drift_io::cad::write_dxf, drift_io::cad::write_dwg] {
                let units = DxfUnits::MM;
                let (now, before) = (
                    read(&write(&with, units).unwrap()),
                    read(&write(&without, units).unwrap()),
                );
                assert_eq!((now.dimensions, before.dimensions), (1, 0));
                assert_eq!(now.entities, before.entities);
                assert_eq!(now.texts, before.texts);
            }
            let r12 = String::from_utf8(file(&doc, CadFormat::DxfR12)).unwrap();
            assert!(!r12.contains("DIMENSION") && r12.contains("TEXT"));
            let mut ed = Editor::new(doc);
            for format in [CadFormat::Dwg, CadFormat::Dxf, CadFormat::DxfR12] {
                let patterns = PatternLibrary::default();
                let noted = cad_file_noting(&mut ed, &patterns, &painter(), format);
                assert_eq!(noted.unwrap().1, None);
            }
        }
    }
}
