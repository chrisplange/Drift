//! What was clicked, in order, and a relation made once from it (#925): which edge of each
//! thing picked it goes by, what moves with it, and which one stays (the one clicked last).
//!
//! [`Editor::active`] is kept apart from this: it is what a relation that is added goes by.

use std::cell::OnceCell;
use std::rc::Rc;

use super::options::SelectionKinds;
use super::*;
use crate::align::once::{GoBy, MOST, OncePick};
use crate::align::{Aligned, Refusal};
use crate::build::BuildHit;

/// What a click was on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum On {
    /// A curve or a point.
    Part(EntityId),
    /// The middle of a line.
    Midpoint(EntityId),
    /// The inside of a shape: no edge of it.
    Inside,
    /// Several things at once, by a box or an area: none of them is the last.
    Several,
}

/// One click, and what it picked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Click {
    on: On,
    /// More than what it was on where it took a whole shape: a chain, a closed group, a
    /// fill's outline.
    set: Rc<BTreeSet<EntityId>>,
    /// A click on it alone is what picked it. Else it was picked already, by a box say, and
    /// the click only says which edge to go by.
    picked: bool,
}

/// The clicks behind what is picked, in order. One is forgotten once what it was on is let
/// go, or is picked again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Clicks {
    list: Vec<Click>,
    /// What is picked, as of the last one or the last look. With more than that picked since,
    /// some other way, they say nothing of it.
    of: Rc<BTreeSet<EntityId>>,
}

/// What a relation made once goes by, apart from the drawing's make-up and what is picked:
/// as long as it is the same, so is what is offered ([`Editor::once_options`]).
#[derive(Clone, Debug, PartialEq)]
pub struct OnceKey {
    clicks: Clicks,
    groups: [Option<drift_core::GroupId>; 2],
    filter: PickFilter,
    on_sheet: bool,
}

/// What a relation made once is between ([`Editor::once_picked`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OncePicked {
    /// One was clicked last, and stays.
    pub stays: bool,
    /// A point was clicked: which of Symmetric's two stays is known.
    pub point_clicked: bool,
    /// All of it points, or circles and arcs.
    pub points: bool,
    pub rounds: bool,
    /// Horizontal and Vertical turn one line, or one shape.
    pub level_one: bool,
    /// They turn a whole shape, by a side of it.
    pub level_shape: bool,
    /// The line under the relations' heading.
    pub hint: &'static str,
}

/// One thing picked: a curve or a point, or a whole shape.
#[derive(Clone)]
struct Thing {
    go_by: GoBy,
    set: BTreeSet<EntityId>,
    /// Which click it goes by, if any was on it.
    click: Option<usize>,
    /// Curves joined end to end, not taken whole by one click: they may be related to each
    /// other.
    loose: bool,
}

/// One curve on its own: what it joins stretches.
fn alone(id: EntityId) -> OncePick {
    OncePick {
        go_by: GoBy::Entity(id),
        moves: [id].into(),
        whole: false,
    }
}

impl Thing {
    fn pick(self) -> OncePick {
        OncePick {
            go_by: self.go_by,
            whole: self.set.len() > 1,
            moves: self.set,
        }
    }
}

/// What is picked, thing by thing, and the clicks behind it.
#[derive(Clone)]
struct Found<'a> {
    things: Vec<Thing>,
    clicks: Vec<&'a Click>,
}

/// What a relation made once is between: the one that stays, and the others in the order
/// they were clicked (those not clicked first).
struct Once {
    stays: Option<OncePick>,
    others: Vec<OncePick>,
}

impl Once {
    fn all(&self) -> impl Iterator<Item = &OncePick> {
        self.others.iter().chain(&self.stays)
    }
}

