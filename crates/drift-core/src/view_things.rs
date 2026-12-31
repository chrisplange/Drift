//! Things of the model a view leaves out, or has look its own way, one by one (its layers are
//! [`View::hidden_layers`](crate::View::hidden_layers) and
//! [`View::layer_looks`](crate::View::layer_looks)).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::walls::Owner;
use crate::{
    AnnotationId, AnnotationRef, ConstraintId, Document, EntityId, FillId, InstanceId, LayerId,
    LayerLook, OffsetId, OpeningId, Owners, PathId, SweepId, TagHost, TextId, View, ViewId, WallId,
};

/// Something of the model a view can leave out or, but for a dimension or an annotation, have
/// look its own way. What a wall, an opening, an offset or a sweep makes is the thing that made it: its
/// pieces come and go as it is worked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViewThing {
    Curve(EntityId),
    Text(TextId),
    Copy(InstanceId),
    Fill(FillId),
    Wall(WallId),
    Opening(OpeningId),
    Offset(OffsetId),
    Sweep(SweepId),
    Mark(AnnotationRef),
}

impl std::fmt::Display for ViewThing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ViewThing::Curve(id) => id.fmt(f),
            ViewThing::Text(id) => id.fmt(f),
            ViewThing::Copy(id) => id.fmt(f),
            ViewThing::Fill(id) => id.fmt(f),
            ViewThing::Wall(id) => id.fmt(f),
            ViewThing::Opening(id) => id.fmt(f),
            ViewThing::Offset(id) => id.fmt(f),
            ViewThing::Sweep(id) => id.fmt(f),
            ViewThing::Mark(AnnotationRef::Dimension(id)) => id.fmt(f),
            ViewThing::Mark(AnnotationRef::Annotation(id)) => id.fmt(f),
        }
    }
}

impl ViewThing {
    /// The thing a file names (`e12`, `w3`, `n7`); `None` for a kind this build lacks.
    pub fn parse(text: &str) -> Option<Self> {
        let (kind, n) = text.split_at_checked(1)?;
        let digits = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        let n: u32 = n.parse().ok().filter(|_| digits)?;
        Some(match kind {
            "e" => ViewThing::Curve(EntityId(n)),
            "t" => ViewThing::Text(TextId(n)),
            "i" => ViewThing::Copy(InstanceId(n)),
            "f" => ViewThing::Fill(FillId(n)),
            "w" => ViewThing::Wall(WallId(n)),
            "o" => ViewThing::Opening(OpeningId(n)),
            "x" => ViewThing::Offset(OffsetId(n)),
            "S" => ViewThing::Sweep(SweepId(n)),
            "c" => ViewThing::Mark(AnnotationRef::Dimension(ConstraintId(n))),
            "n" => ViewThing::Mark(AnnotationRef::Annotation(AnnotationId(n))),
            _ => return None,
        })
    }

    /// Whether a view can have it look its own way (dimensions and notes print in ink).
    pub fn takes_look(self) -> bool {
        !matches!(self, ViewThing::Mark(_))
    }
}

/// What a view leaves out, worked out once for a pass over the drawing: its layers, and the
/// things it hides with all they are made of.
#[derive(Clone, Debug, Default)]
pub struct LeftOut {
    layers: BTreeSet<LayerId>,
    gone: Option<Box<Gone>>,
}

#[derive(Clone, Debug, Default)]
struct Gone {
    /// Hidden curves, what hidden walls, openings and offsets made, the parts of hidden copies
    /// that something measures, and the points nothing else that shows is on.
    entities: HashSet<EntityId>,
    texts: BTreeSet<TextId>,
    copies: BTreeSet<InstanceId>,
    fills: BTreeSet<FillId>,
    walls: BTreeSet<WallId>,
    openings: BTreeSet<OpeningId>,
    /// Joined walls' fills with some of those walls hidden.
    cut: BTreeSet<FillId>,
}

impl LeftOut {
    /// Nothing.
    pub const fn none() -> Self {
        Self {
            layers: BTreeSet::new(),
            gone: None,
        }
    }

    pub fn is_none(&self) -> bool {
        self.layers.is_empty() && self.gone.is_none()
    }

    pub fn layer(&self, id: LayerId) -> bool {
        self.layers.contains(&id)
    }

    /// Whether entity `id` is hidden itself, whatever its layer.
    pub fn hides(&self, id: EntityId) -> bool {
        self.gone.as_ref().is_some_and(|g| g.entities.contains(&id))
    }

