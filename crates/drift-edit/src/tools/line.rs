//! Line: a polyline chain, with typed length/angle and X/Y axis locks (along the coordinate base
//! and square to it, with one set).

use super::*;

#[derive(Default)]
pub struct LineTool {
    pub(super) last: Option<Anchor>,
    pub(super) chain_start: Option<EntityId>,
    pub(super) typed: [Option<f64>; 2],
    /// Axis the current segment is locked to; cleared when the segment is placed.
    pub(super) lock: Option<DrawLock>,
    /// The coordinate base, which X and Y follow.
    base: Option<BaseAxes>,
    /// The chain touches geometry that was there before it.
    pub(super) joined: bool,
    /// Guides from the curves ending at the last point: square to a line, along the tangent of
    /// an arc, elliptical arc or Bézier (the relation and the guide's direction).
    pub(super) guides: Vec<(GuideKind, DVec2)>,
}

impl LineTool {
    /// Where the next point goes: typed length/angle from the last point, else the pointer.
    pub(super) fn target(&self, p: &Pointer) -> DVec2 {
        chain_target(self.last.map(|a| a.pos), self.typed, self.lock, p)
    }

    /// Place the next point at `anchor`. `length` adds a length dimension; `relation` an
    /// automatic horizontal/vertical relation.
    pub(super) fn place(
        &mut self,
        anchor: Anchor,
        relation: Option<GuideKind>,
        length: Option<f64>,
        ed: &mut Editor,
    ) {
        let Some(last) = self.last else {
            self.set_last(anchor, ed);
            self.chain_start = None;
            self.joined = anchor.on_geometry();
            return;
        };
        if anchor.pos == last.pos {
            return;
        }
        ed.doc.begin();
        let a = ed.resolve_anchor(&last);
        let b = ed.resolve_anchor(&anchor);
        let Ok(line) = ed.doc.add_line(a, b) else {
            ed.doc.rollback();
            ed.sync();
            return;
        };
        // A locked segment is drawn exactly along its axis either way; it is only kept there
        // by a relation when automatic relations are on.
        let relation = self.lock.map(|l| l.relation).or(relation);
        // (Ending on a point: its own, or one held to another layer's, #428.)
        let closes = self.chain_start == Some(b);
        let may_move = closes && !self.joined;
        auto_relation(ed, relation, line, anchor.existing.is_some(), may_move);
        if let Some(value) = length {
            ed.add_typed_dimension(0, Constraint::Distance { a, b, value });
        }
        if !ed.commit("Line") {
            return;
        }
        // Locks are per segment.
        self.lock = None;
        self.joined |= !closes && anchor.on_geometry();
        let start = *self.chain_start.get_or_insert(a);
        if b == start {
            // Closed the loop.
            self.last = None;
            self.chain_start = None;
            self.guides.clear();
        } else {
            let pos = ed.doc.point(b).unwrap_or(anchor.pos);
            self.set_last(Anchor::existing(pos, b).held(ed.prefs.auto_relations), ed);
        }
    }

    /// Draw on from `anchor`, with guides from the curves that end there.
    fn set_last(&mut self, anchor: Anchor, ed: &Editor) {
        self.last = Some(anchor);
        self.guides = anchor
            .existing
            .map(|point| super::tangent_arc::tangents_at(&ed.doc, point))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(curve, dir)| match ed.doc.get(curve)?.kind {
                EntityKind::Line { .. } => Some((GuideKind::Perpendicular(curve), dir.perp())),
                EntityKind::Arc { .. }
                | EntityKind::EllipseArc { .. }
                | EntityKind::Bezier { .. } => Some((GuideKind::Tangent(curve), dir)),
                _ => None,
            })
            .collect();
    }

    /// The pointer is on the chain's own start, and everything in the chain was drawn with it:
    /// a side a hair off level may straighten it.
    fn closes_own_loop(&self, p: &Pointer) -> bool {
        !self.joined && self.chain_start.is_some() && p.snapped_point() == self.chain_start
    }

    pub(super) fn finish(&mut self) {
        self.last = None;
        self.chain_start = None;
        self.lock = None;
        self.guides.clear();
    }

    /// Lock (or, pressed again, unlock) the segment in progress to an axis. False before the
    /// first point.
    pub(super) fn lock_axis(&mut self, axis: Axis) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        self.lock = DrawLock::toggle(self.lock, axis, self.base, last.pos);
        true
    }
}

