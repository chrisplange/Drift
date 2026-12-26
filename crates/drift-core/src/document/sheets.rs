//! Sheets and the views placed on them.

use super::*;

impl Document {
    pub fn sheets(&self) -> impl Iterator<Item = (SheetId, &Sheet)> {
        self.sheets.iter().map(|(id, s)| (*id, s))
    }

    pub fn sheet(&self, id: SheetId) -> Option<&Sheet> {
        self.sheets.get(&id)
    }

    /// Add a sheet. Its annotations (a copy of another sheet's, say) come with it under ids
    /// of their own, and every viewport gets an id of its own and keeps its number, so every
    /// id stays unique in the drawing; what
    /// is tied to a viewport the sheet doesn't have is left behind (see
    /// [`Sheet::settle_annotations`]).
    pub fn add_sheet(&mut self, mut sheet: Sheet) -> SheetId {
        let id = SheetId(self.next_drafting());
        self.settle_sheet(&mut sheet);
        // Every viewport of a new sheet is newly placed: each has an id and keeps its number.
        sheet.keep_view_numbers();
        let mut ports = BTreeMap::new();
        for p in &mut sheet.viewports {
            let new = PortId(self.next_drafting());
            if let Some(old) = p.id {
                ports.insert(old, new);
            }
            p.id = Some(new);
        }
        let annotations = std::mem::take(&mut sheet.annotations);
        let mut renamed = BTreeMap::new();
        for (was, mut a) in annotations {
            match &mut a {
                SheetAnnotation::Note { leaders, reads, .. } => {
                    for l in leaders {
                        l.port = l.port.map(|p| ports[&p]);
                    }
                    // (A placement on another sheet is the same one.)
                    if let Some(port) = reads.as_mut().and_then(|r| r.port.as_mut())
                        && let Some(new) = ports.get(port)
                    {
                        *port = *new;
                    }
                }
                SheetAnnotation::Dimension { port, .. }
                | SheetAnnotation::Symbol {
                    what: crate::PaperSymbol::ScaleBar { port, .. },
                    ..
                } => *port = ports[port],
                SheetAnnotation::Cloud(c) => c.port = c.port.map(|p| ports[&p]),
                SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Symbol { .. }
                | SheetAnnotation::Table(_) => {}
            }
            let aid = SheetAnnotationId(self.next_drafting());
            sheet.annotations.insert(aid, a);
            renamed.insert(was, aid);
        }
        // (They are drawn in the order they were.)
        for id in &mut sheet.order {
            if let Some(new) = renamed.get(id) {
                *id = *new;
            }
        }
        // (And what was locked or grouped is.)
        let now = |item: &crate::SheetItem| match item {
            crate::SheetItem::View(p) => ports.get(p).copied().map(crate::SheetItem::View),
            crate::SheetItem::Annotation(a) => {
                renamed.get(a).copied().map(crate::SheetItem::Annotation)
            }
        };
        sheet.locked = sheet.locked.iter().filter_map(now).collect();
        for g in &mut sheet.groups {
            *g = g.iter().filter_map(now).collect();
        }
        self.touch_key(Key::Sheet(id));
        self.sheets.insert(id, sheet);
        id
    }

    /// Whether a sheet annotation's tie to the model holds in this drawing: a dimension's
    /// geometry is all there and of the kind it measures (a radius of a line isn't); a
    /// leader's anchor has a place.
    fn tie_holds(&self, tie: crate::sheet_annotations::Tie) -> bool {
        use crate::sheet_annotations::Tie;
        match tie {
            Tie::Measure(c) => {
                c.is_dimension()
                    && c.entities().all(|e| self.get(e).is_some())
                    // (The value is irrelevant: the references are what is checked.)
                    && self.validate(&c.with_value(1.0)).is_ok()
            }
            Tie::Anchor(a) => {
                use crate::Anchor;
                // (Never on a block copy's geometry.)
                let own = match a {
                    Anchor::Free(_) => true,
                    Anchor::Point(e) | Anchor::Curve { curve: e, .. } => self.contains(*e),
                };
                own && self.anchor_pos(a).is_some()
            }
            Tie::Block(b) => self.blocks.contains_key(&b),
            Tie::Issue(i) => self.issue(i).is_some(),
        }
    }

    /// `sheet` as this drawing keeps it (see [`Sheet::settle_annotations`]): what is tied to
    /// a viewport it lacks, to geometry that isn't there, or to geometry of a kind it can't
    /// measure, goes or lets go, and its rows from the drawing's list of revisions hold what
    /// the list says. Returns whether anything changed.
    pub fn settle_sheet(&self, sheet: &mut Sheet) -> bool {
        let revisions = self.settle_revisions(sheet) | self.follow_master(sheet);
        self.settle_looks(sheet);
        for p in &mut sheet.viewports {
            p.framing = p.framing.filter(crate::Framing::holds);
        }
        let hosts = self.keep_on_hosts(sheet);
        // (A note that reads a view that's gone reads its leader's again.)
        let mut read = false;
        for a in sheet.annotations.values_mut() {
            if let SheetAnnotation::Table(t) = a {
                if !t.source.shows().contains(&t.shows) {
                    (t.shows, read) = (crate::Shows::Sheet, true);
                }
                let source = t.source;
                read |= t.legend.retain(|k| k.source() == source && k.is_in(self));
            }
            if let SheetAnnotation::Note {
                reads,
                style,
                text,
                keynote,
                ..
            } = a
            {
                style.settle(text);
                if keynote.is_some_and(|k| !self.keynotes.contains_key(&k)) {
                    (*keynote, read) = (None, true);
                }
                if reads.is_some_and(|r| !self.views.contains_key(&r.view)) {
                    (*reads, read) = (None, true);
                }
            }
        }
        sheet.settle_annotations(&|tie| self.tie_holds(tie)) || revisions || hosts || read
    }

    /// The leaders of `sheet` whose geometry is gone while the opening or wall it was part of
    /// is there (a door that became one of another type) point at that instead, and a tag
    /// left without what it reads goes. Returns whether anything changed.
    fn keep_on_hosts(&self, sheet: &mut Sheet) -> bool {
        use crate::TagHost;
        use crate::sheet_annotations::Tie;
        if !sheet
            .annotations
            .values()
            .any(|a| a.hosts().next().is_some())
        {
            return false;
        }
        let ports: BTreeSet<PortId> = sheet.viewports.iter().filter_map(|p| p.id).collect();
        let mut changed = false;
        sheet.annotations.retain(|_, a| {
            let SheetAnnotation::Note { leaders, .. } = a else {
                return true;
            };
            let had = leaders.iter().any(|l| l.host.is_some());
            let mut lost = false;
            leaders.retain_mut(|l| {
                let Some(host) = l.host else {
                    return true;
                };
                if !l.port.is_some_and(|p| ports.contains(&p)) {
                    lost = true;
                    return false;
                }
                if self.tie_holds(Tie::Anchor(&l.leader.to)) {
                    return true;
                }
                let to = match host {
                    // (The middle may not be made again yet: it is put there when the edit
                    // is committed.)
                    TagHost::Opening(o) => self.opening_middle(o).map(Anchor::Free).or_else(|| {
                        let wall = self.openings.get(&o)?.wall;
                        self.anchor_pos(&self.on_centreline(wall)?)
                            .map(Anchor::Free)
                    }),
                    TagHost::Wall(w) => self.on_centreline(w),
                    TagHost::Copy(_) | TagHost::Fill(_) | TagHost::Room(_) => None,
                };
                match to {
                    Some(to) => l.leader.to = to,
                    None => lost = true,
                }
                changed = true;
                to.is_some()
            });
            changed |= lost;
            !(had && lost && a.is_spent_tag())
        });
        changed
    }