    /// Whether entity `id` is left out: with its layer, or itself.
    pub fn entity(&self, doc: &Document, id: EntityId) -> bool {
        self.hides(id)
            || !self.layers.is_empty() && doc.get(id).is_some_and(|e| self.layer(e.layer))
    }

    /// Whether what is on `entities` goes with them: when every one is left out (what is on
    /// nothing stays).
    pub fn all(&self, doc: &Document, entities: &[EntityId]) -> bool {
        !self.is_none() && !entities.is_empty() && entities.iter().all(|e| self.entity(doc, *e))
    }

    pub fn text(&self, id: TextId) -> bool {
        self.gone.as_ref().is_some_and(|g| g.texts.contains(&id))
    }

    pub fn copy(&self, id: InstanceId) -> bool {
        self.gone.as_ref().is_some_and(|g| g.copies.contains(&id))
    }

    pub fn fill(&self, id: FillId) -> bool {
        self.gone.as_ref().is_some_and(|g| g.fills.contains(&id))
    }

    pub fn opening(&self, id: OpeningId) -> bool {
        self.gone.as_ref().is_some_and(|g| g.openings.contains(&id))
    }

    /// Whether `host` is hidden itself, whatever its layer.
    pub fn host(&self, host: TagHost) -> bool {
        match host {
            TagHost::Opening(id) => self.opening(id),
            TagHost::Wall(id) => self.gone.as_ref().is_some_and(|g| g.walls.contains(&id)),
            TagHost::Copy(id) => self.copy(id),
            TagHost::Fill(id) => self.fill(id),
            // (A room isn't drawn: only its tag is.)
            TagHost::Room(_) => false,
        }
    }

    /// Whether `id` is the fill of joined walls some of which are hidden, not all.
    pub fn cuts(&self, id: FillId) -> bool {
        self.gone.as_ref().is_some_and(|g| g.cut.contains(&id))
    }
}

/// How a view has single things look, spread over what they are made of.
#[derive(Clone, Debug, Default)]
pub struct ThingLooks {
    pub entities: HashMap<EntityId, LayerLook>,
    pub texts: BTreeMap<TextId, LayerLook>,
    pub copies: BTreeMap<InstanceId, LayerLook>,
    pub fills: BTreeMap<FillId, LayerLook>,
}

impl ThingLooks {
    /// `look` for `e`, over what it has already.
    fn put(&mut self, e: EntityId, look: &LayerLook) {
        let had = self.entities.entry(e).or_default();
        *had = look.over(had);
    }
}

impl Document {
    /// What `view` leaves out.
    pub fn left_out(&self, view: &View) -> LeftOut {
        self.left_out_of(&view.hidden_layers, &view.hidden_things)
    }

    /// What a view that hides `layers` and `things` leaves out.
    pub fn left_out_of(&self, layers: &BTreeSet<LayerId>, things: &BTreeSet<ViewThing>) -> LeftOut {
        let mut out = LeftOut {
            layers: layers.clone(),
            gone: None,
        };
        // (Dimensions and annotations are asked for one by one: see `Document::in_view`.)
        if things.iter().any(|t| t.takes_look()) {
            out.gone = Some(Box::new(self.gone(layers, things)));
        }
        out
    }