impl Tool for LineTool {
    fn is_busy(&self) -> bool {
        self.last.is_some()
    }

    fn joins_points(&self) -> bool {
        true
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Line
    }

    fn hint(&self) -> String {
        match self.last {
            None => "Click the start point, or type X / Y".into(),
            Some(_) => match self.lock {
                Some(lock) => format!("{} · click the next point or type a length", lock.hint()),
                None if self.base.is_some() => format!(
                    "Click the next point or type a length (Tab: angle) · {} · Enter: finish",
                    local_axes::BASE_KEYS
                ),
                None => "Click the next point or type a length (Tab: angle) · X/Y: lock axis · Enter: finish"
                    .into(),
            },
        }
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        match input {
            Input::Click(p, _) | Input::DragEnd(p, _) => {
                let mut anchor = p.anchor();
                // The chain's own start closes the loop, with or without Auto merge (even
                // when another shape's point lies on it and won the snap).
                if let Some(start) = self.chain_start
                    && p.snapped_point().is_some()
                    && ed
                        .doc
                        .point(start)
                        .is_ok_and(|at| at.distance(p.pos()) <= p.tolerance)
                {
                    anchor.existing = Some(start);
                }
                self.place(anchor, p.auto_relation(), None, ed)
            }
            Input::DragStart(p, _) if self.last.is_none() => self.place(p.anchor(), None, None, ed),
            Input::DoubleClick(_) | Input::Finish => self.finish(),
            _ => {}
        }
    }

    fn cancel(&mut self, _ed: &mut Editor) -> bool {
        let had = self.last.is_some();
        self.finish();
        had
    }

    fn refine_pointer(&self, p: &mut Pointer) {
        if let Some(last) = self.last {
            let closes = self.closes_own_loop(p);
            if self.lock.is_none() && follow_guides(last.pos, &self.guides, closes, p) {
                return;
            }
            steer(last.pos, self.lock, closes, p);
            if self.lock.is_none() {
                follow_lines(last.pos, p);
            }
        }
    }

    fn guide_points(&self, ed: &Editor) -> [Option<DVec2>; 2] {
        let start = self.chain_start.and_then(|id| ed.doc.point(id).ok());
        [
            start.filter(|s| self.last.is_some_and(|l| l.pos != *s)),
            None,
        ]
    }

    fn snap_from(&self) -> Option<DVec2> {
        self.last.map(|last| last.pos)
    }