    /// Where a leader's free spot `at` on `host` is now: the middle of an opening; where it
    /// was put on a block's copy, wherever that went; on a fill that moved from under it,
    /// the fill's seed, and on a room, its point. `goes_by` is what it goes by ([`crate::SheetLeader::spot`]), set the
    /// first time.
    fn spot_on(&self, host: crate::TagHost, at: DVec2, goes_by: &mut Option<DVec2>) -> DVec2 {
        use crate::TagHost;
        match host {
            TagHost::Opening(o) => {
                *goes_by = None;
                self.opening_middle(o).unwrap_or(at)
            }
            TagHost::Copy(i) => match self.instances.get(&i) {
                Some(i) => i.apply(*goes_by.get_or_insert_with(|| i.invert(at))),
                None => at,
            },
            TagHost::Fill(_) | TagHost::Room(_) => match match host {
                TagHost::Room(r) => self.rooms.get(&r).map(|r| r.at),
                TagHost::Fill(f) => self.fills.get(&f).map(|f| f.seed),
                _ => None,
            } {
                Some(seed) if *goes_by.get_or_insert(seed) != seed => {
                    *goes_by = Some(seed);
                    seed
                }
                _ => at,
            },
            TagHost::Wall(_) => at,
        }
    }

    /// A spot on wall `w`'s centreline: the middle of its first piece.
    fn on_centreline(&self, w: crate::WallId) -> Option<Anchor> {
        let path = self.paths.get(&self.walls.get(&w)?.centre)?;
        // (One of them may be on its way out.)
        let mut there = path
            .curves
            .iter()
            .filter_map(|c| Some((*c, self.shape(*c)?)));
        let (curve, shape) = there.next()?;
        let t = match shape {
            crate::Shape::Arc { start, sweep, .. } => start + sweep / 2.0,
            _ => 0.5,
        };
        Some(Anchor::Curve { curve, t })
    }

    /// The end of an edit: each leader through a view knows what it points at. One on an
    /// opening is put at its middle; one on something that has gone lets go of it (with its
    /// spot, for an opening's); and a tag left without what it reads goes.
    pub(super) fn settle_tags(&mut self) {
        let touched = |id: &SheetId| {
            let journal = self.journal.as_ref();
            journal.is_some_and(|j| j.contains_key(&Key::Sheet(*id)))
        };
        let on = |l: &crate::SheetLeader| l.port.is_some() && l.leader.to.entity().is_some();
        let leaders = |s: &Sheet, f: &dyn Fn(&crate::SheetLeader) -> bool| {
            let mut notes = s.annotations.values();
            notes.any(
                |a| matches!(a, SheetAnnotation::Note { leaders, .. } if leaders.iter().any(f)),
            )
        };
        let ids: Vec<SheetId> = self
            .sheets
            .iter()
            .filter(|(id, s)| leaders(s, &|l| l.host.is_some()) || touched(id) && leaders(s, &on))
            .map(|(id, _)| *id)
            .collect();
        if ids.is_empty() {
            return;
        }
        let owners = self.wall_owners();
        for id in ids {
            let mut sheet = self.sheets[&id].clone();
            self.settle_hosts(&mut sheet, &owners);
            // (It settles and tidies the sheet, and writes it only if something changed.)
            self.set_sheet(id, sheet);
        }
    }

    /// `sheet`'s leaders as [`settle_tags`](Self::settle_tags) leaves them, `owners` being
    /// the drawing's.
    fn settle_hosts(&self, sheet: &mut Sheet, owners: &crate::Owners) {
        use crate::TagHost;
        sheet.annotations.retain(|_, a| {
            let SheetAnnotation::Note { leaders, .. } = a else {
                return true;
            };
            let had = leaders.iter().any(|l| l.host.is_some());
            leaders.retain_mut(|l| {
                if l.port.is_none() {
                    (l.host, l.spot) = (None, None);
                    return true;
                }
                // (Geometry that belongs to nothing yet, as a piece of a wall just cut does
                // until the walls are made again, leaves it as it was.)
                let of = l.leader.to.entity();
                if let Some(of) = of.and_then(|e| crate::tags::host_in(owners, e)) {
                    l.host = Some(of);
                }
                let Some(host) = l.host else {
                    return true;
                };
                let free = matches!(l.leader.to, Anchor::Free(_));
                if !self.host_exists(host) {
                    (l.host, l.spot) = (None, None);
                    return !(free && matches!(host, TagHost::Opening(_)));
                }
                let Anchor::Free(at) = &mut l.leader.to else {
                    l.spot = None;
                    return true;
                };
                let now = self.spot_on(host, *at, &mut l.spot);
                if now.distance(*at) > crate::tolerance::same(now.abs().max_element()) {
                    *at = now;
                }
                true
            });
            !(had && a.is_spent_tag())
        });
    }

    /// A sheet from a file, its leaders' hosts checked against the drawing: `moved` are the
    /// leaders (by note and place) a build that doesn't know hosts pointed elsewhere, which
    /// let go of theirs. One on geometry has what that belongs to. Returns how many notes
    /// went with what they read from, or let go of it.
    pub fn settle_read_hosts(
        &self,
        sheet: &mut Sheet,
        moved: &[(SheetAnnotationId, usize)],
    ) -> usize {
        if !sheet
            .annotations
            .values()
            .any(|a| a.hosts().next().is_some())
        {
            return 0;
        }
        let owners = self.wall_owners();
        for (id, a) in &mut sheet.annotations {
            let SheetAnnotation::Note { leaders, .. } = a else {
                continue;
            };
            for (k, l) in leaders.iter_mut().enumerate() {
                if moved.contains(&(*id, k)) {
                    (l.host, l.spot) = (None, None);
                } else if let Some(e) = l.leader.to.entity().filter(|_| l.host.is_some())
                    && self.contains(e)
                {
                    l.host = crate::tags::host_in(&owners, e);
                }
            }
        }
        // (Only those with a host: an older drawing's notes read as they are.)
        let mut hosted = sheet.clone();
        hosted.annotations.retain(|_, a| a.hosts().next().is_some());
        let had: Vec<SheetAnnotationId> = hosted.annotations.keys().copied().collect();
        self.settle_hosts(&mut hosted, &owners);
        let mut gone = 0;
        for id in had {
            let was = sheet.annotations.remove(&id);
            let now = hosted.annotations.remove(&id);
            let count = |a: &Option<SheetAnnotation>| a.as_ref().map(|a| a.hosts().count());
            gone += usize::from(count(&was) != count(&now));
            sheet.annotations.extend(now.map(|a| (id, a)));
        }
        gone
    }

    /// Insert a sheet with a known id (loading a file). An annotation of it tied to a
    /// viewport it doesn't have, or to geometry that isn't there, is dropped or loses that
    /// leader (see [`Sheet::settle_annotations`]; a reader that wants to say so settles the
    /// sheet itself first).
    pub fn insert_sheet(&mut self, id: SheetId, mut sheet: Sheet) {
        self.settle_sheet(&mut sheet);
        let top = sheet
            .annotations
            .keys()
            .map(|a| a.0)
            .chain(sheet.viewports.iter().filter_map(|p| p.id.map(|p| p.0)))
            .chain([id.0])
            .max()
            .unwrap_or(id.0);
        self.next_drafting_id = self.next_drafting_id.max(top.saturating_add(1));
        self.touch_key(Key::Sheet(id));
        self.sheets.insert(id, sheet);
    }

    /// Replace a sheet. Its annotations are kept consistent with its viewports: taking a view
    /// off the sheet takes the dimensions through it along, and the leaders through it off
    /// their notes, in the same step (see [`Sheet::settle_annotations`]).
    ///
    /// Its views keep their numbers: when one is placed, taken off or put in another place
    /// in the order, each view that was there keeps the number it had and gets an id if it
    /// had none, and a new one takes the lowest free number (see [`Self::place_viewports`]).
    pub fn set_sheet(&mut self, id: SheetId, mut sheet: Sheet) {
        self.settle_sheet(&mut sheet);
        let Some(was) = self.sheets.get(&id) else {
            return;
        };
        if *was == sheet {
            return;
        }
        let was = was.clone();
        self.place_viewports(&was, &mut sheet);
        if was != sheet {
            self.touch_key(Key::Sheet(id));
            self.sheets.insert(id, sheet);
        }
    }