    fn gone(&self, layers: &BTreeSet<LayerId>, things: &BTreeSet<ViewThing>) -> Gone {
        let mut gone = Gone::default();
        for t in things {
            match *t {
                ViewThing::Curve(id) => {
                    gone.entities.insert(id);
                }
                ViewThing::Text(id) => {
                    gone.texts.insert(id);
                }
                ViewThing::Copy(id) => {
                    gone.copies.insert(id);
                }
                ViewThing::Fill(id) => {
                    gone.fills.insert(id);
                }
                ViewThing::Wall(id) => {
                    gone.walls.insert(id);
                }
                ViewThing::Opening(id) => {
                    gone.openings.insert(id);
                }
                ViewThing::Offset(id) => {
                    let made = self.offset(id).map(|o| &o.made);
                    gone.entities
                        .extend(made.iter().flat_map(|m| m.curves.values()));
                }
                ViewThing::Sweep(id) => {
                    let made = self.sweep(id).map(|s| &s.made);
                    gone.entities
                        .extend(made.iter().flat_map(|m| m.curves.values()));
                }
                ViewThing::Mark(_) => {}
            }
        }
        for id in &gone.walls {
            let Some(wall) = self.wall(*id) else { continue };
            gone.entities.extend(wall.made.curves.values());
            let centre = self.path(wall.centre).map(|p| &p.curves);
            gone.entities.extend(centre.into_iter().flatten());
        }
        for (id, o) in self.openings() {
            // (With its wall. Hidden alone, its symbol goes and the wall keeps its cut.)
            if gone.walls.contains(&o.wall) {
                gone.openings.insert(id);
            }
            if gone.openings.contains(&id) {
                gone.entities.extend(o.made.curves.values());
            }
        }
        if !gone.walls.is_empty() {
            for (_, wall) in self.walls() {
                for fill in wall.made.fills.values() {
                    let Some((outer, holes)) = self.poche_paths(*fill, wall) else {
                        continue;
                    };
                    let paths = std::iter::once(&outer).chain(&holes);
                    let mut curves = paths.filter_map(|p| self.path(*p)).flat_map(|p| &p.curves);
                    let (mut some, mut all) = (false, true);
                    curves.by_ref().for_each(|c| {
                        let is = gone.entities.contains(c);
                        some |= is;
                        all &= is;
                    });
                    if some && all {
                        gone.fills.insert(*fill);
                    } else if some {
                        gone.cut.insert(*fill);
                    }
                }
            }
        }
        // The points of what went that nothing else drawn here is on: a dimension of a line is
        // on its ends.
        let mut points: HashSet<EntityId> = HashSet::new();
        for e in &gone.entities {
            points.extend(self.get(*e).iter().flat_map(|e| e.kind.points()));
        }
        if !points.is_empty() {
            for (id, e) in self.iter() {
                if !e.kind.is_point() && !gone.entities.contains(&id) && !layers.contains(&e.layer)
                {
                    for p in e.kind.points() {
                        points.remove(&p);
                    }
                }
            }
            gone.entities.extend(points);
        }
        // What something measures on a hidden copy.
        if !gone.copies.is_empty() {
            let refs = self.block_refs_in_use();
            let on = refs.iter().filter(|(_, r)| gone.copies.contains(&r.copy));
            gone.entities.extend(on.map(|(e, _)| *e));
        }
        gone
    }

    /// The outline of a wall's poché, and its holes. `None` for any other fill.
    pub fn poche_outline(&self, fill: FillId) -> Option<(PathId, Vec<PathId>)> {
        self.walls().find_map(|(_, w)| self.poche_paths(fill, w))
    }

    /// The outline of poché `fill`, which `lead` made, and its holes.
    fn poche_paths(&self, fill: FillId, lead: &crate::Wall) -> Option<(PathId, Vec<PathId>)> {
        let mut all = lead.made.fills.iter();
        let (key, _) = all.find(|(_, f)| **f == fill)?;
        let outer = *lead.made.outlines.get(key)?;
        let holes = lead.made.outlines.iter();
        let holes = holes.filter(|(k, _)| k.outer == key.outer && k.hole != 0);
        Some((outer, holes.map(|(_, p)| *p).collect()))
    }

    /// The looks `view` gives single things, spread over what they are made of: a wall's over
    /// its openings too, then an opening's own, then a curve's own.
    pub fn thing_looks_of(
        &self,
        looks: &BTreeMap<ViewThing, LayerLook>,
        out: &LeftOut,
    ) -> ThingLooks {
        let mut to = ThingLooks::default();
        let walls: BTreeMap<WallId, &LayerLook> = looks
            .iter()
            .filter_map(|(t, l)| match t {
                ViewThing::Wall(id) => Some((*id, l)),
                _ => None,
            })
            .collect();
        for (id, look) in &walls {
            for e in self.wall(*id).iter().flat_map(|w| w.made.curves.values()) {
                to.put(*e, look);
            }
        }
        // A poché takes a look that all of its walls drawn here have.
        for (_, wall) in self.walls().filter(|_| !walls.is_empty()) {
            for fill in wall.made.fills.values() {
                let Some((outer, holes)) = self.poche_paths(*fill, wall) else {
                    continue;
                };
                let paths = std::iter::once(&outer).chain(&holes);
                let curves = paths.filter_map(|p| self.path(*p)).flat_map(|p| &p.curves);
                let mut its = curves
                    .filter(|c| !out.hides(**c))
                    .map(|c| to.entities.get(c).copied());
                if let Some(Some(first)) = its.next()
                    && its.all(|l| l == Some(first))
                {
                    to.fills.insert(*fill, first);
                }
            }
        }
        for (id, o) in self.openings() {
            let own = looks.get(&ViewThing::Opening(id));
            for look in walls.get(&o.wall).copied().into_iter().chain(own) {
                for e in o.made.curves.values() {
                    to.put(*e, look);
                }
            }
        }
        for (t, look) in looks {
            match *t {
                ViewThing::Curve(id) => to.put(id, look),
                ViewThing::Offset(id) => {
                    for e in self.offset(id).iter().flat_map(|o| o.made.curves.values()) {
                        to.put(*e, look);
                    }
                }
                ViewThing::Sweep(id) => {
                    for e in self.sweep(id).iter().flat_map(|s| s.made.curves.values()) {
                        to.put(*e, look);
                    }
                }
                ViewThing::Text(id) => {
                    to.texts.insert(id, *look);
                }
                ViewThing::Copy(id) => {
                    to.copies.insert(id, *look);
                }
                ViewThing::Fill(id) => {
                    to.fills.insert(id, *look);
                }
                ViewThing::Wall(_) | ViewThing::Opening(_) | ViewThing::Mark(_) => {}
            }
        }
        to
    }