impl Editor {
    /// A click on `on` picked `set` (picked already): the clicks before on any of it are
    /// forgotten.
    pub(crate) fn note_click(&mut self, on: On, set: impl IntoIterator<Item = EntityId>) {
        let set: BTreeSet<EntityId> = set
            .into_iter()
            .filter(|id| self.can_stay_picked(*id))
            .collect();
        // (On what is drawn for something else, and can't be picked: that is picked whole.)
        let on = match on {
            On::Part(id) if !set.contains(&id) && !self.selection.contains(&id) => On::Inside,
            _ => on,
        };
        // (A shape of one curve is that curve.)
        let on = match (on, set.first()) {
            (On::Inside | On::Several, None) => return,
            (On::Inside, Some(only)) if set.len() == 1 => On::Part(*only),
            _ => on,
        };
        self.drop_dead_clicks();
        let unknown = |id: &EntityId| !set.contains(id) && !self.clicks.of.contains(id);
        let mut list = std::mem::take(&mut self.clicks.list);
        let known = !self.selection.iter().any(unknown);
        if !known {
            list.clear();
        }
        let picked = match on {
            On::Part(id) => {
                let before = list.iter().find(|c| c.on == on);
                let before = before.is_some_and(|c| c.picked);
                set.len() == 1 && (before || known && !self.clicks.of.contains(&id))
            }
            _ => false,
        };
        list.retain(|c| match c.on {
            On::Part(id) => !set.contains(&id) || matches!(on, On::Midpoint(_)),
            On::Inside => !c.set.is_subset(&set),
            On::Midpoint(_) => c.on != on,
            On::Several => false,
        });
        list.push(Click {
            on,
            set: Rc::new(set),
            picked,
        });
        self.clicks = Clicks {
            list,
            of: Rc::new(self.selection.clone()),
        };
    }

    /// Something else was picked with what is, all at once: nothing was picked last. (`was`:
    /// what was picked before.)
    pub(crate) fn note_several(&mut self, was: &BTreeSet<EntityId>) {
        let more: Vec<EntityId> = self.selection.difference(was).copied().collect();
        if !more.is_empty() {
            self.note_click(On::Several, more);
        }
    }

    /// Something is picked afresh.
    pub(crate) fn forget_clicks(&mut self) {
        self.clicks = Clicks::default();
    }

    /// Forget for good the clicks that no longer say how what is picked was: all of them, once
    /// more was picked some other way, or those on what was let go.
    pub(crate) fn settle_clicks(&mut self) {
        if self.selection != *self.clicks.of {
            if !self.selection.is_subset(&self.clicks.of) {
                self.forget_clicks();
            }
            self.clicks.of = Rc::new(self.selection.clone());
        }
        self.drop_dead_clicks();
    }

    /// Forget the clicks on what isn't picked any more; one on a shape some of which was let
    /// go is on that curve alone. (Not where some of it is gone from the drawing, two pieces
    /// made one say, and the rest is still joined: that is still a shape picked whole.)
    fn drop_dead_clicks(&mut self) {
        let mut list = std::mem::take(&mut self.clicks.list);
        list.retain_mut(|c| {
            let whole = c.set.len() > 1 && matches!(c.on, On::Part(_) | On::Inside);
            if whole && !c.set.is_subset(&self.selection) {
                let mut left = (*c.set).clone();
                left.retain(|id| self.doc.get(*id).is_some());
                let some_gone = left.len() < c.set.len();
                if some_gone && left.is_subset(&self.selection) && self.are_joined(&left) {
                    c.on = match c.on {
                        On::Part(id) if left.contains(&id) => c.on,
                        _ if left.len() > 1 => On::Inside,
                        _ => left.first().map_or(c.on, |only| On::Part(*only)),
                    };
                    c.set = Rc::new(left);
                } else if let On::Part(id) = c.on
                    && !(some_gone && !left.contains(&id))
                {
                    c.set = Rc::new([id].into());
                } else if some_gone {
                    // (None of the pieces is the one clicked last, nor is what was before.)
                    *c = Click {
                        on: On::Several,
                        set: Rc::new(left),
                        picked: false,
                    };
                }
            }
            self.click_holds(c)
        });
        self.clicks.list = list;
    }

    /// Whether these are all of one chain, one wall, or what one click picks.
    fn are_joined(&self, ids: &BTreeSet<EntityId>) -> bool {
        // (A curve in a closed group or a wall has no chain of its own, but the chain of one
        // that joins it has all of its group.)
        if let Some(chain) = ids.iter().find_map(|id| self.whole_chain(*id)) {
            return ids.is_subset(&chain);
        }
        ids.first().is_some_and(|id| match self.build_at(*id) {
            Some(BuildHit::Wall { wall, .. }) => {
                let its = self.wall_curves(wall);
                ids.iter().all(|id| its.contains(id))
            }
            _ => ids.is_subset(&self.pick_set(*id)),
        })
    }

