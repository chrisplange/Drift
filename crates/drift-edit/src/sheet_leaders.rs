//! Where a sheet note's leader points: finding what is at a spot of the paper, and adding,
//! re-attaching and removing leaders.

use drift_core::{
    Anchor, DVec2, Document, FillId, InstanceId, LeftOut, PlacedView, PortId, Shape, Sheet,
    SheetAnnotation, SheetAnnotationId, SheetId, SheetLeader, TagHost,
};
use drift_geom::{SnapKind, SnapOptions};

use crate::editor::{EditError, Editor, Pointer};
use crate::sheet_copies::with_ports;

/// What a leader dropped at a spot of the paper would point at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetSpot {
    /// The viewport (by index) the spot is seen through; `None`: the paper itself.
    pub viewport: Option<usize>,
    pub to: Anchor,
    /// The curve or point it is on, to show which: a copy of a block's curve among them
    /// (the leader then points at that spot of the model, as nothing can be tied to a copy).
    pub shape: Option<Shape>,
    /// The block's copy or the fill it is on. (What a curve or a point belongs to is found
    /// when the edit is committed.)
    pub host: Option<TagHost>,
}

impl SheetSpot {
    /// A leader to it, with `sheet` having ids on its viewports ([`stand_in_ports`]).
    pub fn leader(&self, sheet: &Sheet) -> SheetLeader {
        match self
            .viewport
            .and_then(|i| sheet.viewports.get(i))
            .and_then(|p| p.id)
        {
            Some(port) => SheetLeader {
                host: self.host,
                ..SheetLeader::through(port, self.to)
            },
            None => SheetLeader {
                port: None,
                ..SheetLeader::through(PortId(0), self.to)
            },
        }
    }
}

/// `sheet` with an id on every viewport: a stand-in where it has none yet, for laying out
/// what isn't on the sheet yet.
pub fn stand_in_ports(sheet: &Sheet) -> Sheet {
    let mut s = sheet.clone();
    for (i, p) in s.viewports.iter_mut().enumerate() {
        p.id.get_or_insert(PortId(u32::MAX - i as u32));
    }
    s
}

/// The viewport of `sheet` under paper point `at`: the topmost whose frame holds it, as
/// `(index, view)`.
pub fn port_at(doc: &Document, sheet: &Sheet, at: DVec2) -> Option<(usize, PlacedView)> {
    sheet
        .viewports
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, p)| Some((i, PlacedView::new(p.view, doc.view(p.view)?, p))))
        .find(|(_, v)| {
            let b = v.frame.bounds();
            at.cmpge(b.min).all() && at.cmple(b.max).all()
        })
}

/// A curve's ends, or a point.
fn ends(shape: &Shape) -> Vec<DVec2> {
    match *shape {
        Shape::Point(p) => vec![p],
        Shape::Line { a, b } => vec![a, b],
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => [start, start + sweep]
            .map(|t| center + DVec2::from_angle(t) * radius)
            .to_vec(),
        Shape::Bezier { p } => vec![p[0], p[3]],
        _ => Vec::new(),
    }
}

impl Editor {
    /// The curve of a block's copy nearest `p` within `tol`, and the spot on it (its end, if
    /// that is within `tol`): copies a view leaves out (`hidden`) aside.
    pub fn block_curve_at(
        &self,
        p: DVec2,
        tol: f64,
        hidden: &LeftOut,
    ) -> Option<(InstanceId, Shape, DVec2)> {
        self.block_curve_in(p, tol, &|id, i| {
            !hidden.layer(i.layer)
                && !hidden.copy(id)
                && self.doc.layer(i.layer).is_none_or(|l| l.visible)
        })
    }

    /// [`Self::block_curve_at`], among the copies `takes` says.
    pub(crate) fn block_curve_in(
        &self,
        p: DVec2,
        tol: f64,
        takes: &dyn Fn(InstanceId, &drift_core::Instance) -> bool,
    ) -> Option<(InstanceId, Shape, DVec2)> {
        let editing = self.block_edit.map(|e| e.instance);
        let mut best: Option<(f64, InstanceId, Shape)> = None;
        for (id, i) in self.doc.instances() {
            if Some(id) == editing || !takes(id, i) {
                continue;
            }
            let b = self.instance_bounds(id);
            if b.is_empty()
                || p.cmplt(b.min - DVec2::splat(tol)).any()
                || p.cmpgt(b.max + DVec2::splat(tol)).any()
            {
                continue;
            }
            for item in self.doc.instance_shown(id) {
                let d = drift_geom::distance(&item.shape, p);
                if d <= tol && best.as_ref().is_none_or(|(was, ..)| d < *was) {
                    best = Some((d, id, item.shape));
                }
            }
        }
        let (_, copy, shape) = best?;
        let end = ends(&shape)
            .into_iter()
            .filter(|e| e.distance(p) <= tol)
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
        let at = end.unwrap_or_else(|| drift_geom::nearest_point(&shape, p));
        Some((copy, shape, at))
    }

    /// What a leader clicked at `p` points at through a view leaving out `hidden`: a
    /// point or curve, or a spot on a block's copy; with its shape, and that copy.
    pub(crate) fn leader_spot(
        &self,
        p: &Pointer,
        hidden: &LeftOut,
    ) -> Option<(Anchor, Shape, Option<TagHost>)> {
        let drawn = |to: &Anchor| {
            let e = to.entity()?;
            let shown = !hidden.entity(&self.doc, e);
            shown.then(|| self.doc.shape(e))?
        };
        if let Some(to) = crate::tools::leader_target_seen(self, p, Some(hidden))
            && let Some(shape) = drawn(&to)
        {
            return Some((to, shape, None));
        }
        let (copy, shape, at) = self.block_curve_at(p.raw, p.tolerance, hidden)?;
        Some((Anchor::Free(at), shape, Some(TagHost::Copy(copy))))
    }