    /// Whether `thing` is in the drawing. (What is deleted stays named by the views that hid
    /// it, so undoing the delete hides it again; it goes from them in a file.)
    pub fn thing_exists(&self, thing: ViewThing) -> bool {
        match thing {
            ViewThing::Curve(id) => {
                self.contains(id) && self.get(id).is_some_and(|e| !e.kind.is_point())
            }
            ViewThing::Text(id) => self.text(id).is_some(),
            ViewThing::Copy(id) => self.instance(id).is_some(),
            ViewThing::Fill(id) => self.fill(id).is_some(),
            ViewThing::Wall(id) => self.wall(id).is_some(),
            ViewThing::Opening(id) => self.opening(id).is_some(),
            ViewThing::Offset(id) => self.offset(id).is_some(),
            ViewThing::Sweep(id) => self.sweep(id).is_some(),
            ViewThing::Mark(r) => self.annotation_ref_exists(r),
        }
    }

    /// The thing curve `e` is of, among `owners`: what made it, or itself. (An array's copy is
    /// itself, as its block copies are: remaking the array keeps it.)
    pub fn thing_of(&self, owners: &Owners, e: EntityId) -> ViewThing {
        match owners.get(e) {
            Some(Owner::Wall(w) | Owner::Centre(w)) => ViewThing::Wall(w),
            Some(Owner::Opening(o, _)) => ViewThing::Opening(o),
            Some(Owner::Offset(x)) => ViewThing::Offset(x),
            Some(Owner::Sweep(s)) => ViewThing::Sweep(s),
            Some(Owner::Array(_)) | None => ViewThing::Curve(e),
        }
    }

    /// Have view `view` leave `thing` out, or show it again.
    pub fn hide_thing(&mut self, view: ViewId, thing: ViewThing, hide: bool) {
        let Some(v) = self.view(view) else { return };
        if v.hidden_things.contains(&thing) == hide {
            return;
        }
        let mut v = v.clone();
        if hide {
            v.hidden_things.insert(thing);
        } else {
            v.hidden_things.remove(&thing);
        }
        self.set_view(view, v);
    }

    /// Each view that hides `from`, or has it look its own way, does so to `to`, made of it:
    /// the pieces of what was cut, split or taken apart. (Over what they have there already.)
    pub fn carry_thing(&mut self, from: ViewThing, to: &[ViewThing]) {
        let names = |v: &View| v.hidden_things.contains(&from) || v.thing_looks.contains_key(&from);
        let views: Vec<(ViewId, View)> = self
            .views()
            .filter(|(_, v)| names(v))
            .map(|(id, v)| (id, v.clone()))
            .collect();
        for (id, mut v) in views {
            let look = v.thing_looks.get(&from).copied();
            for t in to.iter().filter(|t| **t != from) {
                if v.hidden_things.contains(&from) {
                    v.hidden_things.insert(*t);
                }
                if let Some(look) = look {
                    let had = v.thing_looks.entry(*t).or_default();
                    *had = look.over(had);
                }
            }
            self.set_view(id, v);
        }
    }

    /// Each view has `to` as it has `from`: hidden or not, and with its look or none.
    pub fn match_thing(&mut self, from: ViewThing, to: ViewThing) {
        if from == to {
            return;
        }
        let views: Vec<(ViewId, View)> = self
            .views()
            .filter_map(|(id, v)| {
                let mut now = v.clone();
                if v.hidden_things.contains(&from) {
                    now.hidden_things.insert(to);
                } else {
                    now.hidden_things.remove(&to);
                }
                match v.thing_looks.get(&from) {
                    Some(look) => now.thing_looks.insert(to, *look),
                    None => now.thing_looks.remove(&to),
                };
                (now != *v).then_some((id, now))
            })
            .collect();
        for (id, v) in views {
            self.set_view(id, v);
        }
    }
}