    fn fields(&self) -> &'static [&'static str] {
        if self.last.is_some() {
            &["Length", "Angle"]
        } else {
            XY
        }
    }

    fn set_typed(&mut self, values: [Option<f64>; 2]) {
        self.typed = values;
    }

    fn key(&mut self, key: ToolKey, _pointer: Option<&Pointer>, _ed: &mut Editor) -> bool {
        match key {
            ToolKey::X => self.lock_axis(Axis::X),
            ToolKey::Y => self.lock_axis(Axis::Y),
            _ => false,
        }
    }

    fn axis_lock(&self) -> Option<(DVec2, Axis)> {
        Some((self.last?.pos, self.lock?.axis))
    }

    fn axis_dirs(&self) -> [DVec2; 2] {
        DrawLock::dirs(self.lock, self.base)
    }

    fn set_base_axes(&mut self, base: Option<BaseAxes>) {
        self.base = base.map(|b| b.relating(!b.of_wall));
    }

    fn follows_base(&self) -> bool {
        DrawLock::follows(self.lock, self.base)
    }

    fn chain_end(&self) -> Option<EntityId> {
        self.last?.existing
    }

    fn continue_from(&mut self, point: EntityId, ed: &mut Editor) {
        if let Ok(pos) = ed.doc.point(point) {
            self.set_last(
                Anchor::existing(pos, point).held(ed.prefs.auto_relations),
                ed,
            );
            self.chain_start = None;
            self.joined = true;
        }
    }

    fn commit_typed(&mut self, p: &Pointer, ed: &mut Editor) {
        let target = self.target(p);
        let anchor = Anchor::at(target);
        if self.last.is_none() {
            self.place(anchor, None, None, ed);
        } else {
            if self.typed[1].is_some() {
                // A typed angle overrides the lock.
                self.lock = None;
            }
            let relation = match self.typed[1] {
                Some(degrees) => relation_for_angle(degrees),
                None => p.auto_relation(),
            };
            let length = self.typed[0].filter(|v| *v > 0.0);
            self.place(anchor, relation, length, ed);
        }
        self.typed = [None; 2];
    }
    fn preview(&self, pointer: Option<&Pointer>) -> Vec<SketchItem> {
        match (self.last, pointer) {
            (Some(last), Some(p)) => vec![
                preview(Shape::Line {
                    a: last.pos,
                    b: self.target(p),
                }),
                preview_vertex(last.pos),
            ],
            _ => Vec::new(),
        }
    }

    fn measurement(&self, p: &Pointer) -> Option<String> {
        let last = self.last?;
        let d = self.target(p) - last.pos;
        let angle = d.y.atan2(d.x).to_degrees();
        let lock = self
            .lock
            .map_or(String::new(), |l| format!("  [{:?} locked]", l.axis));
        Some(format!(
            "L {}  A {angle:.2}°{lock}",
            p.units.format_readout(d.length())
        ))
    }
}

/// Put the pointer on a perpendicular or tangent guide through `from` when it is near one.
/// An exact snap still decides where it goes, and gets the guide's relation if it is on the
/// guide, or near it when the segment `closes` a loop of its own (#204). Square to a horizontal or vertical line is left to the horizontal
/// / vertical guides, whose relations hold the same. True if a guide applied.
pub(super) fn follow_guides(
    from: DVec2,
    guides: &[(GuideKind, DVec2)],
    closes: bool,
    p: &mut Pointer,
) -> bool {
    if !p.directions {
        return false;
    }
    let snapped = p.exact_snap();
    if snapped.is_some_and(|s| !infers_direction(s.kind)) {
        return false;
    }
    let target = p.snap.map_or(p.raw, |s| s.at);
    let d = target - from;
    let tol = p.tolerance;
    let reach = relation_reach(p, closes);
    let mut best: Option<(f64, DVec2, GuideKind)> = None;
    for &(kind, dir) in guides {
        let along = d.dot(dir);
        // (Last frame's guide holds a little further.)
        let held = p
            .held
            .is_some_and(|h| h.kind == kind && h.from[0] == Some(from));
        let off = (d - dir * along).length() / if held { drift_geom::SNAP_HOLD } else { 1.0 };
        let level = dir.x.abs() <= 1e-12 || dir.y.abs() <= 1e-12;
        if along.abs() <= tol
            || off > reach
            || (level && matches!(kind, GuideKind::Perpendicular(_)))
        {
            continue;
        }
        if best.is_none_or(|(o, ..)| off < o) {
            best = Some((off, dir * along, kind));
        }
    }
    let Some((_, along, kind)) = best else {
        return false;
    };
    // As long as the snap says, else a source it comes level or plumb with.
    let source = match snapped {
        None => along
            .try_normalize()
            .and_then(|u| crate::guides::along_to_source(p, from, u, along.length())),
        Some(_) => None,
    };
    p.guide = Some(Guide {
        at: snapped.map_or(source.map_or(from + along, |(at, _)| at), |s| s.at),
        kind,
        from: [Some(from), source.map(|(_, q)| q)],
    });
    true
}

/// How far off a direction a segment may end and still get its relation. On an exact snap
/// only one that has the direction already: the relation would else move what it ends on to
/// meet it. A loop closed on itself was all just drawn, and may straighten.
fn relation_reach(p: &Pointer, closes: bool) -> f64 {
    if closes || p.exact_snap().is_none() {
        p.tolerance
    } else {
        drift_core::tolerance::same(p.pos().abs().max_element())
    }
}

