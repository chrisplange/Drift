//! The change journal: what an open transaction touched, undo/redo of committed
//! transactions, and the history that holds them.

use super::*;

/// Something the journal tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Key {
    Entity(EntityId),
    Constraint(ConstraintId),
    Placement(ConstraintId),
    ExtensionStarts(ConstraintId),
    LabelSpot(ConstraintId),
    /// Present (with `Record::Driven`) when the dimension is driven.
    Driven(ConstraintId),
    Variable(VariableId),
    /// The expression a dimension's value is linked to.
    Expression(ConstraintId),
    Variant(VariantId),
    Measurement(MeasurementId),
    Units,
    Layer(LayerId),
    CurrentLayer,
    Fill(FillId),
    Annotation(AnnotationId),
    DimNote(ConstraintId),
    /// What a block made of an entity shows it by (#820).
    ShownWhen(EntityId),
    Shown(crate::AnnotationRef),
    OnlyIn(crate::AnnotationRef),
    Style(crate::AnnotationRef),
    Draft,
    Patterns,
    Logo,
    Rules,
    Project,
    Issues,
    NamedStyles,
    ViewTemplates,
    Categories,
    SheetMasters,
    Room(crate::RoomId),
    Keynote(crate::KeynoteId),
    Model(crate::ModelId),
    LegendWords,
    Fonts,
    Sheet(SheetId),
    View(ViewId),
    Group(GroupId),
    Path(PathId),
    Block(BlockId),
    Instance(InstanceId),
    Underlay(UnderlayId),
    Text(TextId),
    Wall(WallId),
    WallHeight,
    PropertyDim(PropertyDimId),
    Opening(OpeningId),
    Offset(OffsetId),
    Sweep(SweepId),
    Array(ArrayId),
    ArrayKinds(ArrayId),
    LinkedView(LinkedViewId),
    Link(LinkId),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Record {
    Entity(Entity),
    Constraint(Constraint),
    Placement(DVec2),
    ExtensionStarts([Option<f64>; 2]),
    LabelSpot(LabelSpot),
    Driven,
    Variable(Variable),
    Expression(String),
    Variant(Variant),
    Measurement(Constraint),
    Units(Units),
    Layer(Layer),
    CurrentLayer(LayerId),
    Fill(Box<Fill>),
    Annotation(Box<Annotation>),
    DimNote(Box<DimNote>),
    ShownWhen(crate::ShownWhen),
    Shown(crate::Shown),
    OnlyIn(BTreeSet<ViewId>),
    Style(Box<crate::StyleOverride>),
    Draft(DraftStyle),
    Patterns(Shared<String>),
    Logo(Shared<String>),
    Rules(crate::DrawingRules),
    Project(Box<crate::Project>),
    Issues(Shared<Vec<(crate::IssueId, crate::Issue)>>),
    NamedStyles(Shared<BTreeMap<crate::StyleId, crate::NamedStyle>>),
    ViewTemplates(Shared<BTreeMap<crate::ViewTemplateId, crate::ViewTemplate>>),
    Categories(Shared<BTreeMap<crate::CategoryId, crate::Category>>),
    SheetMasters(Shared<BTreeMap<crate::SheetMasterId, crate::SheetMaster>>),
    Room(Box<crate::Room>),
    Keynote(Box<crate::Keynote>),
    Model(Shared<crate::ModelSource>),
    LegendWords(Shared<Vec<(crate::LegendKey, String)>>),
    Fonts(Shared<crate::fonts::FontSet>),
    Sheet(Box<Sheet>),
    View(Box<View>),
    Group(Group),
    Path(Path),
    Block(Box<Block>),
    Instance(Instance),
    Underlay(Box<Underlay>),
    Text(Box<SketchText>),
    Wall(Box<Wall>),
    WallHeight(crate::Amount),
    PropertyDim(PropertyDim),
    Opening(Box<Opening>),
    Offset(Box<Offset>),
    Sweep(Box<Sweep>),
    Array(Box<Array>),
    ArrayKinds(Box<ArrayKinds>),
    LinkedView(Box<LinkedView>),
    Link(Box<crate::Link>),
}

impl Record {
    /// An estimate of what the record owns on the heap, for [`History`]'s byte budget: the
    /// lists that can grow with a drawing (a path's or fill's curves, a group's members, a
    /// block's items and fills, a text, an offset's sources, a note) by their length. Short
    /// names and expressions are left out (a few bytes beside the change itself), and what
    /// is shared with the document (`Shared`, an underlay's `Arc`s) isn't the step's.
    fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        fn set<T>(s: &BTreeSet<T>) -> usize {
            // A B-tree node holds up to 11 keys; about two words of overhead per key.
            s.len() * (size_of::<T>() + 2 * size_of::<usize>())
        }
        fn fill(f: &Fill) -> usize {
            std::mem::size_of_val(f.boundary.as_slice())
                + match &f.kind {
                    crate::FillKind::Hatch(h) => h.pattern.len(),
                    crate::FillKind::Solid | crate::FillKind::Paper => 0,
                }
        }
        let lists = match self {
            Record::Path(p) => std::mem::size_of_val(p.curves.as_slice()),
            Record::Fill(f) => fill(f),
            Record::Group(g) => g.name.len() + set(&g.members),
            Record::Block(b) => {
                b.name.len()
                    + std::mem::size_of_val(b.items.as_slice())
                    + b.fills
                        .iter()
                        .map(|f| size_of::<Fill>() + fill(f))
                        .sum::<usize>()
            }
            Record::Text(t) => t.text.len(),
            Record::Offset(o) => std::mem::size_of_val(o.source.as_slice()),
            Record::Sweep(s) => {
                std::mem::size_of_val(s.source.as_slice())
                    + s.lines.len() * size_of::<(u16, f64)>()
                    + s.made.curves.len() * size_of::<(crate::SweepPart, EntityId)>()
                    + s.made.points.len() * size_of::<(crate::SweepPoint, EntityId)>()
            }
            Record::Array(a) => {
                let pairs = a.made.curves.len()
                    + a.made.points.len()
                    + a.made.blocks.len()
                    + a.made.fills.len()
                    + a.made.paths.len();
                std::mem::size_of_val(a.source.as_slice())
                    + std::mem::size_of_val(a.blocks.as_slice())
                    + pairs * size_of::<((u32, EntityId), EntityId)>()
            }
            Record::ArrayKinds(k) => {
                let each = size_of::<(crate::ArrayKind, crate::ArrayWas)>();
                let lists = k.0.values().map(|was| {
                    std::mem::size_of_val(was.layout.path())
                        + std::mem::size_of_val(was.dims.as_slice())
                });
                k.0.len() * each + lists.sum::<usize>()
            }
            Record::OnlyIn(views) => set(views),
            Record::View(v) => {
                let look = size_of::<(crate::LayerId, crate::LayerLook)>();
                let of = size_of::<crate::ViewThing>();
                v.name.len()
                    + set(&v.hidden_layers)
                    + v.layer_looks.len() * look
                    + set(&v.hidden_things)
                    + v.thing_looks.len() * (of + look)
            }
            Record::Variable(v) => v.name.len() + v.expr.len(),
            Record::Expression(e) => e.len(),
            Record::Room(r) => r.name.len() + r.number.len(),
            Record::Keynote(k) => k.key.len() + k.text.len() + k.group.len(),
            // (A step that draws a model's views again keeps the record there was.)
            Record::Model(m) => m
                .views
                .iter()
                .map(|v| std::mem::size_of_val(v.curves.as_slice()))
                .sum(),
            Record::LegendWords(all) => all.iter().map(|(k, t)| size_of_val(k) + t.len()).sum(),
            Record::SheetMasters(all) => all
                .values()
                .map(|m| {
                    let items = m.template.as_ref().map_or(0, |t| t.items.len());
                    m.name.len()
                        + 8 * (m.guides.x.len() + m.guides.y.len())
                        + items * size_of::<crate::title_template::TemplateItem>()
                })
                .sum(),
            Record::Categories(all) => all
                .values()
                .map(|c| size_of::<(crate::CategoryId, crate::Category)>() + c.name.len())
                .sum(),
            Record::ViewTemplates(all) => all
                .values()
                .map(|t| {
                    let look = size_of::<(crate::LayerId, crate::LayerLook)>();
                    size_of::<(crate::ViewTemplateId, crate::ViewTemplate)>()
                        + t.name.len()
                        + t.hidden_layers.as_ref().map_or(0, set)
                        + t.layer_looks.as_ref().map_or(0, |l| l.len() * look)
                })
                .sum(),
            Record::NamedStyles(all) => all
                .values()
                .map(|s| size_of::<(crate::StyleId, crate::NamedStyle)>() + s.name.len())
                .sum(),
            // (A copy of the whole list is made by a change of one.)
            Record::Issues(list) => list
                .iter()
                .map(|(_, i)| {
                    let text = [&i.rev, &i.date, &i.description, &i.by, &i.to];
                    size_of::<(crate::IssueId, crate::Issue)>()
                        + text.iter().map(|t| t.len()).sum::<usize>()
                })
                .sum(),
            Record::Annotation(a) => match &**a {
                Annotation::Note {
                    text,
                    leaders,
                    style,
                    ..
                } => {
                    text.len()
                        + std::mem::size_of_val(leaders.as_slice())
                        + std::mem::size_of_val(style.runs.as_slice())
                }
                _ => 0,
            },
            _ => 0,
        };
        lists + self.boxed_bytes()
    }

    /// The size of a record kept in a box (the larger kinds, so that a change of a point
    /// isn't as big as a change of a sheet, #372).
    fn boxed_bytes(&self) -> usize {
        use std::mem::size_of_val;
        match self {
            Record::Fill(b) => size_of_val(&**b),
            Record::Annotation(b) => size_of_val(&**b),
            Record::DimNote(b) => size_of_val(&**b),
            Record::Style(b) => size_of_val(&**b),
            Record::Project(b) => size_of_val(&**b),
            Record::Sheet(b) => size_of_val(&**b),
            Record::View(b) => size_of_val(&**b),
            Record::Block(b) => size_of_val(&**b),
            Record::Underlay(b) => size_of_val(&**b),
            Record::Text(b) => size_of_val(&**b),
            Record::Wall(b) => size_of_val(&**b),
            Record::Opening(b) => size_of_val(&**b),
            Record::Offset(b) => size_of_val(&**b),
            Record::Sweep(b) => size_of_val(&**b),
            Record::Array(b) => size_of_val(&**b),
            Record::ArrayKinds(b) => size_of_val(&**b),
            Record::LinkedView(b) => size_of_val(&**b),
            Record::Link(b) => size_of_val(&**b),
            _ => 0,
        }
    }
}