    /// `sheet`'s viewports as they are kept when it takes the place of `was`. Each is found
    /// among the ones that were there (see [`Self::viewports_from`]). One found without an
    /// id or a number (a copy of the sheet taken before it got them) has them back. And when
    /// the viewports aren't the same ones in the same order, or any of them keeps a number,
    /// every one that was there keeps the number it had, a new one takes the lowest free
    /// number, and each gets an id.
    fn place_viewports(&mut self, was: &Sheet, sheet: &mut Sheet) {
        let from = Self::viewports_from(was, sheet);
        let same = from.len() == was.viewports.len()
            && from.iter().enumerate().all(|(j, k)| *k == Some(j));
        let numbers = was.view_numbers();
        let mut taken: BTreeSet<String> = sheet
            .viewports
            .iter()
            .filter_map(|p| p.number.clone())
            .collect();
        for (p, k) in sheet.viewports.iter_mut().zip(&from) {
            let Some((k, old)) = k.and_then(|k| Some((k, was.viewports.get(k)?))) else {
                continue;
            };
            if p.id.is_none() {
                p.id = old.id;
            }
            if p.number.is_none() {
                let kept = match same {
                    true => old.number.clone(),
                    false => numbers.get(k).cloned(),
                };
                p.number = kept.filter(|n| taken.insert(n.clone()));
            }
        }
        // (A sheet from an older file whose views are as they were, none with a number
        // kept, writes what it wrote.)
        if same && sheet.viewports.iter().all(|p| p.number.is_none()) {
            return;
        }
        for p in &mut sheet.viewports {
            if p.number.is_none() {
                // (Among the numbers as they stand: the ones kept, and none by place, since
                // every view before this one keeps its own by now.)
                let number = (1_u32..)
                    .map(|i| i.to_string())
                    .find(|i| !taken.contains(i))
                    .unwrap_or_default();
                taken.insert(number.clone());
                p.number = Some(number);
            }
            if p.id.is_none() {
                p.id = Some(PortId(self.next_drafting()));
            }
        }
    }

    /// For each viewport of `sheet`, which of `was`'s it is, if any: the one with its id;
    /// else, for one without an id, one just like it (showing the same view at the same
    /// spot on the paper, titled and outlined the same: so of a view shown twice, the one
    /// taken off is the one that goes); else one showing the same view. Each time the one
    /// at the same place in the order comes first, then the first one left.
    fn viewports_from(was: &Sheet, sheet: &Sheet) -> Vec<Option<usize>> {
        let mut from: Vec<Option<usize>> = vec![None; sheet.viewports.len()];
        let mut used: BTreeSet<usize> = BTreeSet::new();
        for (f, p) in from.iter_mut().zip(&sheet.viewports) {
            if let Some((k, _)) = p.id.and_then(|id| was.port(id)) {
                *f = Some(k);
                used.insert(k);
            }
        }
        let ids: BTreeSet<PortId> = sheet.viewports.iter().filter_map(|p| p.id).collect();
        for like in [true, false] {
            for here in [true, false] {
                for (j, (f, p)) in from.iter_mut().zip(&sheet.viewports).enumerate() {
                    if p.id.is_some() || f.is_some() {
                        continue;
                    }
                    let fits = |k: &usize| {
                        was.viewports.get(*k).is_some_and(|old| {
                            !used.contains(k)
                                // (One that was there under an id the sheet still has is
                                // that one, found above.)
                                && old.id.is_none_or(|id| !ids.contains(&id))
                                && old.view == p.view
                                && (!like
                                    || old.at == p.at
                                        && old.title == p.title
                                        && old.border == p.border
                                        && old.framing == p.framing
                                        && (old.colours, old.halftone, old.clear, old.turn)
                                            == (p.colours, p.halftone, p.clear, p.turn))
                        })
                    };
                    let k = match here {
                        true => Some(j).filter(fits),
                        false => (0..was.viewports.len()).find(fits),
                    };
                    if let Some(k) = k {
                        *f = Some(k);
                        used.insert(k);
                    }
                }
            }
        }
        from
    }

    // ----- Sheet annotations (#432) ----------------------------------------------------------

    /// An annotation of sheet `sheet`.
    pub fn sheet_annotation(
        &self,
        sheet: SheetId,
        id: SheetAnnotationId,
    ) -> Option<&SheetAnnotation> {
        self.sheets.get(&sheet)?.annotations.get(&id)
    }

    /// The id sheet `sheet`'s viewport `index` is named by, giving it one if it has none yet.
    pub fn tie_viewport(&mut self, sheet: SheetId, index: usize) -> Option<PortId> {
        let port = self.sheets.get(&sheet)?.viewports.get(index)?;
        if let Some(id) = port.id {
            return Some(id);
        }
        let id = PortId(self.next_drafting());
        let mut s = self.sheets[&sheet].clone();
        s.viewports[index].id = Some(id);
        self.set_sheet(sheet, s);
        Some(id)
    }

    /// Whether `a` can be kept on `sheet`: it is well formed, its viewports are the sheet's,
    /// and its geometry exists and is of the right kind for what it measures.
    fn validate_sheet_annotation(
        &self,
        sheet: &Sheet,
        a: &SheetAnnotation,
    ) -> Result<(), DocumentError> {
        if !a.is_valid() {
            return Err(DocumentError::InvalidValue);
        }
        if a.ports().into_iter().any(|p| sheet.port(p).is_none()) {
            return Err(DocumentError::Degenerate(
                "sheet annotation: its view is not on the sheet",
            ));
        }
        // (Only a dimension may be on a block copy's geometry.)
        let dimension = matches!(a, SheetAnnotation::Dimension { .. });
        for e in a.entities() {
            if !(self.entities.contains_key(&e) || dimension && self.get(e).is_some()) {
                return Err(DocumentError::Missing(e));
            }
        }
        if let Some(block) = a.block().filter(|b| !self.blocks.contains_key(b)) {
            return Err(DocumentError::BadName(format!(
                "block {block} does not exist"
            )));
        }
        if let SheetAnnotation::Cloud(c) = a
            && let Some(issue) = c.issue.filter(|i| self.issue(*i).is_none())
        {
            return Err(DocumentError::BadName(format!(
                "revision {issue} does not exist"
            )));
        }
        if let SheetAnnotation::Dimension { measure, .. } = a {
            // The value is irrelevant: validate the references only.
            self.validate(&measure.with_value(1.0))?;
        }
        Ok(())
    }

    /// `a` as it is kept: a dimension's unused value is always 1, a closed line has no
    /// heads, and a region's hatch is at its size on paper, so equal ones compare equal.
    fn kept(mut a: SheetAnnotation) -> SheetAnnotation {
        match &mut a {
            SheetAnnotation::Dimension { measure, .. } if measure.is_dimension() => {
                *measure = measure.with_value(1.0);
            }
            SheetAnnotation::Line { shape, ends, .. } if !shape.is_open() => {
                *ends = [crate::LeaderEnd::None; 2];
            }
            // (Paper is full size: a pattern has one size there.)
            SheetAnnotation::Region { fill, .. } => {
                if let crate::FillKind::Hatch(h) = &mut fill.kind {
                    h.model = false;
                }
            }
            SheetAnnotation::Note { style, text, .. } => style.settle(text),
            _ => {}
        }
        a
    }