/// Whether a segment ending on an exact snap of this kind takes the direction relation it
/// comes out with (horizontal, vertical, square or tangent). A perpendicular or tangent snap
/// carries its own relation.
fn infers_direction(kind: drift_geom::SnapKind) -> bool {
    !matches!(
        kind,
        drift_geom::SnapKind::Perpendicular | drift_geom::SnapKind::Tangent
    )
}

/// Steer the pointer for a segment from `from`: along a locked direction (X / Y), else in the
/// document's angle steps, else onto the horizontal or vertical when it is nearly there.
/// An exact snap still decides where an unlocked segment ends. `closes`: it ends the loop it
/// began, all of it just drawn.
pub(super) fn steer(from: DVec2, lock: Option<DrawLock>, closes: bool, p: &mut Pointer) {
    if let Some(lock) = lock {
        // Project onto the axis through `from`. A snap target off the axis still
        // sets how far along it goes (shown with a guide line from the target); it is only
        // reused if it lies on the axis.
        let u = lock.dir();
        // With no snap on geometry, a source it is level or plumb with sets it, and shows.
        let across = match p.exact_snap() {
            None => beside(u, from, p),
            Some(_) => None,
        };
        let target = across
            .map(|(at, _)| at)
            .or(p.snap.map(|s| s.at))
            .unwrap_or(p.raw);
        let at = from + u * (target - from).dot(u);
        // (On a slanted one, as far as arithmetic can tell.)
        let same = drift_core::tolerance::same(at.abs().max_element());
        let reference = p.snap.filter(|s| s.at.distance(at) > same);
        let at = match p.snap {
            Some(s) if reference.is_none() => s.at,
            _ => at,
        };
        if reference.is_some() {
            // Marked on the canvas with where the click lands (#200).
            p.overridden = reference.filter(|s| s.kind != drift_geom::SnapKind::Grid);
            p.snap = None;
        }
        let reference = across.map(|(_, q)| q).or(reference.map(|s| s.at));
        p.guide = Some(Guide {
            at,
            kind: lock.relation,
            from: [Some(from), reference],
        });
        return;
    }
    if let Some(snap) = p.exact_snap() {
        // The snap decides where the segment ends. One that comes out level or plumb on it
        // keeps its Horizontal / Vertical relation, as it would off the snap (#204).
        let d = snap.at - from;
        let tol = p.tolerance;
        let reach = relation_reach(p, closes);
        let kind = if d.y.abs() <= reach && d.x.abs() > tol {
            GuideKind::Horizontal
        } else if d.x.abs() <= reach && d.y.abs() > tol {
            GuideKind::Vertical
        } else {
            return;
        };
        if infers_direction(snap.kind) {
            p.guide = Some(Guide {
                at: snap.at,
                kind,
                from: [Some(from), None],
            });
        }
        return;
    }
    // Angle snapping: the segment turns in steps, and is as long as the pointer is far
    // along that direction. (An exact snap, above, still wins: the line goes to it.)
    if let Some(step) = p.angle_step.filter(|s| *s > 0.0) {
        let target = p.snap.map_or(p.raw, |grid| grid.at);
        let d = target - from;
        if d.length() <= p.tolerance {
            return;
        }
        let degrees = (d.y.atan2(d.x).to_degrees() / step).round() * step;
        let u = exact_rotor(degrees);
        // Where it comes level or plumb with a source, it stops there.
        let source = crate::guides::along_to_source(p, from, u, (p.raw - from).dot(u));
        p.guide = Some(Guide {
            at: source.map_or_else(|| from + u * d.dot(u).max(0.0), |(at, _)| at),
            kind: relation_for_angle(degrees).unwrap_or(GuideKind::Direction),
            from: [Some(from), source.map(|(_, q)| q)],
        });
        return;
    }
    // Level or plumb with where it starts, before any source: that says a relation, and one a
    // hair off level would take it away. (On the grid, a grid point that comes out so counts
    // too.)
    let target = p.snap.map_or(p.raw, |grid| grid.at);
    let tol = p.tolerance;
    let keeps = |kind: GuideKind, slot: usize| {
        let held = p
            .held
            .is_some_and(|h| h.kind == kind && h.from[0] == Some(from));
        let hold = if held { drift_geom::SNAP_HOLD } else { 1.0 };
        let off = (p.raw - from)[slot].abs() / hold;
        off <= tol || (target - from)[slot].abs() <= tol
    };
    let d = p.raw - from;
    let (kind, axis) = if d.x.abs() > tol && keeps(GuideKind::Horizontal, 1) {
        (GuideKind::Horizontal, Axis::X)
    } else if d.y.abs() > tol && keeps(GuideKind::Vertical, 0) {
        (GuideKind::Vertical, Axis::Y)
    } else {
        return;
    };
    // A source across it, else the grid, sets how long it is.
    let other = beside(axis.dir(), from, p);
    let end = other.map_or(target, |(at, _)| at);
    p.guide = Some(Guide {
        at: if axis == Axis::X {
            DVec2::new(end.x, from.y)
        } else {
            DVec2::new(from.x, end.y)
        },
        kind,
        from: [Some(from), other.map(|(_, q)| q)],
    });
}