/// An estimate of the memory one change of a step holds: the entry and what its records own.
fn change_bytes(before: &Option<Record>, after: &Option<Record>) -> usize {
    std::mem::size_of::<(Key, Option<Record>, Option<Record>)>()
        + before.as_ref().map_or(0, Record::heap_bytes)
        + after.as_ref().map_or(0, Record::heap_bytes)
}

/// What an open transaction has touched: the pre-image of each key it touched, as it was
/// when the transaction began ([`Document::begin`]). After [`Document::reopen`] the step
/// reopened is its lower layer: each of that step's keys counts as touched, with that step's
/// before, without being copied in, and is only looked at again at commit if touched since.
/// Every lookup goes through both layers, so none can miss one.
#[derive(Clone, Debug, Default)]
pub(super) struct Journal {
    /// Keys first touched since the transaction began (or was reopened), and their
    /// pre-images. None of them is in `lower`.
    open: HashMap<Key, Option<Record>, crate::IdBuild>,
    /// The step reopened: its changes, sorted by key (before and after).
    lower: Vec<(Key, Option<Record>, Option<Record>)>,
    /// Keys of `lower` touched again since the reopen.
    retouched: std::collections::HashSet<Key>,
}

impl Journal {
    /// The step `tx` reopened: its keys touched, with its befores.
    fn reopened(tx: Transaction) -> Self {
        Self {
            lower: tx.changes,
            ..Self::default()
        }
    }

    fn in_lower(&self, key: &Key) -> Option<&(Key, Option<Record>, Option<Record>)> {
        self.lower
            .binary_search_by(|(k, ..)| k.cmp(key))
            .ok()
            .map(|i| &self.lower[i])
    }

    /// `key`'s pre-image, if the transaction touched it.
    pub(super) fn get(&self, key: &Key) -> Option<&Option<Record>> {
        self.open
            .get(key)
            .or_else(|| self.in_lower(key).map(|(_, before, _)| before))
    }

    pub(super) fn contains_key(&self, key: &Key) -> bool {
        self.get(key).is_some()
    }

    /// Every key the transaction touched (in no order).
    pub(super) fn keys(&self) -> impl Iterator<Item = &Key> {
        self.open.keys().chain(self.lower.iter().map(|(k, ..)| k))
    }

    /// Every key the transaction touched and its pre-image (in no order).
    pub(super) fn iter(&self) -> impl Iterator<Item = (&Key, &Option<Record>)> {
        self.open
            .iter()
            .chain(self.lower.iter().map(|(k, before, _)| (k, before)))
    }

    /// `key` touched: whether this is its first touch, so its pre-image is to be kept (with
    /// [`keep`](Self::keep)). A key of the reopened step has its pre-image there already.
    fn touch(&mut self, key: Key) -> bool {
        if self.in_lower(&key).is_some() {
            self.retouched.insert(key);
            false
        } else {
            !self.open.contains_key(&key)
        }
    }

    /// `key`'s pre-image, on its first touch.
    fn keep(&mut self, key: Key, before: Option<Record>) {
        self.open.insert(key, before);
    }

    /// Every key touched and its pre-image, for a rollback.
    fn into_befores(self) -> impl Iterator<Item = (Key, Option<Record>)> {
        self.open
            .into_iter()
            .chain(self.lower.into_iter().map(|(k, before, _)| (k, before)))
    }

    /// The changes made, sorted by key: each key touched, with its pre-image and what
    /// `record` reads now, where those differ. A key of the reopened step not touched since
    /// is as that step left it (the document was, when it was reopened), so it keeps that
    /// step's after without reading it again.
    fn changes(
        self,
        record: impl Fn(Key) -> Option<Record>,
    ) -> Vec<(Key, Option<Record>, Option<Record>)> {
        let Self {
            open,
            lower,
            retouched,
        } = self;
        // (Sorted by key alone, then each read in that order: a change is hundreds of bytes,
        // and moving each one at every step of a sort, and again into a merged list, cost
        // most of a big move's commit, #372.)
        let mut open: Vec<(Key, Option<Record>)> = open.into_iter().collect();
        let mut order: Vec<(Key, usize)> = open
            .iter()
            .enumerate()
            .map(|(i, (key, _))| (*key, i))
            .collect();
        order.sort_unstable();
        let mut new = Vec::with_capacity(order.len());
        for (key, i) in order {
            let before = std::mem::take(&mut open[i].1);
            let after = record(key);
            if before != after {
                new.push((key, before, after));
            }
        }
        drop(open);
        if lower.is_empty() {
            return new;
        }
        let lower = lower.into_iter().filter_map(|(key, before, after)| {
            let after = if retouched.contains(&key) {
                record(key)
            } else {
                after
            };
            (before != after).then_some((key, before, after))
        });
        // (Two sorted lists with no key in both: merged in key order.)
        let mut out = Vec::with_capacity(new.len() + lower.size_hint().0);
        let mut new = new.into_iter().peekable();
        for change in lower {
            while new.peek().is_some_and(|(k, ..)| *k < change.0) {
                out.extend(new.next());
            }
            out.push(change);
        }
        out.extend(new);
        out
    }
}

/// A constraint left out when opening a document, and why.
pub type Dropped = (ConstraintId, &'static str);

/// Which step of a [`History`] one is, and as it was when: what tells steps apart between two
/// looks at a history, which labels and counts can't once some are undone and others made.
/// The `id` is the step's own (no other step of any drawing has it) and it keeps it through
/// undo and redo; later steps have higher ones. `grown` goes up when more is merged into it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepMark {
    pub id: u64,
    pub grown: u32,
}

impl StepMark {
    /// A new step's.
    fn fresh() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            grown: 0,
        }
    }
}

/// Something with an id of its own that a step touched (see [`Transaction::touched`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StepThing {
    Entity(EntityId),
    Constraint(ConstraintId),
    Variable(VariableId),
    Wall(WallId),
    Opening(OpeningId),
    Fill(FillId),
    Text(TextId),
    Copy(InstanceId),
    Array(ArrayId),
    Block(BlockId),
    Group(GroupId),
    Annotation(AnnotationId),
    Layer(LayerId),
    Sheet(SheetId),
    View(ViewId),
}

/// Whether a [`StepThing`] was there before a step, and after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepTouch {
    pub thing: StepThing,
    pub before: bool,
    pub after: bool,
    /// It is (or was) a point.
    pub point: bool,
}

/// One undoable step: the before and after state of everything it touched.
#[derive(Clone)]
pub struct Transaction {
    pub label: String,
    changes: Vec<(Key, Option<Record>, Option<Record>)>,
    /// [`bytes`](Self::bytes), counted once when it is committed and kept up to date when
    /// changes are merged into it, so the history never has to walk its steps to know it.
    bytes: usize,
    /// Given by the [`History`] it is pushed to (until then, the default).
    mark: StepMark,
}

/// Without its mark, as it is compared: the same edit made twice reads the same.
impl std::fmt::Debug for Transaction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transaction")
            .field("label", &self.label)
            .field("changes", &self.changes)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

/// The same changes under the same label, whichever steps they are.
impl PartialEq for Transaction {
    fn eq(&self, other: &Self) -> bool {
        self.label == other.label && self.changes == other.changes && self.bytes == other.bytes
    }
}

impl Transaction {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// An estimate of the memory the step holds, from its records' sizes.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Which step it is, once in a [`History`].
    pub fn mark(&self) -> StepMark {
        self.mark
    }

    /// The things with ids of their own it added, changed or removed. What belongs to one (a
    /// dimension's place or expression) is a change to it; settings of the whole drawing are
    /// left out. A thing can come more than once.
    pub fn touched(&self) -> impl Iterator<Item = StepTouch> + '_ {
        self.changes.iter().filter_map(|(key, before, after)| {
            let (thing, own) = match *key {
                Key::Entity(id) => (StepThing::Entity(id), true),
                Key::Constraint(id) => (StepThing::Constraint(id), true),
                Key::Placement(id)
                | Key::ExtensionStarts(id)
                | Key::LabelSpot(id)
                | Key::Driven(id)
                | Key::Expression(id)
                | Key::DimNote(id) => (StepThing::Constraint(id), false),
                Key::Variable(id) => (StepThing::Variable(id), true),
                Key::Wall(id) => (StepThing::Wall(id), true),
                Key::Opening(id) => (StepThing::Opening(id), true),
                Key::Fill(id) => (StepThing::Fill(id), true),
                Key::Text(id) => (StepThing::Text(id), true),
                Key::Instance(id) => (StepThing::Copy(id), true),
                Key::Array(id) => (StepThing::Array(id), true),
                Key::Block(id) => (StepThing::Block(id), true),
                Key::Group(id) => (StepThing::Group(id), true),
                Key::Annotation(id) => (StepThing::Annotation(id), true),
                Key::Layer(id) => (StepThing::Layer(id), true),
                Key::Sheet(id) => (StepThing::Sheet(id), true),
                Key::View(id) => (StepThing::View(id), true),
                _ => return None,
            };
            let point =
                |r: &Option<Record>| matches!(r, Some(Record::Entity(e)) if e.kind.is_point());
            Some(StepTouch {
                thing,
                before: !own || before.is_some(),
                after: !own || after.is_some(),
                point: point(before) || point(after),
            })
        })
    }

    /// Whether it changed anything that neither [`touched`](Self::touched) nor
    /// [`touches_settings`](Self::touches_settings) tells of: rooms, offsets, sweeps, options,
    /// underlays, how an annotation is shown… (Not what only goes with something told of: a
    /// run of curves, an array's kinds, a pattern or a font brought in.)
    pub fn touches_other(&self) -> bool {
        self.changes.iter().any(|(key, ..)| {
            matches!(
                key,
                Key::Variant(_)
                    | Key::Measurement(_)
                    | Key::ShownWhen(_)
                    | Key::Shown(_)
                    | Key::OnlyIn(_)
                    | Key::Style(_)
                    | Key::Room(_)
                    | Key::Keynote(_)
                    | Key::Model(_)
                    | Key::Underlay(_)
                    | Key::PropertyDim(_)
                    | Key::Offset(_)
                    | Key::Sweep(_)
                    | Key::LinkedView(_)
                    | Key::Link(_)
            )
        })
    }

    /// Whether it says which layer is current.
    pub fn sets_current_layer(&self) -> bool {
        (self.changes.iter()).any(|(key, ..)| *key == Key::CurrentLayer)
    }

    /// Whether it changed settings of the whole drawing (its units, scale, rules, styles, title
    /// block fields…), which [`touched`](Self::touched) leaves out.
    pub fn touches_settings(&self) -> bool {
        self.changes.iter().any(|(key, ..)| {
            matches!(
                key,
                Key::Units
                    | Key::Draft
                    | Key::Rules
                    | Key::CurrentLayer
                    | Key::WallHeight
                    | Key::Project
                    | Key::Issues
                    | Key::NamedStyles
                    | Key::ViewTemplates
                    | Key::Categories
                    | Key::SheetMasters
                    | Key::LegendWords
                    | Key::Logo
            )
        })
    }

    /// What the walls, openings, offsets, arrays and sweeps it touched had generated, before
    /// it and after: see [`Document::generated_things`], which has only what is there now.
    pub fn generated(&self) -> HashSet<StepThing> {
        let mut out = HashSet::new();
        for (_, before, after) in &self.changes {
            for record in [before, after].into_iter().flatten() {
                match record {
                    Record::Wall(w) => wall_made(w, &mut out),
                    Record::Array(a) => array_made(a, &mut out),
                    Record::Opening(o) => out.extend(o.made.entities().map(StepThing::Entity)),
                    Record::Offset(o) => out.extend(o.made.entities().map(StepThing::Entity)),
                    Record::Sweep(s) => out.extend(s.made.entities().map(StepThing::Entity)),
                    _ => {}
                }
            }
        }
        out
    }

    /// The points that the curves it changed or removed were on before it.
    pub fn points_of_curves_before(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.changes
            .iter()
            .filter_map(|(_, before, _)| match before {
                Some(Record::Entity(e)) if !e.kind.is_point() => Some(e.kind.points()),
                _ => None,
            })
            .flatten()
    }

    /// The entities it added or changed (not those it removed).
    pub fn entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.changes
            .iter()
            .filter_map(|(key, _, after)| match (key, after) {
                (Key::Entity(id), Some(_)) => Some(*id),
                _ => None,
            })
    }
}