    /// How many symbols made of block `block` are on the sheets.
    pub fn block_symbols(&self, block: BlockId) -> usize {
        self.sheets
            .values()
            .flat_map(|s| s.annotations.values())
            .filter(|a| a.block() == Some(block))
            .count()
    }

    /// Put an annotation on a sheet.
    pub fn add_sheet_annotation(
        &mut self,
        sheet: SheetId,
        a: SheetAnnotation,
    ) -> Result<SheetAnnotationId, DocumentError> {
        let Some(mut s) = self.sheets.get(&sheet).cloned() else {
            return Err(DocumentError::Degenerate("sheet annotation: no such sheet"));
        };
        self.validate_sheet_annotation(&s, &a)?;
        self.mark_for(None, &a);
        let id = SheetAnnotationId(self.next_drafting());
        s.annotations.insert(id, Self::kept(a));
        // (Arranged already: it is given its place among them now, so taking another away
        // later moves nothing.)
        if !s.order.is_empty() {
            s.order = s.drawing_order();
        }
        self.set_sheet(sheet, s);
        Ok(id)
    }

    /// Replace an annotation of a sheet (nothing happens if it isn't there).
    pub fn set_sheet_annotation(
        &mut self,
        sheet: SheetId,
        id: SheetAnnotationId,
        a: SheetAnnotation,
    ) -> Result<(), DocumentError> {
        let Some(mut s) = self
            .sheets
            .get(&sheet)
            .filter(|s| s.annotations.contains_key(&id))
            .cloned()
        else {
            return Ok(());
        };
        self.validate_sheet_annotation(&s, &a)?;
        self.mark_for(s.annotations.get(&id), &a);
        s.annotations.insert(id, Self::kept(a));
        self.set_sheet(sheet, s);
        Ok(())
    }

    /// Give openings without a mark one if `now`, taking the place of `was`, lists them.
    fn mark_for(&mut self, was: Option<&SheetAnnotation>, now: &SheetAnnotation) {
        let lists = |a: &SheetAnnotation| matches!(a, SheetAnnotation::Table(t) if t.source == crate::TableSource::Openings);
        if lists(now) && !was.is_some_and(lists) || self.reads_a_mark(now) {
            self.mark_openings();
        }
    }

    /// Whether `a` is a note with an opening's mark in it, pointing at one.
    fn reads_a_mark(&self, a: &SheetAnnotation) -> bool {
        let SheetAnnotation::Note { text, leaders, .. } = a else {
            return false;
        };
        if self.unmarked_openings() == 0
            || !crate::title_template::tokens(text).any(|t| t == "mark")
        {
            return false;
        }
        let owners = self.wall_owners();
        leaders.iter().any(|l| {
            let of = l.leader.to.entity();
            let of = of.and_then(|e| crate::tags::host_in(&owners, e));
            matches!(of.or(l.host), Some(crate::TagHost::Opening(_)))
        })
    }

    pub fn remove_sheet_annotation(&mut self, sheet: SheetId, id: SheetAnnotationId) {
        if let Some(mut s) = self
            .sheets
            .get(&sheet)
            .filter(|s| s.annotations.contains_key(&id))
            .cloned()
        {
            s.annotations.remove(&id);
            self.set_sheet(sheet, s);
        }
    }

    /// The view seen through `sheet`'s viewport `port`, as placed (`None` if the sheet has no
    /// such viewport, or its view is missing).
    pub fn port_view(&self, sheet: &Sheet, port: PortId) -> Option<PlacedView> {
        let (i, p) = sheet.port(port)?;
        let placed = PlacedView::new(p.view, self.views.get(&p.view)?, p);
        Some(PlacedView {
            number: sheet.view_number(i)?,
            ..placed
        })
    }

    /// A revision cloud's corners on the paper (mm), through its viewport if it is tied to
    /// one. `None` while that isn't there, or with a corner further out than any paper: it
    /// isn't drawn.
    pub fn cloud_ring(&self, sheet: &Sheet, c: &crate::RevisionCloud) -> Option<Vec<DVec2>> {
        let ring = match c.port {
            None => c.ring.clone(),
            Some(port) => {
                let view = self.port_view(sheet, port)?;
                c.ring.iter().map(|p| view.to_paper(*p)).collect()
            }
        };
        let near = |p: &DVec2| {
            p.is_finite() && p.abs().max_element() <= crate::sheet_annotations::PAPER_REACH
        };
        ring.iter().all(near).then_some(ring)
    }

    /// Where a sheet note's leader points on the paper now (mm): its paper point, or its
    /// model point seen through its viewport.
    pub fn sheet_leader_tip(&self, sheet: &Sheet, l: &crate::SheetLeader) -> Option<DVec2> {
        match l.port {
            None => match l.leader.to {
                Anchor::Free(p) => Some(p),
                _ => None,
            },
            Some(port) => {
                let view = self.port_view(sheet, port)?;
                // (On an opening or a block's copy, as it is now: it may be sliding.)
                let at = match (l.host, l.leader.to) {
                    (Some(host), Anchor::Free(at)) => self.spot_on(host, at, &mut { l.spot }),
                    _ => self.anchor_pos(&l.leader.to)?,
                };
                Some(view.to_paper(at))
            }
        }
    }

    /// Sheets' annotations follow the model: after geometry is deleted, or a curve becomes
    /// one of another kind, what was tied to it and no longer fits goes (a dimension) or lets
    /// go of it (a note's leader), in the same step.
    pub(super) fn settle_sheets(&mut self) {
        // (Only the sheets with something that no longer holds are copied and written.)
        let ids: Vec<SheetId> = self
            .sheets
            .iter()
            .filter(|(_, s)| {
                s.annotations
                    .values()
                    .any(|a| !a.holds(&|_| true, &|tie| self.tie_holds(tie)))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let sheet = self.sheets[&id].clone();
            // (`set_sheet` settles it.)
            self.set_sheet(id, sheet);
        }
    }

    /// Sheets' annotations tied to point `from` are tied to `into` instead (two points
    /// merged); a dimension left measuring a point against itself goes.
    pub(super) fn retie_sheets(&mut self, from: EntityId, into: EntityId) {
        let ids: Vec<SheetId> = self
            .sheets
            .iter()
            .filter(|(_, s)| s.annotations.values().any(|a| a.entities().contains(&from)))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let mut sheet = self.sheets[&id].clone();
            sheet.annotations.retain(|_, a| {
                a.replace_entity(from, into);
                !matches!(a, SheetAnnotation::Dimension { measure, .. } if measure.is_degenerate())
            });
            sheet.tidy_order();
            sheet.tidy_items();
            self.touch_key(Key::Sheet(id));
            self.sheets.insert(id, sheet);
        }
    }

    /// Whether `item` of `sheet` stays where it is and on the sheet: locked there, a cloud of
    /// a revision that has been issued, or grouped with one of those (but for a cloud through
    /// a view of the group, which goes where the view does).
    pub fn stays_on_sheet(&self, sheet: &Sheet, item: crate::SheetItem) -> bool {
        use crate::SheetItem;
        let issued = |i: &SheetItem| {
            let SheetItem::Annotation(a) = i else {
                return false;
            };
            let a = sheet.annotations.get(a);
            a.is_some_and(|a| self.cloud_locked(a).is_some())
        };
        let follows = |i: &SheetItem, group: &BTreeSet<SheetItem>| match i {
            SheetItem::Annotation(a) => match sheet.annotations.get(a) {
                Some(SheetAnnotation::Cloud(c)) => {
                    c.port.is_some_and(|p| group.contains(&SheetItem::View(p)))
                }
                _ => false,
            },
            SheetItem::View(_) => false,
        };
        sheet.is_locked(item)
            || issued(&item)
            || sheet
                .group_of(item)
                .is_some_and(|g| g.iter().any(|i| issued(i) && !follows(i, g)))
    }