/// Where a segment from `from` going along `u` stops for a guide near the pointer: the place, and
/// where the guide comes from.
fn beside(u: DVec2, from: DVec2, p: &Pointer) -> Option<(DVec2, DVec2)> {
    let along = (p.raw - from).dot(u);
    crate::guides::along_to_source(p, from, u * along.signum(), along.abs())
}

/// Put the pointer on a guide through `from` parallel or square to a line it rested on, when it
/// is near one and nothing says level or plumb. (An exact snap decides where it goes, and gets the
/// relation if it is on the guide.)
pub(super) fn follow_lines(from: DVec2, p: &mut Pointer) {
    let directed = p.guide.is_some_and(|g| {
        g.from[0] == Some(from) && !matches!(g.kind, GuideKind::Aligned | GuideKind::Direction)
    });
    let snapped = p.exact_snap();
    // (Where two guides meet is a better place than along another.)
    if directed || p.at_intersection() || snapped.is_some_and(|s| !infers_direction(s.kind)) {
        return;
    }
    let d = p.pos() - from;
    let d = if snapped.is_some() { d } else { p.raw - from };
    let reach = relation_reach(p, false);
    let mut best: Option<(f64, DVec2, GuideKind)> = None;
    for line in p.lines.into_iter().flatten() {
        let Some(u) = (line.b - line.a).try_normalize() else {
            continue;
        };
        // (Level and plumb have guides and relations of their own.)
        if u.x.abs() <= 1e-9 || u.y.abs() <= 1e-9 {
            continue;
        }
        // Along it, and square to it. From a place on the line itself, along it is the line
        // extended.
        let on_it = u.perp_dot(from - line.a).abs() <= p.tolerance * 1e-3;
        let parallel = (!on_it).then_some((u, GuideKind::Parallel as fn(EntityId) -> GuideKind));
        let square = (u.perp(), GuideKind::Perpendicular as fn(EntityId) -> _);
        for (u, relation) in parallel.into_iter().chain([square]) {
            let kind = line.entity.map_or(GuideKind::Direction, relation);
            let held = p
                .held
                .is_some_and(|h| h.kind == kind && h.from[0] == Some(from));
            let along = u * d.dot(u);
            let off = (d - along).length() / if held { drift_geom::SNAP_HOLD } else { 1.0 };
            if off <= reach && along.length() > p.tolerance && best.is_none_or(|(b, ..)| off < b) {
                best = Some((off, along, kind));
            }
        }
    }
    let Some((_, along, kind)) = best else {
        return;
    };
    let source = match snapped {
        None => crate::guides::along_to_source(p, from, along.normalize(), along.length()),
        Some(_) => None,
    };
    p.guide = Some(Guide {
        at: snapped.map_or(source.map_or(from + along, |(at, _)| at), |s| s.at),
        kind,
        from: [Some(from), source.map(|(_, q)| q)],
    });
}