fn wall_made(w: &Wall, out: &mut HashSet<StepThing>) {
    out.extend(w.made.entities().map(StepThing::Entity));
    out.extend(w.made.fills.values().copied().map(StepThing::Fill));
}

fn array_made(a: &Array, out: &mut HashSet<StepThing>) {
    out.extend(a.made.entities().map(StepThing::Entity));
    out.extend(a.made.fills.values().copied().map(StepThing::Fill));
    out.extend(a.made.blocks.values().copied().map(StepThing::Copy));
}

impl Document {
    /// Everything walls, openings, offsets, arrays and sweeps generate: their
    /// [entities](Self::generated_entities), walls' fills, and arrays' fills and block copies.
    pub fn generated_things(&self) -> HashSet<StepThing> {
        let mut out: HashSet<_> = (self.generated_entities().into_iter())
            .map(StepThing::Entity)
            .collect();
        self.walls.values().for_each(|w| wall_made(w, &mut out));
        self.arrays.values().for_each(|a| array_made(a, &mut out));
        out
    }

    /// Whether `thing` is in the drawing.
    pub fn has_thing(&self, thing: StepThing) -> bool {
        match thing {
            StepThing::Entity(id) => self.entities.contains_key(&id),
            StepThing::Constraint(id) => self.constraints.contains_key(&id),
            StepThing::Variable(id) => self.variables.contains_key(&id),
            StepThing::Wall(id) => self.walls.contains_key(&id),
            StepThing::Opening(id) => self.openings.contains_key(&id),
            StepThing::Fill(id) => self.fills.contains_key(&id),
            StepThing::Text(id) => self.texts.contains_key(&id),
            StepThing::Copy(id) => self.instances.contains_key(&id),
            StepThing::Array(id) => self.arrays.contains_key(&id),
            StepThing::Block(id) => self.blocks.contains_key(&id),
            StepThing::Group(id) => self.groups.contains_key(&id),
            StepThing::Annotation(id) => self.annotations.contains_key(&id),
            StepThing::Layer(id) => self.layers.contains_key(&id),
            StepThing::Sheet(id) => self.sheets.contains_key(&id),
            StepThing::View(id) => self.views.contains_key(&id),
        }
    }

    /// Start recording changes. Nested calls are ignored; the outer transaction wins.
    pub fn begin(&mut self) {
        if self.journal.is_none() {
            self.journal = Some(Journal::default());
            self.transaction_serial += 1;
            self.begun_at = self.revision;
        }
    }

    /// The revision when the open (or last) transaction began: what a cache made then was
    /// made of, before any of the transaction's changes.
    pub fn revision_at_begin(&self) -> u64 {
        self.begun_at
    }

    /// Which transaction is open (or was last): a new number for each [`begin`](Self::begin)
    /// that opens one.
    pub fn transaction_serial(&self) -> u64 {
        self.transaction_serial
    }

    pub fn in_transaction(&self) -> bool {
        self.journal.is_some()
    }

    /// True if curve `id` was deleted, or given other points or another kind (split, trimmed,
    /// extended), in the open transaction.
    pub fn reshaped_in_transaction(&self, id: EntityId) -> bool {
        let Some(journal) = &self.journal else {
            return false;
        };
        match journal.get(&Key::Entity(id)) {
            Some(Some(Record::Entity(before))) => self
                .entities
                .get(&id)
                .is_none_or(|now| now.kind != before.kind),
            _ => false,
        }
    }

    /// Whether the open transaction moved or resized geometry and did nothing else to it: nothing
    /// was added, deleted, reshaped or put on another layer, and no relation, dimension or
    /// variable changed. What walls, offsets and arrays make doesn't count.
    pub fn only_moved_in_transaction(&self) -> bool {
        let Some(journal) = &self.journal else {
            return false;
        };
        let generated = self.generated_entities();
        let same = |a: EntityKind, b: EntityKind| match (a, b) {
            (EntityKind::Point(_), EntityKind::Point(_)) => true,
            (EntityKind::Circle { center: a, .. }, EntityKind::Circle { center: b, .. }) => a == b,
            (a, b) => a == b,
        };
        !self.restored
            && journal.iter().all(|(key, before)| match key {
                Key::Entity(id) if !generated.contains(id) => {
                    let now = self.entities.get(id);
                    matches!((before, now), (Some(Record::Entity(was)), Some(now))
                        if same(was.kind, now.kind) && was.layer == now.layer)
                }
                Key::Constraint(_) | Key::Driven(_) | Key::Variable(_) | Key::Layer(_) => false,
                _ => true,
            })
    }

    /// True if the open transaction touched entity `id` (moved, reshaped, restyled, added or
    /// deleted it).
    pub fn touched_in_transaction(&self, id: EntityId) -> bool {
        self.journal
            .as_ref()
            .is_some_and(|j| j.contains_key(&Key::Entity(id)))
    }

    /// Something [held](Self::held_entities), on a locked layer or a constant, that the open
    /// transaction moved, resized or reshaped, if any.
    /// What walls, openings and offsets make doesn't count (it follows what it is made from)
    /// unless it is a constant,
    /// nor does what was added, deleted or put on the layer in the transaction, nor a curve
    /// turned end for end. Nor does anything on a layer the transaction locked or unlocked,
    /// or in one that restored a saved state of the drawing.
    pub fn held_moved_in_transaction(&self) -> Option<EntityId> {
        self.moved_in_transaction(true)
    }

    /// [`held_moved_in_transaction`](Self::held_moved_in_transaction) but for the links'
    /// guides, whatever layer they are on: once they have followed their sources, whether
    /// anything on a locked layer was taken along.
    pub fn locked_moved_in_transaction(&self) -> Option<EntityId> {
        self.moved_in_transaction(false)
    }

    fn moved_in_transaction(&self, guides_too: bool) -> Option<EntityId> {
        let journal = self.journal.as_ref()?;
        if self.restored || (!self.has_constants() && !self.layers.values().any(|l| l.locked)) {
            return None;
        }
        let locked = |id: LayerId| {
            self.layers.get(&id).is_some_and(|l| l.locked)
                && match journal.get(&Key::Layer(id)) {
                    Some(Some(Record::Layer(was))) => was.locked,
                    Some(_) => false,
                    None => true,
                }
        };
        let mut constants = self.constants();
        let mut guides = BTreeSet::new();
        if !guides_too {
            guides = std::mem::take(&mut constants);
        }
        let touched = |id: EntityId| journal.contains_key(&Key::Entity(id));
        let now = |id: EntityId| self.entities.get(&id).copied();
        let before = |id: EntityId| {
            if touched(id) {
                self.entity_before_transaction(id)
            } else {
                now(id)
            }
        };
        // Its points' places, in order, and a circle's radius.
        let shape = |e: &Entity, at: &dyn Fn(EntityId) -> Option<Entity>| -> Vec<DVec2> {
            match e.kind {
                EntityKind::Point(p) => vec![p],
                kind => kind
                    .points()
                    .filter_map(|p| match at(p)?.kind {
                        EntityKind::Point(p) => Some(p),
                        _ => None,
                    })
                    .chain(match kind {
                        EntityKind::Circle { radius, .. } => Some(DVec2::new(radius, 0.0)),
                        _ => None,
                    })
                    .collect(),
            }
        };
        let same = |a: &[DVec2], b: &[DVec2]| {
            let near = |(p, q): (&DVec2, &DVec2)| {
                crate::tolerance::one_place(p.x, q.x) && crate::tolerance::one_place(p.y, q.y)
            };
            a.len() == b.len()
                && (a.iter().zip(b).all(near) || a.iter().zip(b.iter().rev()).all(near))
        };
        let mut moved = self.entities.iter().filter(|(id, e)| {
            !guides.contains(*id)
                && (locked(e.layer) || constants.contains(*id))
                && (touched(**id) || e.kind.points().any(touched))
                && before(**id).is_some_and(|was| {
                    (was.layer == e.layer || constants.contains(*id))
                        && !same(&shape(&was, &before), &shape(e, &now))
                })
        });
        let (&first, _) = moved.next()?;
        let generated = self.generated_entities();
        std::iter::once(first)
            .chain(moved.map(|(id, _)| *id))
            .find(|id| constants.contains(id) || !generated.contains(id))
    }

