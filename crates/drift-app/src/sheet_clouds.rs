//! Revision clouds on a sheet ([`RevisionCloud`]): the scallops and the tag they print, and
//! how they are laid out to be picked.

use drift_core::{CloudShow, DVec2, Document, PlacedView, RevisionCloud, Sheet};
use drift_draft::cloud::{CloudArc, cloud_arcs};
use drift_draft::page::{Align, Pen, Prim, TextStyle, text_width};
use eframe::egui::Pos2;

use crate::overlay::ScreenMap;
use crate::sheet_lines::LineLayout;

/// The weight a cloud and its tag are drawn in (mm).
const WEIGHT: f64 = 0.5;
/// How long a tag's sides are, for the height of the drawing's text.
const SIDE: f64 = 3.6;
/// Where a tag's text stands in it, from its foot, and how much of its width it takes, as
/// parts of its height and width there.
const FOOT: f64 = 0.16;
const FILL: f64 = 0.85;

/// What of a cloud its sheet draws now.
pub struct Drawn {
    pub arcs: Vec<CloudArc>,
    /// The middle of its tag, and the revision's name in it.
    pub tag: Option<(DVec2, String)>,
}

/// What is drawn of `c` on `sheet`: `None` for nothing (its revision's clouds are hidden, or it
/// is off any paper).
pub fn drawn(doc: &Document, sheet: &Sheet, c: &RevisionCloud) -> Option<Drawn> {
    let issue = c.issue.and_then(|i| doc.issue(i));
    let show = issue.map_or(CloudShow::All, |i| i.clouds);
    if show == CloudShow::Hidden {
        return None;
    }
    let ring = doc.cloud_ring(sheet, c)?;
    let from = *ring.first()?;
    let out = Drawn {
        arcs: match show {
            CloudShow::All => cloud_arcs(&ring, c.arc),
            CloudShow::TagOnly | CloudShow::Hidden => Vec::new(),
        },
        tag: c
            .tag
            .zip(issue)
            .map(|(tag, i)| (from + tag, i.rev.trim().to_owned())),
    };
    (!out.arcs.is_empty() || out.tag.is_some()).then_some(out)
}

/// Whether anything of annotation `a` is drawn on `sheet`: all but some revision clouds are.
pub fn is_drawn(doc: &Document, sheet: &Sheet, a: &drift_core::SheetAnnotation) -> bool {
    let drift_core::SheetAnnotation::Cloud(c) = a else {
        return true;
    };
    let issue = c.issue.and_then(|i| doc.issue(i));
    let some = match issue.map_or(CloudShow::All, |i| i.clouds) {
        CloudShow::All => true,
        CloudShow::TagOnly => c.tag.is_some(),
        CloudShow::Hidden => false,
    };
    some && doc.cloud_ring(sheet, c).is_some()
}

/// How wide and high a tag is (paper mm).
pub fn tag_size(doc: &Document) -> DVec2 {
    let side = SIDE * doc.draft_style().text_height;
    DVec2::new(side, side * 3.0_f64.sqrt() / 2.0)
}

fn triangle(at: DVec2, size: DVec2) -> [DVec2; 3] {
    let (w, h) = (size.x / 2.0, size.y / 2.0);
    [
        at + DVec2::new(-w, -h),
        at + DVec2::new(w, -h),
        at + DVec2::new(0.0, h),
    ]
}

/// What cloud `c` prints on `sheet`.
pub fn prims(doc: &Document, sheet: &Sheet, c: &RevisionCloud) -> Vec<(Pen, Prim)> {
    let Some(drawn) = drawn(doc, sheet, c) else {
        return Vec::new();
    };
    let pen = Pen::new(WEIGHT);
    let mut out: Vec<(Pen, Prim)> = drawn
        .arcs
        .iter()
        .map(|a| {
            let arc = Prim::Arc {
                center: a.center,
                radius: a.radius,
                start: a.start,
                sweep: a.sweep,
            };
            (pen, arc)
        })
        .collect();
    if let Some((at, rev)) = drawn.tag {
        let size = tag_size(doc);
        let ring = Prim::Polyline {
            points: triangle(at, size).to_vec(),
            closed: true,
        };
        out.push((pen, ring));
        // As high as the drawing's text, or as fits between the sloping sides at its top.
        let wide = text_width(&rev, 1.0);
        let most = FILL * size.x * (1.0 - FOOT) / (wide + FILL * size.x / size.y);
        let height = doc.draft_style().text_height.min(most);
        if !rev.is_empty() {
            let text = Prim::Text {
                at: at - DVec2::Y * size.y * (0.5 - FOOT),
                height,
                angle: 0.0,
                align: Align::Center,
                text: rev,
                style: TextStyle::REGULAR,
                font: None,
            };
            out.push((Pen::new(0.18), text));
        }
    }
    out
}