    pub fn remove_sheet(&mut self, id: SheetId) {
        if self.sheets.contains_key(&id) {
            self.touch_key(Key::Sheet(id));
            self.sheets.remove(&id);
        }
    }

    /// Move a sheet to position `to` among the sheets, the others closing up. Sheets are in
    /// the order of their ids, so the sheets move between ids rather than the ids moving:
    /// the result says where each sheet went (its old id → its new one).
    ///
    /// A group's sheets stay together: between two of a group it joins it, and at the edge
    /// of groups that aren't its own it joins the one before.
    pub fn move_sheet(&mut self, id: SheetId, to: usize) -> BTreeMap<SheetId, SheetId> {
        let Some(own) = self.sheets.get(&id).map(|s| s.set_group.clone()) else {
            return BTreeMap::new();
        };
        let others: Vec<&Sheet> = self
            .sheets
            .iter()
            .filter(|(s, _)| **s != id)
            .map(|(_, s)| s)
            .collect();
        let to = to.min(others.len());
        let group = |k: Option<usize>| k.and_then(|k| others.get(k)).map(|s| &s.set_group);
        let (prev, next) = (group(to.checked_sub(1)), group(Some(to)));
        let alone = !others.iter().any(|s| s.set_group == own);
        let beside = prev == Some(&own) || next == Some(&own);
        let joins = match (prev, next) {
            (Some(a), Some(b)) if a == b => a.clone(),
            _ if beside || alone => own,
            (Some(a), _) => a.clone(),
            (None, Some(b)) => b.clone(),
            (None, None) => own,
        };
        self.place_sheet(id, to, &joins)
    }

    /// Put a sheet at position `to` among the sheets, in `group` (empty: none). Returns where
    /// each sheet went, as [`Self::move_sheet`] does.
    pub fn place_sheet(
        &mut self,
        id: SheetId,
        to: usize,
        group: &str,
    ) -> BTreeMap<SheetId, SheetId> {
        let mut order: Vec<SheetId> = self.sheets.keys().copied().collect();
        let Some(from) = order.iter().position(|s| *s == id) else {
            return BTreeMap::new();
        };
        let moved = order.remove(from);
        order.insert(to.min(order.len()), moved);
        self.arrange_sheets(&order, &[id], group)
    }

    /// Put sheets `ids` in `group` (empty: none), where that is among the sheets; after the
    /// ones in it, if it is new here, where the first of them is. Returns where each sheet
    /// went.
    pub fn group_sheets(&mut self, ids: &[SheetId], group: &str) -> BTreeMap<SheetId, SheetId> {
        let there: Vec<SheetId> = self.sheets.keys().copied().collect();
        let theirs = |s: &SheetId| ids.contains(s) && self.sheets[s].set_group != group;
        let last = there
            .iter()
            .rposition(|s| self.sheets[s].set_group == group);
        let mut order: Vec<SheetId> = Vec::with_capacity(there.len());
        for (k, s) in there.iter().enumerate() {
            if last.is_none() || !theirs(s) {
                order.push(*s);
            }
            if last == Some(k) {
                order.extend(there.iter().filter(|s| theirs(s)));
            }
        }
        self.arrange_sheets(&order, ids, group)
    }

    /// Move group `group` (empty: the sheets in none) past the group before or after it.
    /// Returns where each sheet went.
    pub fn move_sheet_group(&mut self, group: &str, later: bool) -> BTreeMap<SheetId, SheetId> {
        let mut groups: Vec<(String, Vec<SheetId>)> = Vec::new();
        for (id, s) in self.sheets.iter() {
            match groups.iter_mut().find(|(g, _)| *g == s.set_group) {
                Some((_, sheets)) => sheets.push(*id),
                None => groups.push((s.set_group.clone(), vec![*id])),
            }
        }
        let from = groups.iter().position(|(g, _)| g == group);
        let to = from.and_then(|k| if later { Some(k + 1) } else { k.checked_sub(1) });
        let (Some(from), Some(to)) = (from, to.filter(|k| *k < groups.len())) else {
            return BTreeMap::new();
        };
        groups.swap(from, to);
        let order: Vec<SheetId> = groups.into_iter().flat_map(|(_, sheets)| sheets).collect();
        self.arrange_sheets(&order, &[], "")
    }

    /// The sheets whose number another sheet has too (in any case, and the spaces round it
    /// apart; a sheet without one is never among them).
    pub fn sheets_numbered_alike(&self) -> BTreeSet<SheetId> {
        let mut by: BTreeMap<String, Vec<SheetId>> = BTreeMap::new();
        for (id, s) in self.sheets.iter() {
            let number = s.fields.number.trim().to_lowercase();
            if !number.is_empty() {
                by.entry(number).or_default().push(*id);
            }
        }
        by.into_values()
            .filter(|ids| ids.len() > 1)
            .flatten()
            .collect()
    }

    /// The groups sheets are in, in order, each once.
    pub fn sheet_groups(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in self.sheets.values() {
            if !s.set_group.is_empty() && !out.contains(&s.set_group) {
                out.push(s.set_group.clone());
            }
        }
        out
    }

    /// Put the sheets in `order` (each of them, once), `ids` of them in `group`, and each
    /// group's together, where its first is.
    fn arrange_sheets(
        &mut self,
        order: &[SheetId],
        ids: &[SheetId],
        group: &str,
    ) -> BTreeMap<SheetId, SheetId> {
        let before = self.sheets.clone();
        let of = |s: &SheetId| match ids.contains(s) {
            true => group,
            false => before[s].set_group.as_str(),
        };
        let mut groups: Vec<(&str, Vec<SheetId>)> = Vec::new();
        for s in order {
            match groups.iter_mut().find(|(g, _)| *g == of(s)) {
                Some((_, sheets)) => sheets.push(*s),
                None => groups.push((of(s), vec![*s])),
            }
        }
        let mut went = BTreeMap::new();
        let olds = groups.into_iter().flat_map(|(_, sheets)| sheets);
        for (old, new) in olds.zip(before.keys()) {
            went.insert(old, *new);
            let mut sheet = before[&old].clone();
            if ids.contains(&old) {
                sheet.set_group = group.trim().to_owned();
            }
            // (Written as it is, not as a change of the sheet that was here: a viewport of an
            // older Drift, with no id, would be taken for that one's and given its id.)
            if self.sheets.get(new) != Some(&sheet) {
                self.touch_key(Key::Sheet(*new));
                self.sheets.insert(*new, sheet);
            }
        }
        went
    }

    pub fn views(&self) -> impl Iterator<Item = (ViewId, &View)> {
        self.views.iter().map(|(id, v)| (*id, v))
    }

    pub fn view(&self, id: ViewId) -> Option<&View> {
        self.views.get(&id)
    }

    pub fn add_view(&mut self, view: View) -> ViewId {
        let view = self.stamped(view.settled());
        if view.opening_marks && view.template.is_some() {
            self.mark_openings();
        }
        let id = ViewId(self.next_drafting());
        self.touch_key(Key::View(id));
        self.views.insert(id, view);
        id
    }

    /// Insert a view with a known id (loading a file).
    pub fn insert_view(&mut self, id: ViewId, view: View) {
        self.next_drafting_id = self.next_drafting_id.max(id.0 + 1);
        self.touch_key(Key::View(id));
        self.views.insert(id, view.settled());
    }