    /// What the open transaction may have given a solve something to do with: the entities it
    /// touched, and those of the relations and dimensions it touched, as they were and as they
    /// are. None where that is anything at all: a layer changed (what is locked is held), or a
    /// saved state of the drawing was restored.
    pub fn solve_reach_in_transaction(&self) -> Option<std::collections::HashSet<EntityId>> {
        let mut out = std::collections::HashSet::new();
        let Some(journal) = &self.journal else {
            return Some(out);
        };
        if self.restored {
            return None;
        }
        for (key, before) in journal.iter() {
            match key {
                Key::Entity(id) => {
                    out.insert(*id);
                }
                Key::Layer(_) => return None,
                Key::Constraint(id) | Key::Driven(id) => {
                    if let Some(Record::Constraint(c)) = before {
                        out.extend(c.entities());
                    }
                    out.extend(
                        self.constraints
                            .get(id)
                            .into_iter()
                            .flat_map(|c| c.entities()),
                    );
                }
                _ => {}
            }
        }
        Some(out)
    }

    /// The relations and dimensions the open transaction added or changed (sorted).
    pub fn constraints_touched_in_transaction(&self) -> Vec<ConstraintId> {
        let keys = self.journal.iter().flat_map(|j| j.keys());
        let mut ids: Vec<ConstraintId> = keys
            .filter_map(|key| match key {
                Key::Constraint(id) | Key::Driven(id) => Some(*id),
                _ => None,
            })
            .filter(|id| self.constraints.contains_key(id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Whether the open transaction added, changed or removed a wall, an opening or a path: what
    /// walls make may be made again.
    pub fn walls_touched_in_transaction(&self) -> bool {
        let keys = self.journal.iter().flat_map(|j| j.keys());
        let mut keys = keys.filter(|k| matches!(k, Key::Wall(_) | Key::Opening(_) | Key::Path(_)));
        keys.next().is_some()
    }

    /// Whether the open transaction restored a saved state of the drawing (a whole-sketch
    /// option).
    pub fn restored_in_transaction(&self) -> bool {
        self.restored
    }

    /// The open transaction [replays](Self::replay) one that
    /// [restored](Self::restored_in_transaction) a saved state.
    pub fn replays_a_restore(&mut self) {
        self.restored = self.journal.is_some();
    }

    /// The entities the open transaction touched (sorted).
    pub fn entities_touched_in_transaction(&self) -> Vec<EntityId> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut ids: Vec<EntityId> = journal
            .keys()
            .filter_map(|k| match k {
                Key::Entity(id) => Some(*id),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Every entity the open transaction touched, in id order, each as it was when the
    /// transaction began (None: made in it): [`entities_touched_in_transaction`] with
    /// [`entity_before_transaction`] of each, in one pass (#253: a drag of a big drawing asks
    /// for all of them every frame).
    ///
    /// [`entities_touched_in_transaction`]: Self::entities_touched_in_transaction
    /// [`entity_before_transaction`]: Self::entity_before_transaction
    pub fn entities_before_in_transaction(&self) -> Vec<(EntityId, Option<&Entity>)> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut out: Vec<(EntityId, Option<&Entity>)> = journal
            .iter()
            .filter_map(|(k, before)| match (k, before) {
                (Key::Entity(id), Some(Record::Entity(e))) => Some((*id, Some(e))),
                (Key::Entity(id), _) => Some((*id, None)),
                _ => None,
            })
            .collect();
        out.sort_unstable_by_key(|(id, _)| *id);
        out
    }

    /// The walls the open transaction added, changed or removed, and the paths it touched
    /// (sorted).
    pub fn walls_and_paths_touched_in_transaction(&self) -> (Vec<WallId>, Vec<PathId>) {
        let Some(journal) = &self.journal else {
            return (Vec::new(), Vec::new());
        };
        let (mut walls, mut paths) = (Vec::new(), Vec::new());
        for k in journal.keys() {
            match k {
                Key::Wall(id) => walls.push(*id),
                Key::Path(id) => paths.push(*id),
                _ => {}
            }
        }
        walls.sort_unstable();
        paths.sort_unstable();
        (walls, paths)
    }

    /// True if the open transaction changed openings and nothing else but what walls and
    /// openings make: an opening placed, resized, slid, flipped, moved to a layer or
    /// deleted, with its symbol and its wall's faces and jambs following. Nothing a solve
    /// sees changed (no free geometry, relation or variable; no wall's centreline or record
    /// beyond what it made).
    pub fn only_openings_touched_in_transaction(&self) -> bool {
        let Some(journal) = &self.journal else {
            return false;
        };
        let keys: Vec<&Key> = journal.keys().collect();
        if !keys.iter().any(|k| matches!(k, Key::Opening(_))) {
            return false;
        }
        // What walls and openings made, before the transaction and now.
        let mut made = self.generated_entities();
        for k in &keys {
            match k {
                Key::Wall(w) => made.extend(
                    self.wall_before_transaction(*w)
                        .into_iter()
                        .flat_map(|w| w.made.entities().collect::<Vec<_>>()),
                ),
                Key::Opening(o) => made.extend(
                    self.opening_before_transaction(*o)
                        .into_iter()
                        .flat_map(|o| o.made.entities().collect::<Vec<_>>()),
                ),
                _ => {}
            }
        }
        let record = |w: Option<Wall>| {
            w.map(|w| Wall {
                made: Default::default(),
                ..w
            })
        };
        keys.iter().all(|k| match k {
            Key::Opening(_) => true,
            Key::Entity(id) => made.contains(id),
            Key::Wall(w) => {
                record(self.wall_before_transaction(*w)) == record(self.walls.get(w).cloned())
            }
            // (A tag's leader follows its opening; no solve sees a sheet.)
            Key::Sheet(_) => true,
            _ => false,
        })
    }

    /// The openings the open transaction added, changed or removed (sorted).
    pub fn openings_touched_in_transaction(&self) -> Vec<OpeningId> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut out: Vec<OpeningId> = journal
            .keys()
            .filter_map(|k| match k {
                Key::Opening(id) => Some(*id),
                _ => None,
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// Opening `id` as it was when the open transaction began.
    pub fn opening_before_transaction(&self, id: OpeningId) -> Option<Opening> {
        match self.journal.as_ref().and_then(|j| j.get(&Key::Opening(id))) {
            Some(Some(Record::Opening(o))) => Some((**o).clone()),
            Some(_) => None,
            None => self.openings.get(&id).cloned(),
        }
    }

    /// Wall `id` as it was when the open transaction began (see
    /// [`entity_before_transaction`](Self::entity_before_transaction)).
    pub fn wall_before_transaction(&self, id: WallId) -> Option<Wall> {
        match self.journal.as_ref().and_then(|j| j.get(&Key::Wall(id))) {
            Some(Some(Record::Wall(w))) => Some((**w).clone()),
            Some(_) => None,
            None => self.walls.get(&id).cloned(),
        }
    }

    /// Path `id` as it was when the open transaction began.
    pub fn path_before_transaction(&self, id: PathId) -> Option<Path> {
        match self.journal.as_ref().and_then(|j| j.get(&Key::Path(id))) {
            Some(Some(Record::Path(p))) => Some(p.clone()),
            Some(_) => None,
            None => self.paths.get(&id).cloned(),
        }
    }

    /// True if path `id` was added in the open transaction.
    pub fn path_created_in_transaction(&self, id: PathId) -> bool {
        self.journal
            .as_ref()
            .is_some_and(|j| matches!(j.get(&Key::Path(id)), Some(None)))
    }

    /// True if fill `id` was added in the open transaction.
    pub fn fill_created_in_transaction(&self, id: FillId) -> bool {
        self.journal
            .as_ref()
            .is_some_and(|j| matches!(j.get(&Key::Fill(id)), Some(None)))
    }

    /// Block copies added in the open transaction (that still exist).
    pub fn instances_created_in_transaction(&self) -> Vec<InstanceId> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut ids: Vec<InstanceId> = journal
            .iter()
            .filter_map(|(key, before)| match (key, before) {
                (Key::Instance(id), None) if self.instances.contains_key(id) => Some(*id),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Texts added in the open transaction (that still exist).
    pub fn texts_created_in_transaction(&self) -> Vec<TextId> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut ids: Vec<TextId> = journal
            .iter()
            .filter_map(|(key, before)| match (key, before) {
                (Key::Text(id), None) if self.texts.contains_key(id) => Some(*id),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Entity `id` as it was when the open transaction began (as it is now outside one, or
    /// if the transaction hasn't touched it). None if it didn't exist then.
    pub fn entity_before_transaction(&self, id: EntityId) -> Option<Entity> {
        match self.journal.as_ref().and_then(|j| j.get(&Key::Entity(id))) {
            Some(Some(Record::Entity(e))) => Some(*e),
            Some(_) => None,
            None => self.entities.get(&id).copied(),
        }
    }

    /// The shape entity `id` had when the open transaction began (see
    /// [`entity_before_transaction`](Self::entity_before_transaction)).
    pub fn shape_before_transaction(&self, id: EntityId) -> Option<Shape> {
        let before = |id| self.entity_before_transaction(id).map(|e| e.kind);
        super::shape_by(before(id)?, |p| match before(p)? {
            EntityKind::Point(at) => Some(at),
            _ => None,
        })
    }

    /// Fill `id` as it was when the open transaction began (see
    /// [`entity_before_transaction`](Self::entity_before_transaction)).
    pub fn fill_before_transaction(&self, id: FillId) -> Option<Fill> {
        match self.journal.as_ref().and_then(|j| j.get(&Key::Fill(id))) {
            Some(Some(Record::Fill(f))) => Some((**f).clone()),
            Some(_) => None,
            None => self.fills.get(&id).cloned(),
        }
    }

    /// Whether relation or dimension `id` was there before the open transaction.
    pub fn constraint_was_before_transaction(&self, id: ConstraintId) -> bool {
        match self
            .journal
            .as_ref()
            .and_then(|j| j.get(&Key::Constraint(id)))
        {
            Some(was) => was.is_some(),
            None => self.constraints.contains_key(&id),
        }
    }

    /// Entities created in the open transaction (that still exist).
    pub fn created_in_transaction(&self) -> Vec<EntityId> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut ids: Vec<EntityId> = journal
            .iter()
            .filter_map(|(key, before)| match (key, before) {
                (Key::Entity(id), None) if self.entities.contains_key(id) => Some(*id),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Finish recording and return the changes made since [`begin`](Self::begin).
    pub fn commit(&mut self, label: impl Into<String>) -> Transaction {
        // New curves join their figures in their own step (not curves a restore put back).
        if self.journal.is_some() && !std::mem::take(&mut self.restored) {
            self.figure_new_curves();
            self.settle_tags();
            self.settle_ports();
        }
        self.restored = false;
        self.unfigured_pieces.clear();
        let journal = self.journal.take().unwrap_or_default();
        let changes = journal.changes(|key| self.record(key));
        let bytes = changes.iter().map(|(_, b, a)| change_bytes(b, a)).sum();
        Transaction {
            label: label.into(),
            changes,
            bytes,
            mark: StepMark::default(),
        }
    }

    /// Open a transaction again on `tx`, the one just committed, as if it were still open:
    /// the document must be as `tx` left it. What is changed now and then committed comes
    /// out as one step with it (an edit's fills followed after it was committed). `tx`'s
    /// changes aren't copied into the journal: they are its lower layer (see [`Journal`]).
    pub fn reopen(&mut self, tx: Transaction) {
        debug_assert!(self.journal.is_none(), "a transaction is open");
        #[cfg(debug_assertions)]
        for (key, _, after) in &tx.changes {
            assert!(
                self.record(*key) == *after,
                "reopened over a document not as the step left it: {key:?}"
            );
        }
        self.keep_figures_of(&tx);
        self.begin();
        self.journal = Some(Journal::reopened(tx));
    }

    /// The curves `tx` made in no figure stay in none when it is committed again (reopened
    /// or replayed): its first commit already gave its curves their figures, or left them
    /// out on purpose (a restore, the pieces of a curve in no figure).
    fn keep_figures_of(&mut self, tx: &Transaction) {
        for (key, before, after) in &tx.changes {
            if let (Key::Entity(id), None, Some(Record::Entity(e))) = (key, before, after)
                && e.figure.is_none()
            {
                self.unfigured_pieces.push(*id);
            }
        }
    }

    /// Make `tx`'s changes again inside the open transaction, over the document as it is now:
    /// each is recorded as a change from what it finds.
    pub fn replay(&mut self, tx: &Transaction) {
        self.keep_figures_of(tx);
        // (What arrays have made meanwhile: `tx`'s records of them don't name it.)
        let arrays: Vec<(crate::ArrayId, crate::ArrayMade)> = (tx.changes.iter())
            .filter_map(|(key, ..)| match key {
                Key::Array(id) => Some((*id, self.arrays.get(id)?.made.clone())),
                _ => None,
            })
            .collect();
        for (key, _, after) in &tx.changes {
            self.record_touch(*key);
            self.restore(*key, after.clone());
        }
        self.structure = next_structure();
        self.make_up = self.structure;
        for (id, made) in arrays {
            self.keep_made_between(id, &made);
        }
    }

    /// After a [`replay`](Self::replay) over a drawing where array `id` had made `made`: the
    /// fills and paths it made after the replayed edit was first done, which the record that
    /// edit left doesn't name, are its again, or go if the edit made its own or took what
    /// they fill. Those of copies the edit detached stay, as plain ones.
    fn keep_made_between(&mut self, id: crate::ArrayId, made: &crate::ArrayMade) {
        let mut array = self.arrays.get(&id).cloned();
        let copies: BTreeSet<EntityId> = (array.iter())
            .flat_map(|a| a.made.curves.values().copied())
            .collect();
        for (key, fill) in &made.fills {
            let Some(f) = self.fills.get(fill) else {
                continue;
            };
            let named = |a: &crate::Array| a.made.fills.values().any(|x| x == fill);
            if array.as_ref().is_some_and(named) {
                continue;
            }
            if !f.boundary.iter().all(|c| self.entities.contains_key(c)) {
                self.remove_fill(*fill);
            } else if let Some(a) = &mut array
                && f.boundary.iter().all(|c| copies.contains(c))
            {
                if a.made.fills.contains_key(key) {
                    self.remove_fill(*fill);
                } else {
                    a.made.fills.insert(*key, *fill);
                }
            }
        }
        for (key, path) in &made.paths {
            let Some(p) = self.paths.get(path) else {
                continue;
            };
            let named = |a: &crate::Array| a.made.paths.values().any(|x| x == path);
            if array.as_ref().is_some_and(named) {
                continue;
            }
            if !p.curves.iter().all(|c| self.entities.contains_key(c)) {
                self.remove_path(*path);
            } else if let Some(a) = &mut array
                && p.curves.iter().all(|c| copies.contains(c))
            {
                if a.made.paths.contains_key(key) {
                    self.remove_path(*path);
                } else {
                    a.made.paths.insert(*key, *path);
                }
            }
        }
        if let Some(a) = array {
            let _ = self.set_array(id, a);
        }
    }

    /// Abandon the open transaction, restoring every touched entity.
    pub fn rollback(&mut self) {
        self.restored = false;
        self.unfigured_pieces.clear();
        if let Some(journal) = self.journal.take() {
            for (key, before) in journal.into_befores() {
                self.restore(key, before);
            }
            self.revision += 1;
            self.structure = next_structure();
            self.make_up = self.structure;
        }
    }

    pub(super) fn record(&self, key: Key) -> Option<Record> {
        match key {
            Key::Entity(id) => self.entities.get(&id).copied().map(Record::Entity),
            Key::Constraint(id) => self.constraints.get(&id).copied().map(Record::Constraint),
            Key::Placement(id) => self.placements.get(&id).copied().map(Record::Placement),
            Key::ExtensionStarts(id) => self
                .extension_starts
                .get(&id)
                .copied()
                .map(Record::ExtensionStarts),
            Key::LabelSpot(id) => self.label_spots.get(&id).copied().map(Record::LabelSpot),
            Key::Driven(id) => self.driven.contains(&id).then_some(Record::Driven),
            Key::Variable(id) => self.variables.get(&id).cloned().map(Record::Variable),
            Key::Expression(id) => self.expressions.get(&id).cloned().map(Record::Expression),
            Key::Variant(id) => self.variants.get(&id).cloned().map(Record::Variant),
            Key::Measurement(id) => self.measurements.get(&id).copied().map(Record::Measurement),
            Key::Units => Some(Record::Units(self.units)),
            Key::Layer(id) => self.layers.get(&id).cloned().map(Record::Layer),
            Key::CurrentLayer => Some(Record::CurrentLayer(self.current_layer)),
            Key::Fill(id) => self.fills.get(&id).cloned().map(Box::new).map(Record::Fill),
            Key::Annotation(id) => self
                .annotations
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Annotation),
            Key::DimNote(id) => self
                .dim_notes
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::DimNote),
            Key::ShownWhen(id) => self.shown_when.get(&id).copied().map(Record::ShownWhen),
            Key::Shown(r) => self.shown.get(&r).copied().map(Record::Shown),
            Key::OnlyIn(r) => self.only_in.get(&r).cloned().map(Record::OnlyIn),
            Key::Style(r) => self
                .styles
                .get(&r)
                .copied()
                .map(Box::new)
                .map(Record::Style),
            Key::Draft => Some(Record::Draft(self.draft)),
            Key::Patterns => Some(Record::Patterns(self.patterns.clone())),
            Key::Logo => Some(Record::Logo(self.logo.clone())),
            Key::Rules => Some(Record::Rules(self.rules)),
            Key::WallHeight => self.wall_height.clone().map(Record::WallHeight),
            Key::Project => Some(Record::Project(Box::new(self.project.clone()))),
            Key::Issues => Some(Record::Issues(self.issues.clone())),
            Key::LegendWords => Some(Record::LegendWords(self.legend_words.clone())),
            Key::NamedStyles => Some(Record::NamedStyles(self.named_styles.clone())),
            Key::ViewTemplates => Some(Record::ViewTemplates(self.view_templates.clone())),
            Key::Categories => Some(Record::Categories(self.categories.clone())),
            Key::SheetMasters => Some(Record::SheetMasters(self.sheet_masters.clone())),
            Key::Room(id) => self.rooms.get(&id).cloned().map(Box::new).map(Record::Room),
            Key::Model(id) => self.models.get(&id).cloned().map(Record::Model),
            Key::Keynote(id) => {
                let k = self.keynotes.get(&id).cloned();
                k.map(Box::new).map(Record::Keynote)
            }
            Key::Fonts => Some(Record::Fonts(self.fonts.clone())),
            Key::Sheet(id) => self
                .sheets
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Sheet),
            Key::View(id) => self.views.get(&id).cloned().map(Box::new).map(Record::View),
            Key::Group(id) => self.groups.get(&id).cloned().map(Record::Group),
            Key::Path(id) => self.paths.get(&id).cloned().map(Record::Path),
            Key::Block(id) => self
                .blocks
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Block),
            Key::Instance(id) => self.instances.get(&id).copied().map(Record::Instance),
            Key::Underlay(id) => self
                .underlays
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Underlay),
            Key::Text(id) => self.texts.get(&id).cloned().map(Box::new).map(Record::Text),
            Key::Wall(id) => self.walls.get(&id).cloned().map(Box::new).map(Record::Wall),
            Key::PropertyDim(id) => self
                .property_dims
                .get(&id)
                .copied()
                .map(Record::PropertyDim),
            Key::Opening(id) => self
                .openings
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Opening),
            Key::Offset(id) => self
                .offsets
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Offset),
            Key::Sweep(id) => self
                .sweeps
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Sweep),
            Key::Array(id) => self
                .arrays
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::Array),
            Key::ArrayKinds(id) => self
                .array_kinds
                .get(&id)
                .cloned()
                .map(Box::new)
                .map(Record::ArrayKinds),
            Key::LinkedView(id) => self
                .linked_views
                .get(&id)
                .copied()
                .map(Box::new)
                .map(Record::LinkedView),
            Key::Link(id) => self.links.get(id).copied().map(Box::new).map(Record::Link),
        }
    }

    pub(super) fn touch_key(&mut self, key: Key) {
        if !matches!(key, Key::Placement(_)) {
            let fresh = next_structure();
            self.structure = fresh;
            // (A fill's change leaves the make-up apart from fills as it was. The two are
            // only ever compared with themselves, so they can share a fresh value.)
            if !matches!(key, Key::Fill(_)) {
                self.make_up = fresh;
            }
        }
        self.record_touch(key);
    }

    /// Note a change to `key` for the open transaction without changing the structure.
    pub(super) fn record_touch(&mut self, key: Key) {
        self.note_change(key);
        if self.journal.as_mut().is_some_and(|j| j.touch(key)) {
            let before = self.record(key);
            if let Some(journal) = &mut self.journal {
                journal.keep(key, before);
            }
        }
        self.revision += 1;
    }

    /// [`record_touch`](Self::record_touch) after the change was made, with `before`, the
    /// record as it was (what [`record`](Self::record) read then).
    pub(super) fn record_touch_from(&mut self, key: Key, before: Option<Record>) {
        self.note_change(key);
        if self.journal.as_mut().is_some_and(|j| j.touch(key))
            && let Some(journal) = &mut self.journal
        {
            journal.keep(key, before);
        }
        self.revision += 1;
    }

    pub(super) fn touch(&mut self, id: EntityId) {
        self.touch_key(Key::Entity(id));
    }

    /// [`touch`](Self::touch) for geometry that only moves: same entity, same points.
    pub(super) fn touch_moved(&mut self, id: EntityId) {
        self.record_touch(Key::Entity(id));
    }

    pub(super) fn touch_constraint(&mut self, id: ConstraintId) {
        self.touch_key(Key::Constraint(id));
    }

    /// Note a change to `key` for caches that follow entities and layers.
    fn note_change(&mut self, key: Key) {
        match key {
            Key::Entity(id) => {
                self.geometry = next_structure();
                self.changes
                    .note(self.revision, Some(id), self.entities.len());
            }
            Key::Layer(_) => self.changes.note(self.revision, None, self.entities.len()),
            _ => {}
        }
    }

    pub(super) fn restore(&mut self, key: Key, record: Option<Record>) {
        self.note_change(key);
        match (key, record) {
            (Key::Entity(id), Some(Record::Entity(e))) => {
                self.entities.insert(id, e);
            }
            (Key::Entity(id), _) => {
                self.entities.remove(&id);
            }
            (Key::Constraint(id), Some(Record::Constraint(c))) => {
                self.constraints.insert(id, c);
            }
            (Key::Constraint(id), _) => {
                self.constraints.remove(&id);
            }
            (Key::Placement(id), Some(Record::Placement(p))) => {
                self.placements.insert(id, p);
            }
            (Key::Placement(id), _) => {
                self.placements.remove(&id);
            }
            (Key::ExtensionStarts(id), Some(Record::ExtensionStarts(s))) => {
                self.extension_starts.insert(id, s);
            }
            (Key::ExtensionStarts(id), _) => {
                self.extension_starts.remove(&id);
            }
            (Key::LabelSpot(id), Some(Record::LabelSpot(s))) => {
                self.label_spots.insert(id, s);
            }
            (Key::LabelSpot(id), _) => {
                self.label_spots.remove(&id);
            }
            (Key::Driven(id), Some(_)) => {
                self.driven.insert(id);
            }
            (Key::Driven(id), None) => {
                self.driven.remove(&id);
            }
            (Key::Variable(id), Some(Record::Variable(v))) => {
                self.variables.insert(id, v);
            }
            (Key::Variable(id), _) => {
                self.variables.remove(&id);
            }
            (Key::Expression(id), Some(Record::Expression(e))) => {
                self.expressions.insert(id, e);
            }
            (Key::Expression(id), _) => {
                self.expressions.remove(&id);
            }
            (Key::Variant(id), Some(Record::Variant(v))) => {
                self.variants.insert(id, v);
            }
            (Key::Variant(id), _) => {
                self.variants.remove(&id);
            }
            (Key::Measurement(id), Some(Record::Measurement(m))) => {
                self.measurements.insert(id, m);
            }
            (Key::Measurement(id), _) => {
                self.measurements.remove(&id);
            }
            (Key::Units, Some(Record::Units(u))) => self.units = u,
            (Key::Units, _) => {}
            (Key::Layer(id), Some(Record::Layer(l))) => {
                self.layers.insert(id, l);
            }
            (Key::Layer(id), _) => {
                self.layers.remove(&id);
            }
            (Key::CurrentLayer, Some(Record::CurrentLayer(l))) => self.current_layer = l,
            (Key::CurrentLayer, _) => {}
            (Key::Fill(id), Some(Record::Fill(f))) => {
                self.fills.insert(id, *f);
            }
            (Key::Fill(id), _) => {
                self.fills.remove(&id);
            }
            (Key::Annotation(id), Some(Record::Annotation(a))) => {
                self.annotations.insert(id, *a);
            }
            (Key::Annotation(id), _) => {
                self.annotations.remove(&id);
            }
            (Key::DimNote(id), Some(Record::DimNote(n))) => {
                self.dim_notes.insert(id, *n);
            }
            (Key::DimNote(id), _) => {
                self.dim_notes.remove(&id);
            }
            (Key::ShownWhen(id), Some(Record::ShownWhen(s))) => {
                self.shown_when.insert(id, s);
            }
            (Key::ShownWhen(id), _) => {
                self.shown_when.remove(&id);
            }
            (Key::Shown(r), Some(Record::Shown(s))) => {
                self.shown.insert(r, s);
            }
            (Key::Shown(r), _) => {
                self.shown.remove(&r);
            }
            (Key::OnlyIn(r), Some(Record::OnlyIn(v))) => {
                self.only_in.insert(r, v);
            }
            (Key::OnlyIn(r), _) => {
                self.only_in.remove(&r);
            }
            (Key::Style(r), Some(Record::Style(s))) => {
                self.styles.insert(r, *s);
            }
            (Key::Style(r), _) => {
                self.styles.remove(&r);
            }
            (Key::Draft, Some(Record::Draft(d))) => self.draft = d,
            (Key::Draft, _) => {}
            (Key::Patterns, Some(Record::Patterns(p))) => self.patterns = p,
            (Key::Patterns, _) => {}
            (Key::Logo, Some(Record::Logo(l))) => self.logo = l,
            (Key::Logo, _) => {}
            (Key::Rules, Some(Record::Rules(r))) => self.rules = r,
            (Key::Rules, _) => {}
            (Key::WallHeight, Some(Record::WallHeight(h))) => self.wall_height = Some(h),
            (Key::WallHeight, _) => self.wall_height = None,
            (Key::Project, Some(Record::Project(p))) => self.project = *p,
            (Key::Project, _) => {}
            (Key::Issues, Some(Record::Issues(i))) => self.issues = i,
            (Key::Issues, _) => {}
            (Key::LegendWords, Some(Record::LegendWords(w))) => self.legend_words = w,
            (Key::LegendWords, _) => {}
            (Key::NamedStyles, Some(Record::NamedStyles(s))) => self.named_styles = s,
            (Key::NamedStyles, _) => {}
            (Key::ViewTemplates, Some(Record::ViewTemplates(t))) => self.view_templates = t,
            (Key::ViewTemplates, _) => {}
            (Key::Categories, Some(Record::Categories(c))) => self.categories = c,
            (Key::Categories, _) => {}
            (Key::SheetMasters, Some(Record::SheetMasters(m))) => self.sheet_masters = m,
            (Key::SheetMasters, _) => {}
            (Key::Room(id), Some(Record::Room(r))) => {
                self.rooms.insert(id, *r);
            }
            (Key::Room(id), _) => {
                self.rooms.remove(&id);
            }
            (Key::Keynote(id), Some(Record::Keynote(k))) => {
                self.keynotes.insert(id, *k);
            }
            (Key::Keynote(id), _) => {
                self.keynotes.remove(&id);
            }
            (Key::Model(id), Some(Record::Model(m))) => {
                self.models.insert(id, m);
            }
            (Key::Model(id), _) => {
                self.models.remove(&id);
            }
            (Key::Fonts, Some(Record::Fonts(f))) => self.fonts = f,
            (Key::Fonts, _) => {}
            (Key::Text(id), Some(Record::Text(t))) => {
                self.texts.insert(id, *t);
            }
            (Key::Text(id), _) => {
                self.texts.remove(&id);
            }
            (Key::Underlay(id), Some(Record::Underlay(u))) => {
                self.underlays.insert(id, *u);
            }
            (Key::Underlay(id), _) => {
                self.underlays.remove(&id);
            }
            (Key::Sheet(id), Some(Record::Sheet(s))) => {
                self.sheets.insert(id, *s);
            }
            (Key::Sheet(id), _) => {
                self.sheets.remove(&id);
            }
            (Key::View(id), Some(Record::View(v))) => {
                self.views.insert(id, *v);
            }
            (Key::View(id), _) => {
                self.views.remove(&id);
            }
            (Key::Group(id), Some(Record::Group(g))) => {
                self.groups.insert(id, g);
            }
            (Key::Group(id), _) => {
                self.groups.remove(&id);
            }
            (Key::Path(id), Some(Record::Path(p))) => {
                self.paths.insert(id, p);
            }
            (Key::Path(id), _) => {
                self.paths.remove(&id);
            }
            (Key::Block(id), Some(Record::Block(b))) => {
                self.blocks.insert(id, *b);
                self.place_block_refs_of(id);
            }
            (Key::Block(id), _) => {
                self.blocks.remove(&id);
                self.place_block_refs_of(id);
            }
            (Key::Instance(id), Some(Record::Instance(i))) => {
                self.instances.insert(id, i);
                self.place_block_refs(id);
            }
            (Key::Instance(id), _) => {
                self.instances.remove(&id);
                self.place_block_refs(id);
            }
            (Key::Wall(id), Some(Record::Wall(w))) => {
                self.walls.insert(id, *w);
            }
            (Key::Wall(id), _) => {
                self.walls.remove(&id);
            }
            (Key::PropertyDim(id), Some(Record::PropertyDim(d))) => {
                self.property_dims.insert(id, d);
            }
            (Key::PropertyDim(id), _) => {
                self.property_dims.remove(&id);
            }
            (Key::Opening(id), Some(Record::Opening(o))) => {
                self.openings.insert(id, *o);
            }
            (Key::Opening(id), _) => {
                self.openings.remove(&id);
            }
            (Key::Offset(id), Some(Record::Offset(o))) => {
                self.offsets.insert(id, *o);
            }
            (Key::Offset(id), _) => {
                self.offsets.remove(&id);
            }
            (Key::Sweep(id), Some(Record::Sweep(s))) => {
                self.sweeps.insert(id, *s);
            }
            (Key::Sweep(id), _) => {
                self.sweeps.remove(&id);
            }
            (Key::Array(id), Some(Record::Array(a))) => {
                self.arrays.insert(id, *a);
            }
            (Key::Array(id), _) => {
                self.arrays.remove(&id);
            }
            (Key::ArrayKinds(id), Some(Record::ArrayKinds(k))) => {
                self.array_kinds.insert(id, *k);
            }
            (Key::ArrayKinds(id), _) => {
                self.array_kinds.remove(&id);
            }
            (Key::LinkedView(id), Some(Record::LinkedView(v))) => {
                self.linked_views.insert(id, *v);
            }
            (Key::LinkedView(id), _) => {
                self.linked_views.remove(&id);
            }
            (Key::Link(id), Some(Record::Link(l))) => self.links.put(id, Some(*l)),
            (Key::Link(id), _) => self.links.put(id, None),
        }
    }

    pub(super) fn apply(&mut self, tx: &Transaction, forward: bool) {
        for (key, before, after) in &tx.changes {
            self.restore(
                *key,
                if forward {
                    after.clone()
                } else {
                    before.clone()
                },
            );
        }
        self.revision += 1;
        self.structure = next_structure();
        self.make_up = self.structure;
    }

    // ----- Edits -----------------------------------------------------------------------------

    /// Every journal key with content in this document.
    pub(super) fn keys(&self) -> Vec<Key> {
        let mut keys: Vec<Key> = Vec::new();
        keys.extend(self.entities.keys().map(|id| Key::Entity(*id)));
        keys.extend(self.constraints.keys().map(|id| Key::Constraint(*id)));
        keys.extend(self.placements.keys().map(|id| Key::Placement(*id)));
        keys.extend(
            self.extension_starts
                .keys()
                .map(|id| Key::ExtensionStarts(*id)),
        );
        keys.extend(self.label_spots.keys().map(|id| Key::LabelSpot(*id)));
        keys.extend(self.driven.iter().map(|id| Key::Driven(*id)));
        keys.extend(self.variables.keys().map(|id| Key::Variable(*id)));
        keys.extend(self.expressions.keys().map(|id| Key::Expression(*id)));
        keys.extend(self.variants.keys().map(|id| Key::Variant(*id)));
        keys.extend(self.measurements.keys().map(|id| Key::Measurement(*id)));
        keys.push(Key::Units);
        keys.extend(self.layers.keys().map(|id| Key::Layer(*id)));
        keys.push(Key::CurrentLayer);
        keys.extend(self.fills.keys().map(|id| Key::Fill(*id)));
        keys.extend(self.annotations.keys().map(|id| Key::Annotation(*id)));
        keys.extend(self.dim_notes.keys().map(|id| Key::DimNote(*id)));
        keys.extend(self.shown_when.keys().map(|id| Key::ShownWhen(*id)));
        keys.extend(self.shown.keys().map(|r| Key::Shown(*r)));
        keys.extend(self.only_in.keys().map(|r| Key::OnlyIn(*r)));
        keys.extend(self.styles.keys().map(|r| Key::Style(*r)));
        keys.push(Key::Draft);
        keys.push(Key::Patterns);
        keys.push(Key::Logo);
        keys.push(Key::Rules);
        if self.wall_height.is_some() {
            keys.push(Key::WallHeight);
        }
        keys.push(Key::Project);
        keys.push(Key::Issues);
        keys.push(Key::LegendWords);
        keys.push(Key::NamedStyles);
        keys.push(Key::ViewTemplates);
        keys.push(Key::Categories);
        keys.push(Key::SheetMasters);
        keys.extend(self.rooms.keys().map(|id| Key::Room(*id)));
        keys.extend(self.keynotes.keys().map(|id| Key::Keynote(*id)));
        keys.extend(self.models.keys().map(|id| Key::Model(*id)));
        keys.push(Key::Fonts);
        keys.extend(self.sheets.keys().map(|id| Key::Sheet(*id)));
        keys.extend(self.views.keys().map(|id| Key::View(*id)));
        keys.extend(self.groups.keys().map(|id| Key::Group(*id)));
        keys.extend(self.paths.keys().map(|id| Key::Path(*id)));
        keys.extend(self.blocks.keys().map(|id| Key::Block(*id)));
        keys.extend(self.instances.keys().map(|id| Key::Instance(*id)));
        keys.extend(self.underlays.keys().map(|id| Key::Underlay(*id)));
        keys.extend(self.texts.keys().map(|id| Key::Text(*id)));
        keys.extend(self.walls.keys().map(|id| Key::Wall(*id)));
        keys.extend(self.property_dims.keys().map(|id| Key::PropertyDim(*id)));
        keys.extend(self.openings.keys().map(|id| Key::Opening(*id)));
        keys.extend(self.offsets.keys().map(|id| Key::Offset(*id)));
        keys.extend(self.sweeps.keys().map(|id| Key::Sweep(*id)));
        keys.extend(self.arrays.keys().map(|id| Key::Array(*id)));
        keys.extend(self.array_kinds.keys().map(|id| Key::ArrayKinds(*id)));
        keys.extend(self.linked_views.keys().map(|id| Key::LinkedView(*id)));
        keys.extend(self.links.ids().map(Key::Link));
        keys
    }
}

/// Undo/redo stacks of [`Transaction`]s.
#[derive(Clone, Debug)]
pub struct History {
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    /// Steps recorded so far and still steps of their own: unlike the undo stack, which
    /// forgets old ones, this only goes down when steps are squashed together or discarded.
    recorded: u64,
    /// The sum of the undo stack's [`Transaction::bytes`], kept as steps come and go.
    undo_bytes: usize,
    /// The undo stack's byte budget: [`MAX_BYTES`](Self::MAX_BYTES), smaller in tests.
    max_bytes: usize,
    /// The highest [`StepMark::id`] forgotten from the undo stack for room.
    forgotten: u64,
    /// The marks of steps [`take_last`](Self::take_last) took, for
    /// [`put_back`](Self::put_back) to give back (a step reopened meanwhile is committed
    /// without one).
    taken: Vec<StepMark>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            recorded: 0,
            undo_bytes: 0,
            max_bytes: Self::MAX_BYTES,
            forgotten: 0,
            taken: Vec::new(),
        }
    }
}

impl History {
    /// How many steps can be undone; older ones are forgotten, so a long session's history
    /// can't grow without bound.
    pub const MAX_STEPS: usize = 500;

    /// How much memory the steps that can be undone may hold, by their
    /// [`bytes`](Transaction::bytes); past it the oldest are forgotten, as past
    /// [`MAX_STEPS`](Self::MAX_STEPS), when a step is [pushed](Self::push). An ordinary
    /// step is a few hundred bytes to some kilobytes (each change a few hundred), so this
    /// binds only where steps change on the order of 100k records: the import of a big file,
    /// or an edit of all of it. The newest step is never forgotten for its size, so such a
    /// step stays undoable until another step comes after it; the cost is that pushing it
    /// forgets every older step, and they stay forgotten if it is then undone.
    pub const MAX_BYTES: usize = 64 << 20;

    /// A history with a smaller byte budget, to test it with small steps.
    #[cfg(test)]
    fn with_max_bytes(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            ..Self::default()
        }
    }

    /// Record a committed transaction. Empty transactions are dropped.
    pub fn push(&mut self, mut tx: Transaction) {
        if !tx.is_empty() {
            tx.mark = StepMark::fresh();
            self.taken.clear();
            self.undo_bytes += tx.bytes;
            self.undo.push(tx);
            self.recorded += 1;
            self.redo.clear();
            self.trim();
        }
    }

    /// Forget the oldest steps past [`MAX_STEPS`](Self::MAX_STEPS), then the oldest while
    /// the stack holds more than its byte budget, keeping the newest.
    fn trim(&mut self) {
        let mut extra = self.undo.len().saturating_sub(Self::MAX_STEPS);
        let mut bytes: usize = self.undo[..extra].iter().map(|tx| tx.bytes).sum();
        while self.undo_bytes - bytes > self.max_bytes && self.undo.len() - extra > 1 {
            bytes += self.undo[extra].bytes;
            extra += 1;
        }
        if extra > 0 {
            self.forgotten = self.forgotten.max(self.undo[extra - 1].mark.id);
            self.undo.drain(..extra);
            self.undo_bytes -= bytes;
        }
    }

    /// The memory the steps that can be undone hold, by their
    /// [`bytes`](Transaction::bytes).
    pub fn bytes(&self) -> usize {
        self.undo_bytes
    }

    /// Append a transaction's changes to the most recent undo step (so they undo together).
    /// With nothing to merge into, it is pushed as its own step.
    pub fn merge_into_last(&mut self, mut tx: Transaction) {
        if tx.is_empty() {
            return;
        }
        // A change made now can't be redone over.
        self.redo.clear();
        self.taken.clear();
        match self.undo.last_mut() {
            Some(last) => {
                last.mark.grown += 1;
                let was = last.bytes;
                for (key, before, after) in tx.changes {
                    match last.changes.iter_mut().find(|(k, ..)| *k == key) {
                        Some(existing) => {
                            last.bytes = last.bytes - change_bytes(&None, &existing.2)
                                + change_bytes(&None, &after);
                            existing.2 = after;
                        }
                        None => {
                            last.bytes += change_bytes(&before, &after);
                            last.changes.push((key, before, after));
                        }
                    }
                }
                self.undo_bytes = self.undo_bytes - was + last.bytes;
            }
            None => {
                tx.mark = StepMark::fresh();
                self.undo_bytes += tx.bytes;
                self.undo.push(tx);
                self.recorded += 1;
            }
        }
    }

    /// Take the most recent undo step off the stack without undoing it, to amend it (see
    /// [`Document::reopen`]) and [`put_back`](Self::put_back).
    pub fn take_last(&mut self) -> Option<Transaction> {
        let tx = self.undo.pop()?;
        self.undo_bytes -= tx.bytes;
        self.taken.push(tx.mark);
        Some(tx)
    }

    /// Put back the step [`take_last`](Self::take_last) took: still the same one step, with
    /// the redo stack as it was.
    pub fn put_back(&mut self, mut tx: Transaction) {
        tx.mark = self.taken.pop().unwrap_or_else(StepMark::fresh);
        self.undo_bytes += tx.bytes;
        self.undo.push(tx);
    }

    /// The steps that can be undone, oldest first.
    pub fn steps(&self) -> impl Iterator<Item = &Transaction> {
        self.undo.iter()
    }

    /// Whether step `mark`, no longer on the undo stack, left it for room rather than by being
    /// undone. (A step undone just before a later one was forgotten reads as forgotten too.)
    pub fn forgot(&self, mark: StepMark) -> bool {
        mark.id <= self.forgotten
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|t| t.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|t| t.label.as_str())
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(tx) = self.undo.pop() else {
            return false;
        };
        self.undo_bytes -= tx.bytes;
        doc.apply(&tx, false);
        self.redo.push(tx);
        true
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(tx) = self.redo.pop() else {
            return false;
        };
        doc.apply(&tx, true);
        self.undo_bytes += tx.bytes;
        self.undo.push(tx);
        true
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.undo_bytes = 0;
    }

