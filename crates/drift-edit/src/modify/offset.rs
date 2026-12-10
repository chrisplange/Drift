use drift_core::{Constraint, ConstraintId, DVec2, EntityId, EntityKind, Shape, tolerance};
use drift_geom::offsets::{OffsetPiece, piece_end};

use super::invalid;
use crate::editor::{EditError, Editor};

/// How far the selection moves for the pointer during a move from `start` (the pointer where
/// the move began) with base point `base`: it follows the pointer's motion, and when the
/// pointer snaps (to geometry or the grid), the base point lands exactly on the snap.
pub fn move_offset(start: DVec2, base: DVec2, p: &crate::editor::Pointer) -> DVec2 {
    if p.snap.is_some() {
        p.pos() - base
    } else {
        p.raw - start
    }
}

impl Editor {
    /// The connected chain of curves through `id`, in order, with each curve's direction
    /// (true = as stored), and whether it closes (see
    /// [`chain_through`](drift_geom::offsets::chain_through)).
    pub fn chain(&self, id: EntityId) -> (Vec<(EntityId, bool)>, bool) {
        drift_geom::offsets::chain_through(&self.doc, id)
    }

    /// Offset shapes for a chain at signed distance `d` (see
    /// [`pieces`](drift_geom::offsets::pieces)), as an edit's error when it can't be done.
    pub fn offset_shapes(
        &self,
        chain: &[(EntityId, bool)],
        closed: bool,
        d: f64,
    ) -> Result<Vec<OffsetPiece>, EditError> {
        drift_geom::offsets::pieces(&self.doc, chain, closed, d).map_err(|e| invalid(e.to_string()))
    }

    /// The signed offset distance for a chain so the result lies on the side of `side`.
    pub fn offset_side(&self, chain: &[(EntityId, bool)], side: DVec2) -> f64 {
        drift_geom::offsets::side_of(&self.doc, chain, side).sign()
    }

    /// Offset the chain through curve `id` by `distance` towards `side`: an offset record
    /// (#247) whose pieces (lines, arcs, circles, pen curves) are made from the chain and
    /// follow it, with one distance dimension on the picked curve. The offset is one object:
    /// picking a piece picks it, Detach makes its pieces plain curves.
    pub fn offset(
        &mut self,
        id: EntityId,
        distance: f64,
        at: DVec2,
    ) -> Result<drift_core::OffsetId, EditError> {
        if !(distance > 0.0 && distance.is_finite()) {
            return Err(invalid("the offset distance must be positive"));
        }
        let (chain, closed) = self.chain(id);
        if chain.iter().any(|(c, _)| self.offset_of(*c).is_some()) {
            return Err(invalid("Detach the offset first"));
        }
        // (A guide's offset would land on the locked guides layer and follow the guide: draw
        // a line on the guide and offset that.)
        if chain.iter().any(|(c, _)| self.guide_link(*c).is_some()) {
            return Err(invalid(
                "A guide can't be offset: draw a line on it and offset that",
            ));
        }
        let side = drift_geom::offsets::side_of(&self.doc, &chain, at);
        // (Checked now, so an offset that can't be made is refused rather than made empty.)
        self.offset_shapes(&chain, closed, side.sign() * distance)?;
        let picked = chain.iter().position(|(c, _)| *c == id).unwrap_or(0);
        // The dimension sits where the side was pointed at along the picked curve.
        let along = match self.doc.shape(id) {
            Some(shape @ Shape::Line { .. }) => drift_geom::param_of(&shape, at),
            _ => 0.5,
        };
        let record =
            drift_core::Offset::new(chain.iter().map(|(c, _)| *c).collect(), side, distance);
        self.doc.begin();
        let mut made = None;
        let result = (|| -> Result<(), EditError> {
            let x = self
                .doc
                .add_offset(record)
                .map_err(|e| invalid(e.to_string()))?;
            self.doc
                .add_property_dim(drift_core::PropertyDim {
                    target: drift_core::PropertyRef::OffsetDistance(x),
                    seg: picked as u16,
                    along,
                    out: 0.0,
                })
                .map_err(|e| invalid(e.to_string()))?;
            made = Some(x);
            Ok(())
        })();
        self.finish(result, "Offset")?;
        made.ok_or(EditError::Conflict)
    }