    ///
    /// A change of scale that leaves the Dimensions and Notes switches as they were, while
    /// they are still as a new view's are ([`View::has_default_switches`]), sets them as a
    /// new view's at the new scale: on at the annotation scale, off at any other (#426).
    /// Switches set by hand stay. What the template it follows sets is the template's.
    pub fn set_view(&mut self, id: ViewId, view: View) {
        let mut view = view.settled();
        if let Some(was) = self.views.get(&id) {
            let annotation = self.draft_style().scale;
            if !crate::sheets::same_scale(was.scale, view.scale)
                && self.switches_follow_scale(was, annotation)
                && (view.dimensions, view.notes) == (was.dimensions, was.notes)
            {
                view = view.annotated_for(annotation);
            }
        }
        view = self.stamped(view);
        // (Marks shown for the first time: what has none gets one.)
        if view.opening_marks && self.views.get(&id).is_some_and(|v| !v.opening_marks) {
            self.mark_openings();
        }
        if self.views.get(&id).is_some_and(|v| *v != view) {
            self.touch_key(Key::View(id));
            self.views.insert(id, view);
        }
    }

    /// Delete a view, take it off every sheet it is on, and unlink the marks that point at it.
    pub fn remove_view(&mut self, id: ViewId) {
        if !self.views.contains_key(&id) {
            return;
        }
        self.touch_key(Key::View(id));
        self.views.remove(&id);
        let showing: Vec<SheetId> = self.sheets_showing(id);
        for s in showing {
            let mut sheet = self.sheets[&s].clone();
            sheet.viewports.retain(|p| p.view != id);
            self.set_sheet(s, sheet);
        }
        let reading: Vec<SheetId> = self
            .sheets
            .iter()
            .filter(|(_, s)| notes_read(s).any(|r| r.view == id))
            .map(|(s, _)| *s)
            .collect();
        for s in reading {
            // (Settled, its notes let go of it.)
            self.set_sheet(s, self.sheets[&s].clone());
        }
        // Its details stay, without their callouts.
        let details: Vec<ViewId> = self.details_of(id).map(|(d, _)| d).collect();
        for d in details {
            self.touch_key(Key::View(d));
            if let Some(detail) = self.views.get_mut(&d).and_then(|v| v.detail.as_mut()) {
                detail.parent = None;
            }
        }
        for mark in self.marks_of_view(id) {
            self.touch_key(Key::Annotation(mark));
            if let Some(a) = self.annotations.get_mut(&mark) {
                a.unlink(&|v| v == id);
            }
        }
        // What was drawn in it alone stays off sheets, rather than showing in every view.
        let only: Vec<crate::AnnotationRef> = self
            .only_in
            .iter()
            .filter(|(_, v)| v.contains(&id))
            .map(|(r, _)| *r)
            .collect();
        for r in only {
            let mut views = self.only_in[&r].clone();
            views.remove(&id);
            if views.is_empty() {
                let mut shown = self.shown(r);
                shown.sheets = false;
                self.set_shown(r, shown);
            }
            self.touch_key(Key::OnlyIn(r));
            if views.is_empty() {
                self.only_in.remove(&r);
            } else {
                self.only_in.insert(r, views);
            }
        }
    }

    /// The detail views called out from a view.
    pub fn details_of(&self, id: ViewId) -> impl Iterator<Item = (ViewId, &View)> {
        self.views()
            .filter(move |(_, v)| v.detail.as_ref().is_some_and(|d| d.parent == Some(id)))
    }

    /// The outlines drawn on `placed`, a view on `sheet`: those of its details that are on a
    /// sheet, whose outline meets its crop there, and that are drawn at its scale.
    pub fn detail_callouts(&self, sheet: &Sheet, placed: &PlacedView) -> Vec<crate::DetailCallout> {
        let crop = placed.crop();
        self.details_of(placed.id)
            .filter_map(|(view, v)| {
                let d = v.detail.as_ref()?;
                let first = self.placement_read(view, None)?;
                if !d.set.drawn_at(placed.scale) || !outline_meets(v, d.shape, crop) {
                    return None;
                }
                let half = v.size * 0.5;
                // The placement it reads: the one it names, else this sheet's, else the first.
                // (`sheet` is as it is drawn, which can be ahead of the drawing's.)
                let on_this = |port: Option<PortId>| {
                    let is =
                        |p: &crate::Viewport| p.view == view && (port.is_none() || p.id == port);
                    sheet.viewports.iter().position(is)
                };
                let there = d.set.port.and_then(|p| self.port_place(view, p));
                let named = d
                    .set
                    .port
                    .filter(|p| there.is_some() || on_this(Some(*p)).is_some());
                let here = on_this(named);
                let (on, index) = match here {
                    Some(k) => (sheet, k),
                    None => {
                        let (s, k) = there.unwrap_or(first);
                        (self.sheet(s)?, k)
                    }
                };
                let number = on.fields.number.trim();
                let mut text = match (here, number) {
                    (Some(_), _) => d.label.clone(),
                    (None, "") => format!("{} ({})", d.label, on.name.trim()),
                    (None, n) => format!("{} (SHEET {n})", d.label),
                };
                let note = d.set.note.trim();
                if !note.is_empty() {
                    text = format!("{text} {note}");
                }
                let bubble = d.bubble.map(|leader| crate::CalloutBubble {
                    leader,
                    number: on.view_number(index).unwrap_or_default(),
                    sheet: number_or_dash(on),
                    note: note.to_owned(),
                });
                Some(crate::DetailCallout {
                    view,
                    center: v.center,
                    half,
                    shape: d.shape,
                    angle: d.angle,
                    text,
                    bubble,
                })
            })
            .collect()
    }

    /// The first detail letter no detail view or section mark has.
    pub fn next_detail_label(&self) -> String {
        let taken: BTreeSet<&str> = self
            .views
            .values()
            .filter_map(|v| v.detail.as_ref().map(|d| d.label.trim()))
            .chain(self.annotations.values().filter_map(|a| match a {
                crate::Annotation::Section { label, .. } => Some(label.trim()),
                _ => None,
            }))
            .collect();
        (0..)
            .map(crate::sheets::detail_letter)
            .find(|l| !taken.contains(l.as_str()))
            .unwrap_or_default()
    }

    /// The section and elevation marks that point at a view.
    pub fn marks_of_view(&self, id: ViewId) -> Vec<AnnotationId> {
        self.annotations
            .iter()
            .filter(|(_, a)| a.views().any(|v| v == id))
            .map(|(aid, _)| *aid)
            .collect()
    }

    /// How a mark linked to a view refers to it: the view's number on the first sheet
    /// showing it (see [`Sheet::view_numbers`]) and that sheet's number. `None` while
    /// the view is on no sheet.
    pub fn view_reference(&self, id: ViewId) -> Option<(String, String)> {
        self.view_reference_at(id, None)
    }

    /// [`Self::view_reference`], for a mark that names placement `port` of the view.
    pub fn view_reference_at(&self, id: ViewId, port: Option<PortId>) -> Option<(String, String)> {
        let (sheet, index) = self.placement_read(id, port)?;
        let sheet = &self.sheets[&sheet];
        Some((sheet.view_number(index)?, number_or_dash(sheet)))
    }