    /// Forget the most recent redo step: a step just undone that must not come back on
    /// Redo (it was taken back because what it was for couldn't go ahead). It counts as
    /// discarded, as with [`discard_last`](Self::discard_last).
    pub fn forget_redo(&mut self) -> bool {
        let forgot = self.redo.pop().is_some();
        if forgot {
            self.recorded = self.recorded.saturating_sub(1);
        }
        forgot
    }

    /// How many steps have been recorded: the difference between two readings is how many
    /// steps were added between them (steps squashed into one count as one, so nested
    /// squashes count right).
    pub fn recorded(&self) -> u64 {
        self.recorded
    }

    /// How many steps can be undone.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// Fold the last `n` undo steps into one labelled `label`, so several edits undo
    /// together.
    pub fn squash_last(&mut self, n: usize, label: &str) {
        let n = n.min(self.undo.len());
        if n == 0 {
            return;
        }
        let mut steps = self.undo.split_off(self.undo.len() - n);
        self.undo_bytes -= steps.iter().map(|tx| tx.bytes).sum::<usize>();
        let mut first = steps.remove(0);
        first.label = label.to_owned();
        self.undo_bytes += first.bytes;
        self.undo.push(first);
        for tx in steps {
            self.merge_into_last(tx);
        }
        self.recorded -= (n - 1) as u64;
    }