    /// The topmost fill a view leaving out `hidden` draws at `p`, as the fills were
    /// last found (a wall's poché is the wall's).
    pub(crate) fn fill_seen_at(&self, p: DVec2, hidden: &LeftOut) -> Option<FillId> {
        if self.block_edit.is_some() {
            return None;
        }
        let shapes = self.fill_shapes_last()?;
        let owners = self.wall_owners();
        self.fills_in_order().into_iter().rev().find(|id| {
            let seen = |f: &drift_core::Fill| {
                !hidden.layer(f.layer) && self.doc.layer(f.layer).is_none_or(|l| l.visible)
            };
            !owners.fills.contains_key(id)
                && !hidden.fill(*id)
                && self.doc.fill(*id).is_some_and(seen)
                && shapes
                    .get(id)
                    .is_some_and(|s| !s.lost && s.region.contains(p))
        })
    }

    /// What a leader dropped at `paper` of `sheet` points at: geometry within `reach` (paper
    /// mm) in the view there, else that spot of the model seen through the view (always, if
    /// not `attach`), else the paper.
    pub fn sheet_spot(&self, sheet: &Sheet, paper: DVec2, reach: f64, attach: bool) -> SheetSpot {
        let Some((index, v)) = port_at(&self.doc, sheet, paper) else {
            return SheetSpot {
                viewport: None,
                to: Anchor::Free(paper),
                shape: None,
                host: None,
            };
        };
        let world = v.to_world(paper);
        let out = self.left_out(&v.hidden_layers, &v.hidden_things);
        let mut p = Pointer::new(world, reach * v.scale);
        p.snap = self.sketch_snap(
            world,
            SnapOptions {
                tolerance: p.tolerance,
                grid: None,
                from: None,
            },
            |e| out.entity(&self.doc, e),
        );
        // (Only to say which point: the spot on a curve is the pointer's own.)
        if p.snap
            .is_some_and(|s| !s.kind.is_point() || s.kind == SnapKind::Grid)
        {
            p.snap = None;
        }
        let hit = attach.then(|| self.leader_spot(&p, &out)).flatten();
        let host = match hit {
            Some((_, _, host)) => host,
            None => v
                .fills
                .then(|| self.fill_seen_at(world, &out))
                .flatten()
                .map(TagHost::Fill),
        };
        SheetSpot {
            viewport: Some(index),
            to: hit.map_or(Anchor::Free(world), |(to, ..)| to),
            shape: hit.map(|(_, shape, _)| shape),
            host,
        }
    }

    /// `a` with its stand-in ports (of `stand_in`, see [`stand_in_ports`]) swapped for the
    /// sheet's own, given now where a viewport has none. Inside the open step.
    pub(crate) fn tie_stand_ins(
        &mut self,
        sheet: SheetId,
        stand_in: &Sheet,
        a: SheetAnnotation,
    ) -> SheetAnnotation {
        let mut ties = Vec::new();
        for p in a.ports() {
            if let Some((i, _)) = stand_in.port(p)
                && let Some(real) = self.doc.tie_viewport(sheet, i)
            {
                ties.push((p, real));
            }
        }
        with_ports(a, &|p| {
            ties.iter()
                .find(|(from, _)| *from == p)
                .map_or(p, |(_, to)| *to)
        })
    }

    /// Replace a sheet annotation by `a`, whose ports are `stand_in`'s: one undoable step
    /// (none if it is the same or isn't there).
    pub fn set_sheet_annotation_tied(
        &mut self,
        sheet: SheetId,
        stand_in: &Sheet,
        id: SheetAnnotationId,
        a: SheetAnnotation,
        label: &str,
    ) -> Result<(), EditError> {
        if self
            .doc
            .sheet_annotation(sheet, id)
            .is_none_or(|was| *was == a)
        {
            return Ok(());
        }
        self.sheet_step(label, |ed| {
            let a = ed.tie_stand_ins(sheet, stand_in, a);
            ed.doc.set_sheet_annotation(sheet, id, a)
        })
    }
}

/// A note with leader `k` pointing at `spot` (`None`: a new leader, ending as its others do).
/// The text stays where it is.
pub fn with_leader(
    a: &SheetAnnotation,
    k: Option<usize>,
    spot: &SheetSpot,
    stand_in: &Sheet,
) -> SheetAnnotation {
    let mut a = a.clone();
    if let SheetAnnotation::Note { leaders, .. } = &mut a {
        let to = spot.leader(stand_in);
        match k {
            Some(k) => {
                if let Some(l) = leaders.get_mut(k) {
                    l.port = to.port;
                    l.leader.to = to.leader.to;
                    (l.host, l.spot) = (to.host, None);
                }
            }
            None => {
                let mut l = to;
                if let Some(first) = leaders.first() {
                    l.leader.end = first.leader.end;
                    l.leader.shoulder = first.leader.shoulder;
                    l.leader.shoulder_len = first.leader.shoulder_len;
                }
                leaders.push(l);
            }
        }
    }
    a
}

/// A note without leader `k`.
pub fn without_leader(a: &SheetAnnotation, k: usize) -> SheetAnnotation {
    let mut a = a.clone();
    if let SheetAnnotation::Note { leaders, .. } = &mut a
        && k < leaders.len()
    {
        leaders.remove(k);
    }
    a
}