    fn click_holds(&self, click: &Click) -> bool {
        match click.on {
            On::Part(id) => self.selection.contains(&id),
            On::Midpoint(line) => self.selected_midpoints.contains(&line),
            On::Inside => click.set.is_subset(&self.selection),
            On::Several => click.set.iter().any(|id| self.selection.contains(id)),
        }
    }

    /// The clicks that hold for what is picked now, in order.
    fn clicks_now(&self) -> Vec<&Click> {
        if !self.selection.is_subset(&self.clicks.of) {
            return Vec::new();
        }
        let list = self.clicks.list.iter();
        list.filter(|c| self.click_holds(c)).collect()
    }

    /// Whether the last thing clicked is `id`.
    pub(super) fn clicked_last(&self, id: EntityId) -> bool {
        self.clicks_now()
            .last()
            .is_some_and(|c| c.on == On::Part(id))
    }

    /// What is offered once depends on this, besides the drawing's make-up and the picks.
    pub fn once_key(&self) -> OnceKey {
        OnceKey {
            clicks: self.clicks.clone(),
            groups: [self.open_group, self.edit_group()],
            filter: self.prefs.pick_filter,
            on_sheet: self.on_sheet.is_some(),
        }
    }

    /// What is picked, thing by thing: whole shapes, and curves and points on their own.
    /// (A few more than are gone through, at most.)
    fn things_once(&self, clicks: &[&Click]) -> Vec<Thing> {
        let picked = &self.selection;
        let mut things: Vec<Thing> = Vec::new();
        let mut seen: HashSet<EntityId> = HashSet::new();
        // What one click took whole.
        for c in clicks.iter().rev() {
            if c.set.len() > 1
                && matches!(c.on, On::Part(_) | On::Inside)
                && c.set.is_subset(picked)
                && !c.set.iter().any(|id| seen.contains(id))
            {
                seen.extend(c.set.iter());
                things.push(self.thing((*c.set).clone(), false, clicks));
            }
        }
        let in_closed = self.in_closed_group();
        for id in picked {
            if things.len() > MOST + 1 {
                break;
            }
            if seen.contains(id) {
                continue;
            }
            // A chain picked curve by curve, or by a box.
            if let Some(chain) = self.whole_chain(*id).filter(|c| c.is_subset(picked)) {
                // (With the closed groups some of it is in, which may be found already.)
                let held = |t: &Thing| t.click.is_none() && t.set.is_subset(&chain);
                if !chain.iter().any(|c| seen.contains(c))
                    || things.iter().all(|t| held(t) || t.set.is_disjoint(&chain))
                {
                    things.retain(|t| !held(t));
                    seen.extend(chain.iter());
                    things.push(self.thing((*chain).clone(), true, clicks));
                    continue;
                }
            }
            // A group, a wall, or what is made as one.
            let closed = in_closed(id);
            let mut set = match self.build_at(*id) {
                Some(BuildHit::Wall { wall, .. }) if !closed => {
                    self.wall_curves(wall).into_iter().collect()
                }
                _ if closed || self.is_made(*id) => self.pick_set(*id),
                _ => BTreeSet::new(),
            };
            set.retain(|c| picked.contains(c) && !seen.contains(c));
            set.insert(*id);
            seen.extend(set.iter());
            things.push(self.thing(set, false, clicks));
        }
        let middles = self.selected_midpoints.iter().map(|line| Thing {
            go_by: GoBy::Midpoint(*line),
            set: [*line].into(),
            click: clicks.iter().rposition(|c| c.on == On::Midpoint(*line)),
            loose: false,
        });
        things.extend(middles.take(MOST));
        things
    }

    /// `set` as one thing: it goes by what was clicked last of it.
    fn thing(&self, set: BTreeSet<EntityId>, loose: bool, clicks: &[&Click]) -> Thing {
        let click = clicks.iter().rposition(|c| match c.on {
            On::Part(id) => set.contains(&id),
            On::Inside => *c.set == set,
            _ => false,
        });
        let go_by = match (click.map(|k| clicks[k].on), set.first()) {
            (Some(On::Part(id)), _) => GoBy::Entity(id),
            (_, Some(only)) if set.len() == 1 => GoBy::Entity(*only),
            _ => GoBy::Unknown,
        };
        Thing {
            go_by,
            set,
            click,
            loose,
        }
    }