    /// Undo the last `n` steps and forget them (they can't be redone).
    pub fn discard_last(&mut self, n: usize, doc: &mut Document) {
        for _ in 0..n {
            if let Some(tx) = self.undo.pop() {
                self.undo_bytes -= tx.bytes;
                doc.apply(&tx, false);
                self.recorded = self.recorded.saturating_sub(1);
            }
        }
    }
}

/// What [`Document::commit`] made of a journal before #372 (each change sorted where it was,
/// and merged into a list of its own): the full walk the faster one must match.
#[cfg(test)]
impl Document {
    pub(super) fn changes_by_full_walk(&self) -> Vec<(Key, Option<Record>, Option<Record>)> {
        let Some(Journal {
            open,
            lower,
            retouched,
        }) = self.journal.clone()
        else {
            return Vec::new();
        };
        let mut new: Vec<_> = open
            .into_iter()
            .filter_map(|(key, before)| {
                let after = self.record(key);
                (before != after).then_some((key, before, after))
            })
            .collect();
        new.sort_by_key(|(key, ..)| *key);
        let lower = lower.into_iter().filter_map(|(key, before, after)| {
            let after = if retouched.contains(&key) {
                self.record(key)
            } else {
                after
            };
            (before != after).then_some((key, before, after))
        });
        let mut out = Vec::new();
        let mut new = new.into_iter().peekable();
        for change in lower {
            while new.peek().is_some_and(|(k, ..)| *k < change.0) {
                out.extend(new.next());
            }
            out.push(change);
        }
        out.extend(new);
        out
    }
}

