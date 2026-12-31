//! `render`: a PNG picture of the drawing, or part of it, for the assistant to look at.
//!
//! The drawing is drawn as it prints (fills, curves, dimensions, notes), then optionally
//! marked up: curves coloured by how well defined they are, end points, relation tags and
//! entity ids, so the picture can be checked against the drawing's data.

use std::collections::BTreeMap;

use drift_core::{Bounds, Constraint, DVec2, EntityId, EntityKind, LineKind, Rgb, TextFont};
use drift_draft::page::Align;
use drift_solver::Definition;
use serde_json::{Value, json};

use super::args;
use super::raster::{self, Canvas};
use super::{Res, Session};

/// Pixels per page millimetre: about 100 dpi, so annotations come out at a readable size.
const PX_PER_MM: f64 = 4.0;
const UNDER: Rgb = Rgb([30, 110, 220]);
const FULL: Rgb = Rgb([20, 20, 20]);
const OVER: Rgb = Rgb([220, 40, 40]);
const CONSTRUCTION: Rgb = Rgb([150, 150, 150]);
const TAG: Rgb = Rgb([0, 130, 70]);
const LABEL: Rgb = Rgb([150, 60, 160]);
const GHOST: Rgb = Rgb([225, 140, 0]);
const MARK: Rgb = Rgb([190, 30, 45]);
const TINT: Rgb = Rgb([226, 230, 235]);
const GHOST_BAND: Rgb = Rgb([255, 214, 140]);

/// The short tag drawn for a relation.
fn tag(c: &Constraint) -> Option<&'static str> {
    Some(match c {
        Constraint::Horizontal { .. } | Constraint::HorizontalPoints { .. } => "H",
        Constraint::Vertical { .. } | Constraint::VerticalPoints { .. } => "V",
        Constraint::Parallel { .. } => "//",
        Constraint::Perpendicular { .. } => "L",
        Constraint::Equal { .. } => "=",
        Constraint::Tangent { .. } => "T",
        Constraint::Concentric { .. } => "CC",
        Constraint::Coradial { .. } => "CR",
        Constraint::Collinear { .. } => "COL",
        Constraint::PointOnCurve { .. } => "ON",
        Constraint::Symmetric { .. } => "SYM",
        Constraint::Midpoint { .. } | Constraint::MidpointOf { .. } => "M",
        Constraint::EqualDistance { .. } => "=",
        Constraint::Corner { .. } => "CNR",
        Constraint::Fix { .. }
        | Constraint::FixX { .. }
        | Constraint::FixY { .. }
        | Constraint::FixRadius { .. } => "FIX",
        Constraint::Smooth { .. } => "G1",
        _ => return None,
    })
}

const LEGEND: &str = "Curves: black = fully defined, blue = can still move, red = over-defined (conflict), \
grey dashed = construction. Green tags are relations: H horizontal, V vertical, // parallel, \
L perpendicular, = equal, T tangent, CC concentric, CR coradial, COL collinear, ON point on curve, \
SYM symmetric, M midpoint, CNR corner (a fillet's or chamfer's sharp corner), FIX fixed, G1 smooth. Purple labels are entity ids.";

/// Where a curve's label goes: halfway along it.
fn middle(pts: &[DVec2]) -> Option<(DVec2, DVec2)> {
    let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total / 2.0;
    for w in pts.windows(2) {
        let len = w[0].distance(w[1]);
        if len >= left && len > 0.0 {
            let dir = (w[1] - w[0]) / len;
            return Some((w[0] + dir * left, dir));
        }
        left -= len;
    }
    pts.first().map(|p| (*p, DVec2::X))
}

/// The least and most dimension text is sized in a picture, as parts of its size on paper.
const LEAST_TEXT: f64 = 0.7;
const MOST_TEXT: f64 = 3.0;

/// The scale a picture at 1 : `scale` of a drawing at 1 : `own` is sized for: its text,
/// arrows and patterns as the drawing's scale has them, unless that is too small to read
/// here, or so big it hides the drawing.
pub(super) fn sized_for(own: f64, scale: f64) -> f64 {
    own.clamp(scale * LEAST_TEXT, scale * MOST_TEXT)
}

/// The dashes (pixels) a curve's own or its layer's line type is drawn in; `None` for an
/// unbroken line. The colour over a curve is broken where the curve under it is.
fn dashes(doc: &drift_core::Document, id: EntityId) -> Option<Vec<f32>> {
    let e = doc.get(id)?;
    let own = e.appearance.line_type;
    let line_type = own.or_else(|| Some(doc.layer(e.layer)?.line_type))?;
    let pattern = drift_draft::page::dash_pattern(line_type);
    (!pattern.is_empty()).then(|| pattern.iter().map(|d| (d * PX_PER_MM) as f32).collect())
}