    /// Every placement of view `id` (a sheet, and the index of its viewport), in order.
    pub fn placements(&self, id: ViewId) -> impl Iterator<Item = (SheetId, usize)> + '_ {
        self.sheets.iter().flat_map(move |(sheet, s)| {
            let ports = s.viewports.iter().enumerate();
            ports
                .filter(move |(_, p)| p.view == id)
                .map(|(k, _)| (*sheet, k))
        })
    }

    /// The placement of view `id` that something naming `port` reads: that one, while it is
    /// there and shows the view, or else the first.
    pub fn placement_read(&self, id: ViewId, port: Option<PortId>) -> Option<(SheetId, usize)> {
        port.and_then(|p| self.port_place(id, p))
            .or_else(|| self.placements(id).next())
    }

    /// Where viewport `port` is, while it shows view `id`.
    fn port_place(&self, id: ViewId, port: PortId) -> Option<(SheetId, usize)> {
        let mut all = self.placements(id);
        all.find(|(s, k)| self.sheets[s].viewports[*k].id == Some(port))
    }

    /// Whether dimension or annotation `r` is one for `view`, seen at 1 : `scale`: not drawn
    /// in other views only, and no mark that is left out at that scale.
    pub fn mark_in_view(&self, r: crate::AnnotationRef, view: ViewId, scale: f64) -> bool {
        let set = match r {
            crate::AnnotationRef::Annotation(id) => self.annotations.get(&id).and_then(|a| a.set()),
            crate::AnnotationRef::Dimension(_) => None,
        };
        set.is_none_or(|s| s.drawn_at(scale)) && self.in_view(r, view)
    }

    /// What names placement `from` of a view names `to`, the same view's, instead (it moved
    /// to another sheet).
    pub fn repoint(&mut self, from: PortId, to: PortId) {
        let changed = self.with_ports_as(&|_, port| Some(if port == from { to } else { port }));
        self.set_ports(changed);
    }

    /// What names a placement that isn't there, or that shows another view, names none.
    pub fn settle_ports(&mut self) {
        self.set_ports(self.loose_ports());
    }

    /// What names a placement that isn't there, or that shows another view, without it.
    pub fn loose_ports(&self) -> PortNamers {
        self.with_ports_as(&|view, port| self.port_place(view?, port).map(|_| port))
    }

    /// All that names a placement of a view, naming what `now` says of the view and it
    /// instead: what that changes.
    fn with_ports_as(&self, now: &dyn Fn(Option<ViewId>, PortId) -> Option<PortId>) -> PortNamers {
        let change = |view: Option<ViewId>, port: &mut Option<PortId>| {
            let was = *port;
            *port = was.and_then(|p| now(view, p));
            *port != was
        };
        let mut out = PortNamers::default();
        for (id, a) in &self.annotations {
            // (Looked at before it is copied: this runs at every step.)
            if a.set().is_some() && a.links().iter().any(|(_, port)| port.is_some()) {
                let mut a = a.clone();
                let mut changed = false;
                for (view, port) in a.links_mut() {
                    changed |= change(*view, port);
                }
                if changed {
                    out.marks.push((*id, a));
                }
            }
        }
        for (id, v) in &self.views {
            if v.detail.as_ref().is_some_and(|d| d.set.port.is_some()) {
                let mut v = v.clone();
                if let Some(d) = &mut v.detail
                    && change(Some(*id), &mut d.set.port)
                {
                    out.views.push((*id, v));
                }
            }
        }
        for (id, s) in &self.sheets {
            if notes_read(s).any(|r| r.port.is_some()) {
                let mut s = s.clone();
                let mut changed = false;
                for a in s.annotations.values_mut() {
                    if let SheetAnnotation::Note { reads: Some(r), .. } = a {
                        changed |= change(Some(r.view), &mut r.port);
                    }
                }
                if changed {
                    out.sheets.push((*id, s));
                }
            }
        }
        out
    }

    fn set_ports(&mut self, now: PortNamers) {
        for (id, a) in now.marks {
            self.touch_key(Key::Annotation(id));
            self.annotations.insert(id, a);
        }
        for (id, v) in now.views {
            self.touch_key(Key::View(id));
            self.views.insert(id, v);
        }
        for (id, s) in now.sheets {
            self.set_sheet(id, s);
        }
    }

    /// The view `port` shows, as it shows it: in its own crop and scale if it has them.
    pub fn framed(&self, port: &crate::Viewport) -> Option<std::borrow::Cow<'_, View>> {
        Some(port.framed(self.views.get(&port.view)?))
    }

    /// The sheets a view is placed on, in order.
    pub fn sheets_showing(&self, id: ViewId) -> Vec<SheetId> {
        self.sheets
            .iter()
            .filter(|(_, s)| s.viewports.iter().any(|p| p.view == id))
            .map(|(sid, _)| *sid)
            .collect()
    }

    /// A sheet's viewports with their views, in drawing order (one whose view is missing is
    /// left out).
    pub fn placed_views(&self, sheet: &Sheet) -> Vec<PlacedView> {
        sheet
            .viewports
            .iter()
            .zip(sheet.view_numbers())
            .filter_map(|(p, number)| {
                let placed = PlacedView::new(p.view, self.views.get(&p.view)?, p);
                let referenced_on = if p.title && p.caption.references {
                    self.referenced_on(p.view, Some(p))
                } else {
                    Vec::new()
                };
                Some(PlacedView {
                    number,
                    referenced_on,
                    ..placed
                })
            })
            .collect()
    }

    /// The sheets, by their numbers (or names, without one), that show something referring to
    /// view `id`: a section or elevation mark that points at it, or the view it is a detail of.
    pub fn view_referenced_on(&self, id: ViewId) -> Vec<String> {
        self.referenced_on(id, None)
    }

    /// [`Self::view_referenced_on`], for the view as it is placed at `at`: not by what names
    /// another placement of it.
    fn referenced_on(&self, id: ViewId, at: Option<&crate::Viewport>) -> Vec<String> {
        let reads = |port: Option<PortId>| match (at, port) {
            (Some(at), Some(port)) => at.id == Some(port) || self.port_place(id, port).is_none(),
            _ => true,
        };
        let mut marks = self.marks_of_view(id);
        marks.retain(|m| {
            let links = self.annotations.get(m).map(|a| a.links());
            let mut links = links.unwrap_or_default().into_iter();
            links.any(|(view, port)| view == Some(id) && reads(port))
        });
        let detail = self
            .views
            .get(&id)
            .and_then(|v| Some((v, v.detail.as_ref()?)));
        let shows = |p: &crate::Viewport| {
            if p.view == id {
                return false;
            }
            let Some(view) = self.framed(p) else {
                return false;
            };
            let crop = view.crop();
            // (A round view shows what is in its circle, not all of the square round it.)
            let shown_at = |a: DVec2, b: DVec2| {
                let along = b - a;
                let t = (view.center - a).dot(along) / along.length_squared();
                let near = a + along
                    * if t.is_finite() {
                        t.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                crop.clip_segment(a, b).is_some()
                    && (!view.is_round() || near.distance(view.center) < view.size.x * 0.5)
            };
            let seen = |mark: &AnnotationId| {
                let r = crate::AnnotationRef::Annotation(*mark);
                view.notes
                    && self.shown(r).sheets
                    && self.mark_in_view(r, p.view, view.scale)
                    && self.annotations.get(mark).is_some_and(|a| match a {
                        crate::Annotation::Elevation { at, .. } => shown_at(*at, *at),
                        a => a.cutting_line().windows(2).any(|w| shown_at(w[0], w[1])),
                    })
            };
            let called_out = detail.is_some_and(|(v, d)| {
                d.parent == Some(p.view)
                    && reads(d.set.port)
                    && d.set.drawn_at(view.scale)
                    && outline_meets(v, d.shape, crop)
            });
            called_out || marks.iter().any(seen)
        };
        let mut on: Vec<String> = Vec::new();
        for s in self
            .sheets
            .values()
            .filter(|s| s.viewports.iter().any(shows))
        {
            let number = match s.fields.number.trim() {
                "" => s.name.trim(),
                number => number,
            };
            // (Two sheets may have one number: it is said once.)
            if !number.is_empty() && !on.iter().any(|n| n == number) {
                on.push(number.to_owned());
            }
        }
        on
    }

    /// Whether view `view` prints dimension `id` where it is placed on a sheet, by the rules
    /// sheets print by (`drift-app`'s output uses this too): the view shows dimensions, the
    /// dimension is shown on sheets and in that view, and not every curve it is on is on a
    /// layer the view hides.
    pub fn view_prints_dimension(&self, view: ViewId, id: crate::ConstraintId) -> bool {
        self.views.get(&view).is_some_and(|v| v.dimensions) && self.view_could_print(view, id)
    }

    /// The model's driving dimension that measures what `measure` does (the same kind, on
    /// the same entities, whatever its value): what a sheet dimension brought from it, or
    /// placed on the same geometry, sets when its value is edited on the sheet (#426).
    /// `None` if the model has none, or only a driven (reference) one.
    pub fn driving_dimension_measuring(
        &self,
        measure: &crate::Constraint,
    ) -> Option<crate::ConstraintId> {
        let key = measure.with_value(0.0);
        self.constraints()
            .find(|(id, c)| c.is_dimension() && !self.is_driven(*id) && c.with_value(0.0) == key)
            .map(|(id, _)| id)
    }

    /// [`Self::view_prints_dimension`] as if the view's Dimensions switch were on: what it
    /// would print once turned on, or brought onto a sheet from it.
    pub fn view_could_print(&self, view: ViewId, id: crate::ConstraintId) -> bool {
        let out = self.views.get(&view).map(|v| self.left_out(v));
        out.is_some_and(|out| self.view_could_print_with(view, id, &out))
    }

    /// [`Self::view_could_print`], for a view that leaves out `out` (worked out once, for
    /// several).
    pub fn view_could_print_with(
        &self,
        view: ViewId,
        id: crate::ConstraintId,
        out: &crate::LeftOut,
    ) -> bool {
        let Some(c) = self.constraint(id) else {
            return false;
        };
        let r = crate::AnnotationRef::Dimension(id);
        let entities: Vec<crate::EntityId> = c.entities().collect();
        self.shown(r).sheets && self.in_view(r, view) && !out.all(self, &entities)
    }

    /// [`Self::view_prints_dimension`], and one of the points it measures is inside the view's
    /// crop, so it is seen there rather than clipped away.
    pub fn view_draws_dimension(&self, view: ViewId, id: crate::ConstraintId) -> bool {
        self.views.get(&view).is_some_and(|v| v.dimensions) && self.view_could_draw(view, id)
    }

    /// [`Self::view_draws_dimension`] as if the view's Dimensions switch were on.
    pub fn view_could_draw(&self, view: ViewId, id: crate::ConstraintId) -> bool {
        self.views
            .get(&view)
            .is_some_and(|v| self.view_could_draw_in(view, v.crop(), id, &self.left_out(v)))
    }

    /// [`Self::view_could_draw`] in a crop that may not be the view's (a placement's own).
    pub fn view_could_draw_in(
        &self,
        view: ViewId,
        crop: crate::Bounds,
        id: crate::ConstraintId,
        out: &crate::LeftOut,
    ) -> bool {
        let Some(c) = self.constraint(id) else {
            return false;
        };
        self.view_could_print_with(view, id, out)
            && c.entities()
                .filter_map(|e| self.ref_point(e))
                .any(|p| p.cmpge(crop.min).all() && p.cmple(crop.max).all())
    }

    /// The scale (1 : n) dimension `id` is printed at: that of the first view placed on a
    /// sheet (in sheet order, then the sheet's order) that draws it, else the drawing scale.
    /// Labels placed before their offsets were kept on paper are read back by it, so a sheet
    /// looks as it did.
    pub fn printed_scale(&self, id: crate::ConstraintId) -> f64 {
        self.sheets
            .values()
            .flat_map(|s| s.viewports.iter())
            .find(|p| self.view_draws_dimension(p.view, id))
            .and_then(|p| self.views.get(&p.view))
            .map_or_else(|| self.draft_style().scale, |v| v.scale)
    }

    /// A sheet's title block scale: its views' scale if they share one, else `As shown`.
    pub fn sheet_scale_text(&self, sheet: &Sheet) -> String {
        crate::sheets::scale_text(
            sheet
                .viewports
                .iter()
                .filter_map(|p| self.framed(p).map(|v| v.scale)),
            !self.units().length.is_metric(),
        )
    }

    /// The scale (1 : n) every view placed on the drawing's sheets shares, if there is at
    /// least one and they all agree; `None` when there are none or they differ.
    pub fn sheets_shared_scale(&self) -> Option<f64> {
        let mut scales = self
            .sheets
            .values()
            .flat_map(|s| s.viewports.iter())
            .filter_map(|p| self.framed(p).map(|v| v.scale));
        let first = scales.next()?;
        let same = |n: f64| (n - first).abs() <= 1e-6 * n.abs().max(first.abs());
        scales.all(same).then_some(first)
    }

    /// Write back viewport `index` of sheet `id` (and its view, which every sheet showing
    /// it follows; not its crop and scale if they are its own), with its number if that changed and no other view on the sheet has it.
    pub fn set_placed_view(&mut self, id: SheetId, index: usize, placed: &PlacedView) {
        let Some(mut sheet) = self.sheets.get(&id).cloned() else {
            return;
        };
        let Some(port) = sheet.viewports.get_mut(index) else {
            return;
        };
        let Some(mut view) = self.views.get(&port.view).cloned() else {
            return;
        };
        let view_id = port.view;
        let (was, turned) = (port.framing, port.turn);
        let made_round = placed.is_round() && !view.is_round();
        placed.apply(&mut view, port);
        let annotation = self.draft_style().scale;
        if let (Some(was), Some(now)) = (was, &mut port.framing) {
            *now = now.after(&was, annotation);
        }
        // (Every viewport of a sheet with one has an id from then on, so a build that doesn't
        // know framings or turns carries each one with its own viewport.)
        let turns = turned == crate::QuarterTurn::None && placed.turn != turned;
        if was.is_none() && placed.own || turns {
            sheet.keep_view_numbers();
        }
        // A detail made round is as wide as it was long wherever it is, whichever placement
        // it was done through.
        let widened = |s: DVec2| DVec2::splat(s.max_element());
        let widen = |sheet: &mut Sheet| {
            for p in sheet.viewports.iter_mut().filter(|p| p.view == view_id) {
                p.framing = p.framing.map(|f| crate::Framing {
                    size: widened(f.size),
                    ..f
                });
            }
        };
        if made_round {
            view.size = widened(view.size);
            widen(&mut sheet);
            for other in self.sheets_showing(view_id) {
                if other != id
                    && let Some(mut s) = self.sheets.get(&other).cloned()
                {
                    widen(&mut s);
                    self.set_sheet(other, s);
                }
            }
        }
        // A number typed for it, if the sheet has it free (one that isn't is left as it was).
        if !placed.number.trim().is_empty()
            && sheet.view_number(index).as_deref() != Some(placed.number.trim())
        {
            let _ = sheet.set_view_number(index, &placed.number);
        }
        self.set_view(view_id, view);
        self.set_sheet(id, sheet);
    }
}