#[cfg(test)]
impl Transaction {
    pub(super) fn changes(&self) -> &[(Key, Option<Record>, Option<Record>)] {
        &self.changes
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    /// A step that adds `points` points, labelled `label`.
    fn step(doc: &mut Document, points: usize, label: &str) -> Transaction {
        doc.begin();
        for k in 0..points {
            doc.add_point(DVec2::new(k as f64, 0.0));
        }
        doc.commit(label)
    }

    /// The undo stack's labels, oldest first, read by undoing everything and redoing it.
    fn labels(history: &mut History, doc: &mut Document) -> Vec<String> {
        let mut out = Vec::new();
        while let Some(label) = history.undo_label() {
            out.push(label.to_owned());
            history.undo(doc);
        }
        while history.redo(doc) {}
        out.reverse();
        out
    }

    #[test]
    fn a_steps_bytes_grow_with_what_it_changed() {
        let mut doc = Document::new();
        let small = step(&mut doc, 10, "Small");
        let big = step(&mut doc, 1000, "Big");
        assert!(small.bytes() > 0);
        assert!(
            big.bytes() > 50 * small.bytes(),
            "{} {}",
            big.bytes(),
            small.bytes()
        );
    }

    /// Past the byte budget the oldest steps go first; the newest stays even when it alone
    /// is over the budget (the import of a big file, while it is the only step).
    #[test]
    fn the_byte_budget_forgets_the_oldest_steps_first() {
        let mut doc = Document::new();
        let unit = step(&mut Document::new(), 10, "").bytes();
        let mut history = History::with_max_bytes(unit * 5 / 2);
        for label in ["A", "B", "C", "D"] {
            let tx = step(&mut doc, 10, label);
            history.push(tx);
        }
        assert_eq!(labels(&mut history, &mut doc), ["C", "D"]);
        assert_eq!(history.bytes(), 2 * unit);

        // One step over the budget on its own: it is all that is left, and it undoes.
        let big = step(&mut doc, 100, "Import");
        assert!(big.bytes() > history.max_bytes);
        let len = doc.len();
        history.push(big);
        assert_eq!(labels(&mut history, &mut doc), ["Import"]);
        assert!(history.undo(&mut doc));
        assert_eq!(doc.len(), len - 100);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.len(), len);

        // The next step makes it the oldest, and over the budget it goes.
        let tx = step(&mut doc, 10, "E");
        history.push(tx);
        assert_eq!(labels(&mut history, &mut doc), ["E"]);
        assert_eq!(history.bytes(), unit);
        assert_eq!(
            history.recorded(),
            6,
            "forgotten steps still count as recorded"
        );
    }