/// What the picture should show by default: the drawing and its dimension labels, with air
/// around it.
fn extent(s: &mut Session) -> Bounds {
    let ed = &s.editor;
    let mut b = ed.bounds();
    for (_, u) in ed.doc.underlays().filter(|(_, u)| u.visible) {
        let ub = u.bounds();
        if !ub.is_empty() {
            b.include(ub.min);
            b.include(ub.max);
        }
    }
    for (_, t) in ed.doc.texts() {
        b.include(t.at);
    }
    if b.is_empty() {
        return Bounds {
            min: DVec2::splat(-500.0),
            max: DVec2::splat(500.0),
        };
    }
    let doc = &ed.doc;
    for (id, c) in doc.constraints() {
        if !doc.shown(drift_core::AnnotationRef::Dimension(id)).sheets {
            continue;
        }
        if let (Some(anchor), Some(offset)) = (
            drift_edit::labels::dimension_anchor(doc, c),
            doc.model_placement(id),
        ) {
            b.include(anchor + offset);
        }
    }
    let size = (b.max - b.min).max(DVec2::splat(1.0));
    let pad = size.max_element() * 0.08;
    Bounds {
        min: b.min - DVec2::splat(pad),
        max: b.max + DVec2::splat(pad),
    }
}

/// A sheet as it prints: its views in their frames, its own notes and dimensions, its title
/// block and border.
fn render_sheet(s: &mut Session, a: &Value, which: &Value, image: &mut Option<Vec<u8>>) -> Res {
    for key in [
        "region",
        "relations",
        "labels",
        "dof_colors",
        "points",
        "dimensions",
    ] {
        if a.get(key).is_some_and(|v| !v.is_null()) {
            return Err(format!(
                "`{key}` is for a picture of the model, not of a sheet: a sheet is drawn as \
                 it prints (what a view shows is the view's own: views update, `shows`)"
            ));
        }
    }
    let id = super::sheets::sheet(&s.editor.doc, which)?;
    let max_px = args::opt_f64(a, "width")?
        .unwrap_or(1600.0)
        .clamp(64.0, 4096.0);
    let painter = s.painter();
    s.patterns.update(s.editor.doc.custom_patterns());
    let patterns = &s.patterns;
    let drawing = crate::output::as_finished(&mut s.editor, |ed| {
        let sheet = ed.doc.sheet(id)?.clone();
        let count = ed.doc.sheets().count();
        let place = ed.doc.sheets().position(|(x, _)| x == id).unwrap_or(0);
        let views = ed.doc.placed_views(&sheet);
        let number = (place + 1, count);
        Some(crate::output::sheet_drawing(
            ed, patterns, &painter, &sheet, &views, number,
        ))
    })
    .ok_or("no such sheet")?;
    let size = drawing.size;
    if size.min_element() <= 0.0 {
        return Err("the sheet has no size".into());
    }
    let mm_per_px = size.max_element() / max_px;
    let (w, h) = (
        (size.x / mm_per_px).round().max(16.0) as u32,
        (size.y / mm_per_px).round().max(16.0) as u32,
    );
    let mut canvas = Canvas::new(w, h, size).ok_or("the picture is too big")?;
    raster::draw_over(&mut canvas, &drawing, |_| {});
    *image = Some(canvas.png()?);
    let doc = &s.editor.doc;
    let views: Vec<Value> = doc
        .sheet(id)
        .map(|sh| doc.placed_views(sh))
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let b = v.frame.bounds();
            json!({
                "index": i, "name": v.name,
                "frame": [args::num(b.min.x), args::num(b.min.y), args::num(b.max.x), args::num(b.max.y)],
            })
        })
        .collect();
    Ok(json!({
        "sheet": id.to_string(),
        "width": w, "height": h,
        "paper_size": args::pt(size),
        "mm_per_pixel": args::num(mm_per_px),
        "pixel_to_paper": "x = px * mm_per_pixel; y = paper_size[1] - py * mm_per_pixel (paper mm from the bottom left corner, y up)",
        "views": views,
    }))
}