    /// What is picked, those not clicked first, as they are in the drawing.
    fn found_once(&self) -> Found<'_> {
        let clicks = self.clicks_now();
        let mut things = self.things_once(&clicks);
        things.sort_by_key(|t| t.click);
        Found { things, clicks }
    }

    /// What is picked, for a relation made once. The one clicked last stays. Joined curves
    /// that are all picked are one shape, unless they are to be related to each other, or
    /// (`level`) lines each made level or upright: then each is on its own.
    fn picked_once(&self, found: Found, level: bool) -> Once {
        let Found { mut things, clicks } = found;
        let last = clicks.last().is_some_and(|c| c.on != On::Several);
        let last = last.then(|| clicks.len() - 1);
        if level {
            return self.each_line_once(things, last);
        }
        let Some(stays) = things.pop_if(|t| t.click.is_some() && t.click == last) else {
            // (Joined curves and nothing else, in a box: one of them is to be clicked.)
            let others = match &things[..] {
                [one] if one.loose => {
                    let curves = one.set.iter().take(MOST + 1);
                    curves.map(|id| alone(*id)).collect()
                }
                _ => things.into_iter().map(Thing::pick).collect(),
            };
            return Once {
                stays: None,
                others,
            };
        };
        let clicked = |id: EntityId| clicks.iter().rposition(|c| c.on == On::Part(id));
        if stays.loose
            && let GoBy::Entity(by) = stays.go_by
        {
            // With something else picked too, only where a click picked each of them: else some
            // came along with it (by a box, say), and a click on one since only chose the edge.
            let picked = |id: &EntityId| clicked(*id).is_some_and(|k| clicks[k].picked);
            if things.is_empty() || stays.set.iter().all(picked) {
                let mates = stays.set.iter().copied().filter(|id| *id != by);
                let mates = mates.take(MOST + 1);
                let mut others: Vec<(Option<usize>, OncePick)> =
                    things.into_iter().map(|t| (t.click, t.pick())).collect();
                others.extend(mates.map(|id| (clicked(id), alone(id))));
                others.sort_by_key(|(click, _)| *click);
                return Once {
                    stays: Some(alone(by)),
                    others: others.into_iter().map(|(_, pick)| pick).collect(),
                };
            }
        }
        Once {
            stays: Some(stays.pick()),
            others: things.into_iter().map(Thing::pick).collect(),
        }
    }

    /// [`picked_once`](Self::picked_once) for Horizontal and Vertical: a run of joined lines
    /// is as many lines. (A shape with a way round, or with an arc or a closed group in it,
    /// turns as one.) `last`: the click on the one that stays, where they are of points.
    fn each_line_once(&self, things: Vec<Thing>, last: Option<usize>) -> Once {
        let mut once = Once {
            stays: None,
            others: Vec::new(),
        };
        let closed = self.in_closed_group();
        let joined = OnceCell::new();
        for thing in things {
            let stays = thing.click.is_some() && thing.click == last;
            if thing.loose
                && !thing.set.iter().any(&closed)
                && self.lines_in_a_run(&thing.set, &joined)
            {
                let lines = thing.set.iter().take(MOST + 1);
                once.others.extend(lines.map(|id| alone(*id)));
            } else if stays {
                once.stays = Some(thing.pick());
            } else {
                once.others.push(thing.pick());
            }
        }
        once
    }

    /// What can be made once with what is picked, and what it is between:
    /// [`once_options`](Self::once_options) and [`once_picked`](Self::once_picked), for a
    /// little more than either.
    pub fn once_offered(&self) -> (Vec<&'static str>, OncePicked) {
        let found = self.found_once();
        let level = self.picked_once(found.clone(), true);
        let once = self.picked_once(found, false);
        (
            self.options_once(&once, &level),
            self.about_once(&once, &level),
        )
    }

    /// The relations that can be made once with what is picked, as their buttons call them:
    /// those that would be offered to add between the same things, a whole shape standing for
    /// the edge clicked. (Not Fix: it moves nothing.)
    pub fn once_options(&self) -> Vec<&'static str> {
        self.once_offered().0
    }

    fn options_once(&self, once: &Once, level: &Once) -> Vec<&'static str> {
        // (A shape with no edge clicked may stand for a line of it, or for a round.)
        let labels = |once: &Once| {
            let mut out: Vec<&'static str> = Vec::new();
            for line in [true, false] {
                for o in self.options_for(&self.kinds_once(once, line)) {
                    if !out.contains(&o.label) {
                        out.push(o.label);
                    }
                }
            }
            out
        };
        let mut out = labels(once);
        // (These relate a line to nothing else.)
        let level = labels(level).into_iter();
        let level: Vec<&str> = level.filter(|l| levels(l) && !out.contains(l)).collect();
        out.splice(0..0, level);
        out
    }

    fn kinds_once(&self, once: &Once, line: bool) -> SelectionKinds {
        let mut curves = BTreeSet::new();
        let mut middles = Vec::new();
        for pick in once.all() {
            match pick.go_by {
                GoBy::Entity(id) => {
                    curves.insert(id);
                }
                GoBy::Midpoint(line) => middles.push(line),
                GoBy::Unknown => {
                    let is_line = |id: &&EntityId| {
                        matches!(
                            self.doc.get(**id).map(|e| e.kind),
                            Some(EntityKind::Line { .. })
                        )
                    };
                    let mut moves = pick.moves.iter();
                    let found = moves.find(|id| is_line(id) == line);
                    curves.extend(found.or(pick.moves.first()));
                }
            }
        }
        self.kinds_of(&curves, middles)
    }

    /// Make the relation called `label` once between what is picked: the one clicked last
    /// stays and the others go to it, in one undo step, and no relation is left. (See
    /// [`relate_once_with`](Self::relate_once_with).)
    pub fn relate_once(&mut self, label: &str) -> Result<Aligned, Refusal> {
        let mut once = self.picked_once(self.found_once(), levels(label));
        // (It is a point that stays: the later of the two, whenever the line was clicked.)
        if label == "Symmetric" && !self.clicked_point() {
            once.others.extend(once.stays.take());
        }
        self.relate_once_with(label, once.stays.as_ref(), &once.others)
    }

    /// What a relation made once is between, for what is said of it.
    pub fn once_picked(&self) -> OncePicked {
        self.once_offered().1
    }

    fn about_once(&self, once: &Once, level: &Once) -> OncePicked {
        let kinds = self.kinds_once(once, true);
        let several = once.all().nth(1).is_some();
        OncePicked {
            stays: once.stays.is_some(),
            point_clicked: self.clicked_point(),
            points: kinds.is_points(),
            rounds: kinds.is_rounds(),
            level_one: level.all().nth(1).is_none(),
            level_shape: level.all().any(|p| p.whole),
            hint: if !several {
                "It moves once. No relation is kept."
            } else if once.stays.is_none() {
                "Shift-click the one that should stay: the others move to it once. No relation is kept."
            } else if self.last_clicked().is_some() {
                "The one picked last (drawn heavier) stays; the others move to it once. No relation \
                 is kept."
            } else {
                "The one picked last stays; the others move to it once. No relation is kept."
            },
        }
    }

    /// Whether a point was clicked, so that Symmetric's order is known.
    fn clicked_point(&self) -> bool {
        self.clicks_now().iter().any(|c| match c.on {
            On::Part(id) => self.doc.get(id).is_some_and(|e| e.kind.is_point()),
            _ => false,
        })
    }

    /// The curve or point clicked last, which a relation made once leaves where it is. None
    /// where a box or an area came after it, or it was inside a shape: no edge of it.
    fn last_clicked(&self) -> Option<EntityId> {
        match self.clicks_now().last()?.on {
            On::Part(id) => Some(id),
            _ => None,
        }
    }

    /// The one drawn heavier: the one that stays, whichever way relations are made now
    /// ([`marks_once`](Self::marks_once)).
    pub fn marked(&self) -> Option<EntityId> {
        if self.marks_once {
            self.last_clicked()
        } else {
            self.active()
        }
    }
}

/// Whether the relation makes lines level or upright.
fn levels(label: &str) -> bool {
    matches!(label, "Horizontal" | "Vertical")
}