/// What names a placement of a view: marks, details by their callouts, and sheets by their
/// notes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PortNamers {
    pub marks: Vec<(AnnotationId, crate::Annotation)>,
    pub views: Vec<(ViewId, View)>,
    pub sheets: Vec<(SheetId, Sheet)>,
}

/// The views `sheet`'s notes read.
fn notes_read(sheet: &Sheet) -> impl Iterator<Item = crate::ViewRef> + '_ {
    sheet.annotations.values().filter_map(|a| match a {
        SheetAnnotation::Note { reads, .. } => *reads,
        _ => None,
    })
}

/// A sheet's number as a mark reads it: a dash for one without.
fn number_or_dash(sheet: &Sheet) -> String {
    match sheet.fields.number.trim() {
        "" => "–".to_owned(),
        s => s.to_owned(),
    }
}

/// Whether detail view `v`'s outline is anywhere on `crop`, the crop of the view it is of.
fn outline_meets(v: &View, shape: crate::DetailShape, crop: crate::Bounds) -> bool {
    let half = v.size * 0.5;
    let off = v.center.clamp(crop.min, crop.max) - v.center;
    match shape {
        crate::DetailShape::Circle => off.length() < half.x,
        crate::DetailShape::Rectangle => off.abs().cmplt(half).all(),
    }
}