pub(super) fn render(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    if let Some(which) = a.get("sheet").filter(|v| !v.is_null()) {
        return render_sheet(s, a, which, image);
    }
    let region = match a.get("region") {
        Some(Value::Array(v)) if v.len() == 4 => {
            let n: Vec<f64> = v.iter().filter_map(Value::as_f64).collect();
            if n.len() != 4 || n[0] == n[2] || n[1] == n[3] {
                return Err("`region` is [min_x, min_y, max_x, max_y], with a size".into());
            }
            Bounds {
                min: DVec2::new(n[0].min(n[2]), n[1].min(n[3])),
                max: DVec2::new(n[0].max(n[2]), n[1].max(n[3])),
            }
        }
        None | Some(Value::Null) => extent(s),
        _ => return Err("`region` is [min_x, min_y, max_x, max_y]".into()),
    };
    let max_px = args::opt_f64(a, "width")?
        .unwrap_or(1024.0)
        .clamp(64.0, 4096.0);
    let size = region.max - region.min;
    // The longer side of the region gets the size asked for.
    let mm_per_px = size.max_element() / max_px;
    let (w, h) = (
        (size.x / mm_per_px).round().max(16.0) as u32,
        (size.y / mm_per_px).round().max(16.0) as u32,
    );
    let page = DVec2::new(f64::from(w), f64::from(h)) / PX_PER_MM;
    let scale = size.x / page.x;
    let show_dims = args::opt_bool(a, "dimensions")?.unwrap_or(true);
    let show_dof = args::opt_bool(a, "dof_colors")?.unwrap_or(true);
    let show_tags = args::opt_bool(a, "relations")?.unwrap_or(true);
    let show_points = args::opt_bool(a, "points")?.unwrap_or(true);
    let labels = args::opt_str(a, "labels")?.unwrap_or("curves");
    if !matches!(labels, "none" | "curves" | "all") {
        return Err("`labels` is none, curves or all".into());
    }

    let sized_for = sized_for(s.editor.doc.draft_style().scale, scale);

    let painter = s.painter();
    s.patterns.update(s.editor.doc.custom_patterns());
    let center = region.center();
    let drawing = crate::output::view_drawing(
        &mut s.editor,
        &s.patterns,
        &painter,
        center,
        scale,
        sized_for,
        page,
        show_dims,
    );
    let mut canvas = Canvas::new(w, h, page).ok_or("the picture is too big")?;
    if s.tinted {
        let sheet = vec![
            DVec2::ZERO,
            DVec2::new(page.x, 0.0),
            page,
            DVec2::new(0.0, page.y),
        ];
        canvas.fill(&[sheet], TINT, 1.0, tiny_skia::FillRule::Winding);
    }
    // World millimetres onto the page.
    let to_page = |p: DVec2| page / 2.0 + (p - center) / scale;
    // What a Simplify changed, as it was, under the drawing as it is now: a wide amber
    // band with a dot at each end of every curve there was, so that what was many short
    // pieces shows as a string of dots under the one curve they became.
    for shape in &s.ghost {
        let pts: Vec<DVec2> = args::polyline(shape).into_iter().map(to_page).collect();
        canvas.stroke(&pts, false, GHOST_BAND, 5.0, None);
    }
    for shape in &s.ghost {
        let pts: Vec<DVec2> = args::polyline(shape).into_iter().map(to_page).collect();
        for end in [pts.first(), pts.last()].into_iter().flatten() {
            canvas.dot(*end, 2.2, GHOST);
        }
    }
    // Underlays' pictures, over filled areas and under the curves (as on the canvas).
    let doc = &s.editor.doc;
    raster::draw_over(&mut canvas, &drawing, |canvas| {
        for (_, u) in doc.underlays().filter(|(_, u)| u.visible) {
            for image in u.images.iter() {
                let at = u.to_world(image.at);
                canvas.image(
                    image,
                    to_page(at),
                    (u.to_world(image.at + image.across) - at) / scale,
                    (u.to_world(image.at + image.down) - at) / scale,
                    u.opacity,
                );
            }
        }
    });

    let px = 1.0 / PX_PER_MM; // a pixel, in page mm
    let ed = &s.editor;
    let doc = &ed.doc;
    let analysis = ed.analysis();
    // (Walls' faces and offsets' pieces are generated from their source, never solver
    // unknowns: nothing of their own can move.)
    let generated = doc.generated_entities();
    let state = |id: EntityId| match analysis.definitions.get(&id) {
        Some(Definition::Over) => OVER,
        Some(Definition::Full) => FULL,
        None if generated.contains(&id) => FULL,
        _ => UNDER,
    };
    let mut curves = Vec::new();
    for (id, e) in doc.iter() {
        if e.kind.is_point() || !doc.is_visible(id) {
            continue;
        }
        let Some(shape) = doc.shape(id) else { continue };
        let pts: Vec<DVec2> = args::polyline(&shape).into_iter().map(to_page).collect();
        curves.push((id, e.kind, e.style, pts));
    }
    if show_dof {
        for (id, _, style, pts) in &curves {
            let (c, dash) = if *style == LineKind::Solid {
                (state(*id), dashes(doc, *id))
            } else {
                (CONSTRUCTION, Some(vec![6.0, 4.0]))
            };
            let c = if analysis.conflicts.iter().any(|k| {
                doc.constraint(*k)
                    .is_some_and(|k| k.entities().any(|x| x == *id))
            }) {
                OVER
            } else {
                c
            };
            canvas.stroke(pts, false, c, 1.6, dash);
        }
    }
    if show_points {
        for (id, kind, style, _) in &curves {
            if *style != LineKind::Solid {
                continue;
            }
            let ends: Vec<EntityId> = match kind {
                EntityKind::Circle { center, .. } | EntityKind::Ellipse { center, .. } => {
                    vec![*center]
                }
                k => k.ends().map(|e| e.to_vec()).unwrap_or_default(),
            };
            let _ = id;
            for p in ends {
                if let Ok(at) = doc.point(p) {
                    let c = if show_dof { state(p) } else { FULL };
                    canvas.dot(to_page(at), 2.5, c);
                }
            }
        }
    }
    let text_h = 9.0 * px * 0.7;
    if show_tags {
        // Tags beside the curve (or point) they apply to, stacked when there are several.
        let mut per: BTreeMap<EntityId, usize> = BTreeMap::new();
        for (_, c) in doc.constraints() {
            let Some(t) = tag(c) else { continue };
            let Some(owner) = c
                .entities()
                .find(|e| doc.get(*e).is_some_and(|x| !x.kind.is_point()))
                .or_else(|| c.entities().next())
            else {
                continue;
            };
            let Some((at, dir)) = curves
                .iter()
                .find(|(id, ..)| *id == owner)
                .and_then(|(_, _, _, pts)| middle(pts))
                .or_else(|| doc.point(owner).ok().map(|p| (to_page(p), DVec2::X)))
            else {
                continue;
            };
            let n = per.entry(owner).or_default();
            let normal = dir.perp();
            let along = dir * (*n as f64 * 14.0 * px);
            *n += 1;
            let spot = at + normal * (9.0 * px) + along;
            canvas.text(
                t,
                &TextFont::Sans,
                spot,
                text_h,
                0.0,
                Align::Center,
                TAG,
                2.5,
            );
        }
    }
    if labels != "none" {
        for (id, _, _, pts) in &curves {
            if let Some((at, dir)) = middle(pts) {
                let spot = at - dir.perp() * (12.0 * px);
                canvas.text(
                    &id.to_string(),
                    &TextFont::Sans,
                    spot,
                    text_h,
                    0.0,
                    Align::Center,
                    LABEL,
                    2.5,
                );
            }
        }
        if labels == "all" {
            for (id, e) in doc.iter() {
                if let EntityKind::Point(p) = e.kind
                    && doc.users_of(id).next().is_some()
                {
                    let spot = to_page(p) + DVec2::new(4.0, 4.0) * px;
                    canvas.text(
                        &id.to_string(),
                        &TextFont::Sans,
                        spot,
                        text_h * 0.85,
                        0.0,
                        Align::Left,
                        LABEL,
                        2.5,
                    );
                }
            }
        }
    }
    // The numbers of the closed areas, each in its area.
    for (at, label) in &s.marks {
        let spot = to_page(*at) + DVec2::new(0.0, text_h * 0.9);
        canvas.text(
            label,
            &TextFont::Sans,
            spot,
            text_h * 1.8,
            0.0,
            Align::Center,
            MARK,
            3.5,
        );
    }
    *image = Some(canvas.png()?);
    Ok(json!({
        "width": w, "height": h,
        "region": [args::num(region.min.x), args::num(region.min.y), args::num(region.max.x), args::num(region.max.y)],
        "mm_per_pixel": args::num(mm_per_px),
        "pixel_to_world": "x = region[0] + px * mm_per_pixel; y = region[3] - py * mm_per_pixel",
        "legend": LEGEND,
        "sketch": s.status(),
    }))
}