/// Cloud `c` laid out on a map of the paper, to be picked by its scallops or anywhere in its
/// tag (never inside the cloud, so what is under it can still be). `None` for one that isn't
/// drawn.
pub fn layout(
    paper: &ScreenMap,
    doc: &Document,
    sheet: &Sheet,
    c: &RevisionCloud,
) -> Option<LineLayout> {
    let drawn = drawn(doc, sheet, c)?;
    let to_screen = |p: DVec2| paper.to_screen(p);
    let mut outline: Vec<Pos2> = drawn
        .arcs
        .iter()
        .flat_map(|a| (0..6).map(|k| to_screen(a.at(f64::from(k) / 6.0))))
        .collect();
    outline.extend(outline.first().copied());
    let tag: Vec<Pos2> = drawn
        .tag
        .map(|(at, _)| triangle(at, tag_size(doc)).map(to_screen).to_vec())
        .unwrap_or_default();
    let mut edge = tag.clone();
    edge.extend(tag.first().copied());
    Some(LineLayout {
        outline,
        heads: if edge.is_empty() {
            Vec::new()
        } else {
            vec![edge]
        },
        filled: false,
        tag,
    })
}

/// A new cloud round `ring` (paper mm) on `sheet`, and which of the sheet's viewports it is
/// tied to: the topmost whose frame holds it all, if one does (its `port` is left for the
/// caller, which gives that an id). It is for the revision that is open, if one is, its tag
/// just outside its upper right corner.
pub fn new_cloud(
    doc: &Document,
    sheet: &Sheet,
    ring: Vec<DVec2>,
) -> (RevisionCloud, Option<usize>) {
    let b: drift_core::Bounds = ring
        .iter()
        .map(|p| drift_core::Bounds::from_point(*p))
        .collect();
    let first = ring.first().copied().unwrap_or_default();
    let tag = b.max + tag_size(doc) / 2.0 + DVec2::splat(1.0) - first;
    let view = sheet.viewports.iter().enumerate().rev().find_map(|(i, p)| {
        let v = PlacedView::new(p.view, doc.view(p.view)?, p);
        let f = v.frame.bounds();
        let inside = |p: &DVec2| p.cmpge(f.min).all() && p.cmple(f.max).all();
        ring.iter().all(inside).then_some((i, v))
    });
    let ring = match &view {
        Some((_, v)) => ring.iter().map(|p| v.to_world(*p)).collect(),
        None => ring,
    };
    let cloud = RevisionCloud {
        ring,
        port: None,
        issue: doc.open_issue(),
        tag: Some(tag),
        arc: drift_core::sheet_annotations::NEW_CLOUD_ARC,
    };
    (cloud, view.map(|(i, _)| i))
}

/// `c` with corner `k` put at `to` (paper mm). Its tag stays where it is.
pub fn with_corner(
    doc: &Document,
    sheet: &Sheet,
    c: &RevisionCloud,
    k: usize,
    to: DVec2,
) -> Option<RevisionCloud> {
    let was = *doc.cloud_ring(sheet, c)?.get(k)?;
    let mut c = c.clone();
    let corner = match c.port {
        Some(port) => doc.port_view(sheet, port)?.to_world(to),
        None => to,
    };
    *c.ring.get_mut(k)? = corner;
    if k == 0 {
        c.tag = c.tag.map(|t| t + was - to);
    }
    Some(c)
}