    /// A step is the same one through undo, redo, being taken and put back, and a later one
    /// has a higher id; merging says it grew.
    #[test]
    fn a_step_keeps_its_mark() {
        let mut doc = Document::new();
        let mut history = History::default();
        let marks = |h: &History| h.steps().map(Transaction::mark).collect::<Vec<_>>();
        for label in ["A", "B"] {
            let tx = step(&mut doc, 2, label);
            history.push(tx);
        }
        let two = marks(&history);
        assert!(two[0].id < two[1].id);
        history.undo(&mut doc);
        assert_eq!(marks(&history), two[..1]);
        history.redo(&mut doc);
        assert_eq!(marks(&history), two);
        // Both taken off, the older one reopened and committed anew.
        let (b, a) = (history.take_last().unwrap(), history.take_last().unwrap());
        let mut back = History::default();
        back.put_back(b.clone());
        back.undo(&mut doc);
        doc.reopen(a);
        let a = doc.commit("A");
        history.put_back(a);
        back.redo(&mut doc);
        history.put_back(b);
        assert_eq!(marks(&history), two);
        // More merged into the last: the same step, grown.
        let tx = step(&mut doc, 1, "");
        history.merge_into_last(tx);
        let grown = marks(&history)[1];
        assert_eq!(grown.id, two[1].id);
        assert!(grown.grown > two[1].grown);
        // Undone and drawn over, it is gone, which isn't being forgotten for room.
        history.undo(&mut doc);
        let tx = step(&mut doc, 1, "C");
        history.push(tx);
        assert!(marks(&history)[1].id > two[1].id);
        assert!(!history.forgot(two[1]));
        for _ in 0..History::MAX_STEPS {
            let tx = step(&mut doc, 1, "more");
            history.push(tx);
        }
        assert!(history.forgot(two[0]));
    }

    #[test]
    fn a_step_says_what_it_touched() {
        let mut doc = Document::new();
        doc.begin();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let tx = doc.commit("Line");
        let of = |tx: &Transaction, id| {
            let found = tx.touched().find(|t| t.thing == StepThing::Entity(id));
            found.map(|t| (t.before, t.after, t.point))
        };
        assert_eq!(of(&tx, a), Some((false, true, true)));
        assert_eq!(of(&tx, line), Some((false, true, false)));
        doc.begin();
        doc.delete([line]);
        let tx = doc.commit("Delete");
        assert_eq!(of(&tx, line), Some((true, false, false)));
    }

    /// Small steps never reach the budget: the 500-step rule still forgets the oldest.
    #[test]
    fn the_step_count_rule_still_holds_under_the_budget() {
        let mut doc = Document::new();
        let mut history = History::default();
        for k in 0..History::MAX_STEPS + 5 {
            let tx = step(&mut doc, 1, &format!("{k}"));
            history.push(tx);
        }
        assert!(history.bytes() < History::MAX_BYTES);
        assert_eq!(history.undo_depth(), History::MAX_STEPS);
        assert_eq!(
            history.undo_label(),
            Some(&*format!("{}", History::MAX_STEPS + 4))
        );
        let mut undone = 0;
        while history.undo(&mut doc) {
            undone += 1;
        }
        assert_eq!(undone, History::MAX_STEPS);
        assert_eq!(history.bytes(), 0);
    }

    /// The count is kept, not walked: it follows steps squashed, merged, taken off and put
    /// back, undone, redone and discarded.
    #[test]
    fn the_byte_count_follows_every_change_to_the_stack() {
        let mut doc = Document::new();
        let mut history = History::default();
        let sum = |h: &History| h.undo.iter().map(Transaction::bytes).sum::<usize>();
        for label in ["A", "B", "C"] {
            let tx = step(&mut doc, 10, label);
            history.push(tx);
        }
        let three = history.bytes();
        assert_eq!(three, sum(&history));
        history.squash_last(2, "B+C");
        assert_eq!(history.bytes(), sum(&history));
        assert_eq!(
            history.bytes(),
            three,
            "distinct records: nothing merged away"
        );
        // A change merged into the last step: a key it had (its after replaced) and a new one.
        let id = doc.iter().map(|(id, _)| id).max().unwrap();
        doc.begin();
        doc.set_point(id, DVec2::new(5.0, 5.0)).unwrap();
        doc.add_point(DVec2::new(9.0, 9.0));
        let tx = doc.commit("More");
        history.merge_into_last(tx);
        assert_eq!(history.bytes(), sum(&history));
        let last = history.take_last().unwrap();
        assert_eq!(history.bytes(), sum(&history));
        history.put_back(last);
        assert_eq!(history.bytes(), sum(&history));
        history.undo(&mut doc);
        assert_eq!(history.bytes(), sum(&history));
        history.redo(&mut doc);
        assert_eq!(history.bytes(), sum(&history));
        history.discard_last(1, &mut doc);
        assert_eq!(history.bytes(), sum(&history));
        history.clear();
        assert_eq!(history.bytes(), 0);
    }
}