    /// The offset as it was made before #247: plain curves with per-side distance dimensions
    /// (lines: Parallel and PointLineDistance each, one shown; arcs and circles share the
    /// centre; ellipses and pen curves are fitted copies), one distance to change through
    /// [`Editor::offset_family`]. Kept for the Drift script's `room … walls` and `wall …
    /// thick`, which relate and dimension the pieces (`agent/script/run.rs`), until the
    /// script builds real walls; everything else makes an [`Editor::offset`] record.
    pub fn offset_plain(
        &mut self,
        id: EntityId,
        distance: f64,
        side: DVec2,
    ) -> Result<Vec<EntityId>, EditError> {
        if !(distance > 0.0 && distance.is_finite()) {
            return Err(invalid("the offset distance must be positive"));
        }
        let (chain, closed) = self.chain(id);
        let d = self.offset_side(&chain, side) * distance;
        let pieces = self.offset_shapes(&chain, closed, d)?;
        let doc_err = |e: drift_core::DocumentError| invalid(e.to_string());
        self.doc.begin();
        let mut created = Vec::new();
        // Each line's distance dimension, with the line it offsets.
        let mut distances: Vec<(ConstraintId, EntityId)> = Vec::new();
        let result = (|| -> Result<(), EditError> {
            // A whole circle's offset is one circle on the same centre, with no ends.
            if let [piece] = pieces.as_slice()
                && let Shape::Circle { radius, .. } = piece.shape
                && let Some(EntityKind::Circle { center, .. }) =
                    self.doc.get(chain[piece.source].0).map(|x| x.kind)
            {
                let new = self.doc.add_circle(center, radius).map_err(doc_err)?;
                self.doc.copy_look(chain[piece.source].0, new);
                created.push(new);
                return Ok(());
            }
            // Points at each piece's start and end in travel order; pieces that meet share
            // one.
            let n = pieces.len();
            let same = |a: DVec2, b: DVec2| a.distance(b) <= tolerance::same(b.abs().max_element());
            let mut starts = Vec::with_capacity(n);
            let mut ends: Vec<(EntityId, DVec2)> = Vec::with_capacity(n);
            for (k, piece) in pieces.iter().enumerate() {
                let s = piece_end(&piece.shape, piece.forward, false);
                let e = piece_end(&piece.shape, piece.forward, true);
                let start_point = match ends.last() {
                    Some(&(prev, at)) if same(at, s) => prev,
                    _ => self.doc.add_point(s),
                };
                starts.push(start_point);
                let closes = closed
                    && k == n - 1
                    && starts[0] != start_point
                    && self.doc.point(starts[0]).is_ok_and(|q| same(q, e));
                let end_point = if closes {
                    starts[0]
                } else {
                    self.doc.add_point(e)
                };
                ends.push((end_point, e));
            }
            // The handles of the fitted curves made so far: (piece, its start handle, its
            // end handle), to keep runs of them smooth where they join.
            let mut handles: Vec<(usize, EntityId, EntityId)> = Vec::new();
            for (k, piece) in pieces.iter().enumerate() {
                let (orig, _) = chain[piece.source];
                let (s, e) = (starts[k], ends[k].0);
                let new = match (piece.shape, self.doc.get(orig).map(|x| x.kind)) {
                    (Shape::Line { .. }, _) if piece.bridge => {
                        self.doc.add_line(s, e).map_err(doc_err)?
                    }
                    (Shape::Line { .. }, _) => {
                        let line = self.doc.add_line(s, e).map_err(doc_err)?;
                        self.relate(Constraint::Parallel { a: orig, b: line });
                        if let Some(dim) = self.relate(Constraint::PointLineDistance {
                            point: s,
                            line: orig,
                            value: distance,
                        }) {
                            distances.push((dim, orig));
                        }
                        line
                    }
                    (Shape::Arc { .. }, Some(EntityKind::Arc { center, .. })) => {
                        // Stored counter-clockwise: start/end follow the original's.
                        let (a, b) = if piece.forward { (s, e) } else { (e, s) };
                        self.doc.add_arc(center, a, b).map_err(doc_err)?
                    }
                    (Shape::Bezier { p }, _) => {
                        let c1 = self.doc.add_point(p[1]);
                        let c2 = self.doc.add_point(p[2]);
                        let curve = self.doc.add_bezier(s, c1, c2, e).map_err(doc_err)?;
                        // Smooth where it runs on from the piece before.
                        if let Some(&(prev, _, before)) = handles.last()
                            && prev + 1 == k
                            && ends[prev].0 == s
                        {
                            self.relate(Constraint::Smooth {
                                point: s,
                                a: before,
                                b: c1,
                            });
                        }
                        handles.push((k, c1, c2));
                        curve
                    }
                    _ => return Err(invalid("unexpected curve")),
                };
                self.doc.copy_look(orig, new);
                created.push(new);
            }
            // A line and an arc that run on smoothly stay tangent, so the arc keeps between
            // its lines when the distance changes.
            for k in 0..n {
                let next = (k + 1) % n;
                if (next == 0 && !closed) || ends[k].0 != starts[next] {
                    continue;
                }
                let (p, q) = (&pieces[k], &pieces[next]);
                let line_arc = match (p.shape, q.shape) {
                    (Shape::Line { a, b }, Shape::Arc { center, .. }) if !p.bridge => {
                        Some((created[k], created[next], b - a, ends[k].1 - center))
                    }
                    (Shape::Arc { center, .. }, Shape::Line { a, b }) if !q.bridge => {
                        Some((created[next], created[k], b - a, ends[k].1 - center))
                    }
                    _ => None,
                };
                if let Some((line, arc, along, radial)) = line_arc
                    && along
                        .normalize_or_zero()
                        .dot(radial.normalize_or_zero())
                        .abs()
                        < tolerance::ANGLE
                {
                    self.relate(Constraint::Tangent { a: line, b: arc });
                }
            }
            // A closed run of fitted curves (a whole ellipse's offset) is smooth where its
            // last piece meets its first.
            if let (Some(&(0, first, _)), Some(&(last, _, before))) =
                (handles.first(), handles.last())
                && n > 1
                && last == n - 1
                && ends[last].0 == starts[0]
            {
                self.relate(Constraint::Smooth {
                    point: starts[0],
                    a: before,
                    b: first,
                });
            }
            if distances.len() > 1 {
                let shown = distances
                    .iter()
                    .find(|(_, line)| *line == id)
                    .unwrap_or(&distances[0])
                    .0;
                for &(dim, _) in &distances {
                    if dim != shown {
                        self.doc.set_shown(
                            drift_core::AnnotationRef::Dimension(dim),
                            drift_core::Shown {
                                canvas: false,
                                sheets: false,
                            },
                        );
                    }
                }
            }
            Ok(())
        })();
        self.finish(result, "Offset")?;
        Ok(created)
    }

    /// A length rounded as the drawing shows lengths (its units' decimals or fraction).
    pub(crate) fn shown_length(&self, mm: f64) -> f64 {
        self.evaluate_text(
            &self.doc.units().format_length(mm),
            drift_core::Kind::Length,
        )
        .map_or(mm, |e| e.value)
    }
}
