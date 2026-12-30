//! A sheet's own annotations (#432) laid out and drawn: notes and leaders in paper space,
//! dimensions through the viewport they measure in, lines on the paper where they are. The layout and paint code is the model's
//! ([`crate::annotations::layout_dimension_own`], [`crate::notes::layout_note`]); what is
//! new here is where the points come from.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::rc::Rc;

use drift_core::{
    AnnotationId, Constraint, DVec2, Document, DraftStyle, LeaderShape, LeftOut, Owners,
    PlacedView, Sheet, SheetAnnotation, SheetAnnotationId, SheetId, SheetLeader, TagHost,
    TitleFields, ViewId, ViewRef,
};
use drift_draft::sheet::sheet_token;
use drift_edit::legends::SheetFacts;
use eframe::egui::{self, Pos2};

use crate::annotations::{
    self, AnnoSpace, AnnotationColors, AnnotationState, DimLayout, DimOwn, Pen,
};
use crate::notes::{self, NoteLayout};
use crate::overlay::ScreenMap;

/// A sheet annotation laid out on a map of the paper.
#[derive(Clone, Debug)]
pub enum SheetShape {
    Note(NoteLayout),
    Dimension(Box<DimLayout>),
    /// A line, a fill, a symbol, a table or a revision cloud on the paper. The page draws it; this is its
    /// outline, for picking it and showing it picked.
    Line(crate::sheet_lines::LineLayout),
}

/// A sheet annotation laid out where it is drawn, with what painting it needs.
#[derive(Clone, Debug)]
pub struct SheetLayout {
    pub id: SheetAnnotationId,
    pub shape: SheetShape,
    /// The space it was laid out in (the paper's for a note, its viewport's for a dimension).
    pub space: AnnoSpace,
    /// The drafting style it is drawn in.
    pub style: DraftStyle,
}

impl SheetLayout {
    /// Whether `p` (on the map it was laid out for) picks it.
    pub fn hit(&self, p: Pos2) -> bool {
        match &self.shape {
            SheetShape::Note(n) => n.hit_on_sheet(p),
            SheetShape::Dimension(d) => dimension_hit(d, p),
            SheetShape::Line(l) => l.hit(p, crate::PICK_RADIUS as f32),
        }
    }

    /// Where its text is.
    pub fn text_rect(&self) -> Option<egui::Rect> {
        match &self.shape {
            SheetShape::Note(n) => n.text.as_ref().map(|t| t.rect),
            SheetShape::Dimension(d) => Some(d.text_rect),
            SheetShape::Line(_) => None,
        }
    }

    /// The box a box drawn on the sheet picks it by, and what a copy of it is held by: its
    /// text's, or a line's own.
    pub fn pick_rect(&self) -> Option<egui::Rect> {
        match &self.shape {
            SheetShape::Line(l) => Some(l.bounds()).filter(|r| r.is_finite()),
            _ => self.text_rect(),
        }
    }

    /// The box round all that is drawn of it, on the map it was laid out for: its text (and
    /// frame), lines, leaders and heads.
    pub fn drawn_rect(&self) -> egui::Rect {
        let points: Vec<Pos2> = match &self.shape {
            SheetShape::Note(n) => {
                let leaders = n.leaders.iter().flat_map(|l| l.points.iter());
                leaders.chain(&n.outline).copied().collect()
            }
            SheetShape::Dimension(d) => dimension_segments(d).into_iter().flatten().collect(),
            SheetShape::Line(l) => {
                let heads = l.heads.iter().flatten();
                heads.chain(&l.outline).copied().collect()
            }
        };
        let text = self.text_rect().unwrap_or(egui::Rect::NOTHING);
        text.union(egui::Rect::from_points(&points))
    }

    /// Paint it with `pen` (the screen's painter, or a recorder).
    pub fn paint(&self, pen: &dyn Pen, state: AnnotationState, colors: &AnnotationColors) {
        match &self.shape {
            SheetShape::Note(n) => {
                self.space
                    .paint_annotation(pen, n, state, colors, &self.style);
            }
            SheetShape::Dimension(d) => self.space.paint_dimension(pen, d, state, colors),
            SheetShape::Line(l) => l.paint(pen, state, colors),
        }
    }
}

/// Whether `p` picks a dimension laid out on screen: its text, or one of its lines.
pub fn dimension_hit(d: &DimLayout, p: Pos2) -> bool {
    // As near as the model's canvas picks one: its text within the text's reach, a line as
    // near as a curve picks (#426: double-clicks on a sheet missed what they did there).
    d.text_rect
        .expand(crate::annotations::TEXT_REACH)
        .contains(p)
        || dimension_segments(d).iter().any(|[a, b]| {
            let ab = *b - *a;
            let t = if ab.length_sq() > 0.0 {
                ((p - *a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (*a + ab * t - p).length() <= crate::PICK_RADIUS as f32
        })
}

/// The model's own note or dimension under `p`, among `shown` (what the view shows: see
/// `Editor::view_shows`), as the view placed on `paper` draws it: laid out through the view
/// by the model's layout code, so it is found where it is seen on the sheet. The topmost
/// (a note over a dimension).
pub fn model_annotation_at(
    painter: &egui::Painter,
    doc: &Document,
    paper: &ScreenMap,
    view: &PlacedView,
    shown: &[drift_core::AnnotationRef],
    p: Pos2,
) -> Option<drift_core::AnnotationRef> {
    use drift_core::AnnotationRef;
    let space = view_space(paper, view);
    let note = space
        .layout_annotations(painter, doc)
        .into_iter()
        .rev()
        .find(|l| shown.contains(&AnnotationRef::Annotation(l.id)) && l.hit_on_sheet(p))
        .map(|l| AnnotationRef::Annotation(l.id));
    note.or_else(|| {
        shown.iter().rev().copied().find(|r| {
            let AnnotationRef::Dimension(id) = *r else {
                return false;
            };
            doc.constraint(id)
                .and_then(|c| {
                    space.layout_dimension(painter, doc, Some(id), c, space.placement(doc, id))
                })
                .is_some_and(|d| dimension_hit(&d, p))
        })
    })
}

/// A dimension's lines, for picking: its dimension line and extension lines.
fn dimension_segments(d: &DimLayout) -> Vec<[Pos2; 2]> {
    use crate::annotations::DimShape;
    match &d.shape {
        DimShape::Linear { d: line, .. } => {
            let ext = (0..2).filter_map(|i| d.shape.extension_line(i));
            std::iter::once(*line).chain(ext).collect()
        }
        DimShape::Radius { tip, from, .. } => vec![[*tip, *from], [*from, d.text_pos]],
        DimShape::Diameter { ends } => vec![[ends[0], ends[1]]],
        DimShape::Angular { .. } => Vec::new(),
    }
}

/// The map of the model as viewport `view` shows it on a map of the paper (`paper`: world
/// is paper mm): a model point lands where the paper map puts its place on the paper.
pub fn port_map(paper: &ScreenMap, view: &PlacedView) -> ScreenMap {
    let n = positive(view.scale);
    ScreenMap {
        rect: paper.rect,
        camera: drift_render::Camera {
            turn: view.turn,
            center: view.center - view.model_way(view.frame.at - paper.camera.center) * n,
            scale: paper.camera.scale / n,
        },
    }
}

fn positive(n: f64) -> f64 {
    if n.is_finite() && n > 0.0 { n } else { 1.0 }
}

/// What a sheet dimension measures now, with the measurement as its value (`None` while its
/// geometry can't be measured).
pub fn measured(doc: &Document, measure: &Constraint) -> Option<Constraint> {
    drift_solver::measure(doc, measure).map(|v| measure.with_value(v))
}

/// The space annotations at 1 : `n` are laid out in on `map`: as a sheet prints them. A map
/// already at the page's own size (a point per paper mm at 96 dpi: what output records on)
/// is laid out on directly, as the views' own annotations are; any other (the sheet on
/// screen, at its zoom) is laid out at the page's size and scaled onto it.
fn space_on(map: &ScreenMap, n: f64) -> AnnoSpace {
    let page = f64::from(annotations::PT_PER_MM) / n;
    if (map.camera.scale - page).abs() <= 1e-9 * page {
        AnnoSpace::sheet(map, n)
    } else {
        AnnoSpace::print(map, n)
    }
}

/// The space a dimension through `view` is laid out in on `paper`: as a sheet prints it at
/// the view's scale, on the paper map (whatever its zoom).
pub fn port_space(paper: &ScreenMap, view: &PlacedView) -> AnnoSpace {
    space_on(&port_map(paper, view), positive(view.scale))
}

/// [`port_space`] as the page has it for the model's own annotations: a grid line's bubble
/// comes in to the view's crop.
pub fn view_space(paper: &ScreenMap, view: &PlacedView) -> AnnoSpace {
    AnnoSpace {
        window: Some(annotations::Window {
            crop: view.crop(),
            round: view.is_round(),
        }),
        ..port_space(paper, view)
    }
}

/// The space notes are laid out in on `paper`: the paper at full size, on the map.
pub fn paper_space(paper: &ScreenMap) -> AnnoSpace {
    space_on(paper, 1.0)
}

/// A sheet dimension laid out through `view` on `paper` (`None` while what it measures
/// can't be).
pub fn layout_sheet_dimension(
    painter: &egui::Painter,
    doc: &Document,
    paper: &ScreenMap,
    view: &PlacedView,
    measure: &Constraint,
    label: Option<DVec2>,
    own: &DimOwn,
) -> Option<(DimLayout, AnnoSpace)> {
    let space = port_space(paper, view);
    let c = measured(doc, measure)?;
    // Its label offset is kept in paper mm: world mm at this view's scale.
    let placement = label.map(|l| space.label_world(l));
    let layout =
        annotations::layout_dimension_own(painter, doc, None, &c, placement, &space, Some(own))?;
    let layout = space.dim_to_screen(layout);
    let b = view.frame.bounds();
    let frame = egui::Rect::from_two_pos(paper.to_screen(b.min), paper.to_screen(b.max));
    // An angle has no line to cut: it is left out with both its lines (or its sides, from the
    // corner to each side point) out of the frame.
    let line = |id| drift_edit::labels::line_points(doc, id);
    let sides = match c {
        Constraint::Angle { a, b, .. } => [line(a), line(b)],
        Constraint::PointAngle { at, a, b, .. } => {
            [a, b].map(|p| Some((doc.point(at).ok()?, doc.point(p).ok()?)))
        }
        _ => [None; 2],
    };
    if let [Some(a), Some(b)] = sides {
        let map = port_map(paper, view);
        let seen =
            |(a, b)| crate::dim_crop::inside(map.to_screen(a), map.to_screen(b), frame).is_some();
        if !seen(a) && !seen(b) {
            return None;
        }
    }
    Some((crate::dim_crop::crop(layout, frame)?, space))
}

/// The fields a sheet note's text can name beside the sheet's own
/// ([`drift_core::title_template::TOKENS`]), as `{token}`, and what each is. They read the
/// view the note names, or else the one its first leader into a view points into; in a note
/// with neither each writes its stand-in (`{view|-}`), or stays as written.
pub const VIEW_TOKENS: [(&str, &str); 4] = [
    ("view", "The name of the view it reads"),
    ("view_scale", "That view's scale"),
    ("view_number", "That view's number on its sheet"),
    ("view_sheet", "The number of the sheet that view is on"),
];

/// What a note names for its fields to read: a view, and one of the drawing's keynotes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Named {
    pub view: Option<ViewRef>,
    pub keynote: Option<drift_core::KeynoteId>,
}

/// What a note's keynote fields write with no keynote to read.
const NO_KEYNOTE: &str = "?";

/// What a field of a note reads.
enum Field {
    /// This.
    Reads(String),
    /// Nothing here: a view's field in a note with no leader into a view, the sheet's place
    /// for a sheet that isn't the drawing's. Its stand-in is written, or it stays as written.
    Nothing,
    /// What it is to read is missing: its stand-in is written, or this.
    Missing(&'static str),
    /// Not a field: it stays as written.
    Unknown,
}

/// `text` with each `{token}` replaced by what `value` reads for it, as a title block
/// template's are ([`drift_core::title_template::fill_tokens`]): its stand-in
/// (`{client|TBC}`) where that is empty or there is nothing to read, and as written where
/// it is no field. A doubled brace opens no field: `{{number}}` (or `{{number}`) is
/// `{number}`, as written.
///
/// `put` is told, of each part of `text` that something else is written for, where it is and
/// where that is in what is returned (bytes).
fn fill_fields(
    text: &str,
    value: impl Fn(&str) -> Field,
    put: &mut dyn FnMut(std::ops::Range<usize>, std::ops::Range<usize>),
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let (from, was) = (text.len() - rest.len(), out.len());
        let after = &rest[open + 1..];
        if let Some(literal) = after.strip_prefix('{') {
            out.push_str(&rest[..=open]);
            rest = match literal.find('}') {
                Some(close) if !literal[..close].contains('{') => {
                    out.push_str(&literal[..=close]);
                    let tail = &literal[close + 1..];
                    tail.strip_prefix('}').unwrap_or(tail)
                }
                _ => literal,
            };
            // (Its braces doubled, one of each is written.)
            put(from + open..text.len() - rest.len(), was + open..out.len());
            continue;
        }
        let Some(close) = after.find('}') else {
            break;
        };
        let inside = &after[..close];
        let (name, or) = match inside.split_once('|') {
            Some((name, or)) => (name.trim(), Some(or)),
            None => (inside.trim(), None),
        };
        let field = if name.is_empty() || inside.contains('{') {
            Field::Unknown
        } else {
            value(name)
        };
        let reads = match (field, or) {
            (Field::Reads(v), Some(or)) if v.trim().is_empty() => Some(or.to_owned()),
            (Field::Reads(v), _) => Some(v),
            (Field::Nothing | Field::Missing(_), Some(or)) => Some(or.to_owned()),
            (Field::Missing(said), None) => Some(said.to_owned()),
            (Field::Nothing | Field::Unknown, _) => None,
        };
        match reads {
            Some(v) => {
                out.push_str(&rest[..open]);
                out.push_str(&v);
                rest = &after[close + 1..];
                put(from + open..text.len() - rest.len(), was + open..out.len());
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A sheet's place among the drawing's sheets, as its title block counts it: (this sheet,
/// from 1; of how many). `None` for a sheet that isn't the drawing's.
fn place_at(doc: &Document, id: SheetId) -> Option<(usize, usize)> {
    let at = doc.sheets().position(|(s, _)| s == id)?;
    Some((at + 1, doc.sheets().count()))
}

/// The drawing's sheet that `sheet` is, where only the sheet itself is at hand (a page being
/// printed): `sheet` may be a copy with something changed, so it is the one that holds one
/// of its annotations or tied viewports (their ids are the drawing's own, on one sheet
/// each), else the one equal to it.
pub(crate) fn sheet_id_of(doc: &Document, sheet: &Sheet) -> Option<SheetId> {
    let same = |s: &Sheet| {
        sheet
            .annotations
            .keys()
            .any(|a| s.annotations.contains_key(a))
            || sheet
                .viewports
                .iter()
                .filter_map(|p| p.id)
                .any(|id| s.viewports.iter().any(|q| q.id == Some(id)))
    };
    doc.sheets()
        .find(|(_, s)| same(s))
        .or_else(|| doc.sheets().find(|(_, s)| *s == sheet))
        .map(|(id, _)| id)
}

/// What the sheet's own fields read, for every note of it.
struct SheetReads<'a> {
    fields: TitleFields,
    scale: String,
    place: Option<(usize, usize)>,
    /// The sheet with the revisions it shows, a cloud's among them.
    sheet: Cow<'a, Sheet>,
}

/// A sheet whose annotations are being laid out, with what its notes' `{fields}` read:
/// worked out once, by the first note that names one, however many notes are laid out.
pub struct SheetFields<'a> {
    doc: &'a Document,
    sheet: &'a Sheet,
    /// Which of the drawing's sheets it is, where that is known.
    id: Option<SheetId>,
    reads: OnceCell<SheetReads<'a>>,
    /// Which wall or opening the drawing's geometry belongs to, for the first note that asks.
    owners: OnceCell<Owners>,
    /// What its tables and tags read that is found with the drawing's areas.
    facts: Rc<SheetFacts>,
    /// What each view leaves out, for the first dimension through it that asks.
    left_out: std::cell::RefCell<std::collections::BTreeMap<ViewId, Rc<LeftOut>>>,
}

impl<'a> SheetFields<'a> {
    /// `sheet` as the drawing's sheet `id`: the sheet itself, or a copy of it with something
    /// changed (a drag in hand, copies held over it), which still reads that sheet's place.
    pub fn at(doc: &'a Document, sheet: &'a Sheet, id: SheetId) -> Self {
        Self {
            doc,
            sheet,
            id: Some(id),
            reads: OnceCell::new(),
            owners: OnceCell::new(),
            facts: Rc::default(),
            left_out: Default::default(),
        }
    }

    /// `sheet` where which of the drawing's sheets it is isn't at hand: it is found among
    /// them. One that isn't there has no place: `{sheet}`, `{sheet_no}` and `{sheets}` stay
    /// as written.
    pub fn of(doc: &'a Document, sheet: &'a Sheet) -> Self {
        Self {
            doc,
            sheet,
            id: None,
            reads: OnceCell::new(),
            owners: OnceCell::new(),
            facts: Rc::default(),
            left_out: Default::default(),
        }
    }

    /// With what `{area}` and legends read ([`drift_edit::editor::Editor::sheet_facts`]): without
    /// it, they have none.
    pub fn with_facts(self, facts: Rc<SheetFacts>) -> Self {
        Self { facts, ..self }
    }

    pub fn facts(&self) -> &SheetFacts {
        &self.facts
    }

    /// With what its views leave out, as `ed` keeps it.
    pub fn with_left_out(self, ed: &drift_edit::editor::Editor) -> Self {
        let mut all = self.left_out.borrow_mut();
        for p in &self.sheet.viewports {
            if let Some(v) = ed.doc.view(p.view) {
                all.insert(p.view, ed.left_out(&v.hidden_layers, &v.hidden_things));
            }
        }
        drop(all);
        self
    }

    /// What `view` leaves out.
    fn left_out(&self, view: &PlacedView) -> Rc<LeftOut> {
        let mut all = self.left_out.borrow_mut();
        let of = || {
            self.doc
                .left_out_of(&view.hidden_layers, &view.hidden_things)
        };
        let out = all.entry(view.id).or_insert_with(|| Rc::new(of()));
        out.clone()
    }

    /// What a table on it is worked out from: the sheet, as it is here and as the drawing has it.
    pub fn table_on<'b>(
        &'b self,
        area: &'b dyn Fn(TagHost) -> Option<f64>,
    ) -> drift_core::TableOn<'b> {
        drift_core::TableOn {
            sheet: Some(self.sheet),
            id: self.id.or_else(|| sheet_id_of(self.doc, self.sheet)),
            area,
        }
    }

    pub fn doc(&self) -> &'a Document {
        self.doc
    }

    /// What leader `l` points at, as a thing: what its geometry belongs to, else what it
    /// was put on.
    pub fn host(&self, l: &SheetLeader) -> Option<TagHost> {
        l.port?;
        let of = l.leader.to.entity().and_then(|e| {
            let owners = self.owners.get_or_init(|| self.doc.wall_owners());
            drift_core::tags::host_in(owners, e)
        });
        of.or(l.host)
    }

    /// The area of a fill or a room (mm²), if it was looked for ([`Self::with_facts`]).
    pub fn area(&self, of: TagHost) -> Option<f64> {
        self.facts.areas.get(&of).copied()
    }

    /// What the first of `leaders` on something that has field `key` reads for it.
    pub fn host_reads(&self, key: &str, leaders: &[SheetLeader]) -> Option<String> {
        let area = |h| self.area(h);
        let mut hosts = leaders.iter().filter_map(|l| self.host(l));
        hosts.find_map(|h| self.doc.host_text(h, key, &area))
    }

    fn reads(&self) -> &SheetReads<'a> {
        self.reads.get_or_init(|| SheetReads {
            fields: self.sheet.fields_with(self.doc.project()),
            scale: self.doc.sheet_scale_text(self.sheet),
            sheet: self.doc.with_shown_revisions(self.sheet),
            place: self
                .id
                .or_else(|| sheet_id_of(self.doc, self.sheet))
                .and_then(|id| place_at(self.doc, id)),
        })
    }

    /// A note's `text` as it is drawn and printed: each `{token}` filled from the sheet's
    /// fields as its title block reads them (`{number}`, `{rev}`, `{scale}`, `{project}`,
    /// ...), and `{view}`, `{view_scale}`, `{view_number}` and `{view_sheet}` from the view the
    /// note `names`, or else the one the first of `leaders` into a view points into.
    ///
    /// - `{mark}`, `{type}`, `{thickness}`, `{area}` and the rest of
    ///   [`drift_core::tags::TOKENS`] read from the first door, wall, block or fill that
    ///   `leaders` point at and that has one.
    /// - An empty field writes its stand-in (`{client|TBC}`), or nothing.
    /// - A view's field in a note with neither writes its stand-in
    ///   (`{view|-}`), or stays as written.
    /// - `{keynote}` and `{keynote_text}` read the keynote the note `names`; with none, they write
    ///   their stand-in, or a question mark.
    /// - Anything else in braces stays as written, and `{{number}}` is `{number}` as written.
    /// - A note that would read nothing at all (`{client}` alone, with no client yet) reads
    ///   as it is written, so it can be seen and picked.
    ///
    /// The note itself keeps `text`.
    pub fn fill<'t>(&self, text: &'t str, leaders: &[SheetLeader], names: Named) -> Cow<'t, str> {
        self.fill_at(text, leaders, names, &mut |_, _| {})
    }

    /// The note `text` set in `style` as it is drawn: filled ([`Self::fill`]), what is written for
    /// a field set as the field is, if any part of that is set its own way.
    pub fn fill_note<'t>(
        &self,
        text: &'t str,
        style: &'t drift_core::NoteStyle,
        leaders: &[SheetLeader],
        names: Named,
    ) -> (Cow<'t, str>, Cow<'t, drift_core::NoteStyle>) {
        let mut put = Vec::new();
        let filled = self.fill_at(text, leaders, names, &mut |was, now| put.push((was, now)));
        if style.runs.is_empty() || matches!(filled, Cow::Borrowed(_)) {
            return (filled, Cow::Borrowed(style));
        }
        let chars = |t: &str, at: usize| t.get(..at).map_or(0, |t| t.chars().count());
        let put: Vec<_> = put
            .into_iter()
            .map(|(was, now)| {
                let was = [was.start, was.end].map(|b| chars(text, b));
                (was, [now.start, now.end].map(|b| chars(&filled, b)))
            })
            .collect();
        // Where a place of the text is in what is written: within a field, at the start of it, or
        // at the end.
        let to = |at: usize, end: bool| {
            let (mut out, mut before) = (at, [0, 0]);
            for (was, now) in &put {
                if at <= was[0] {
                    break;
                }
                if at < was[1] {
                    return now[usize::from(end)];
                }
                before = [was[1], now[1]];
            }
            out -= before[0];
            out + before[1]
        };
        let mut style = style.clone();
        for r in &mut style.runs {
            let (a, b) = (to(r.at, false), to(r.end(), true));
            (r.at, r.len) = (a, b.saturating_sub(a));
        }
        (filled, Cow::Owned(style))
    }

    fn fill_at<'t>(
        &self,
        text: &'t str,
        leaders: &[SheetLeader],
        names: Named,
        put: &mut dyn FnMut(std::ops::Range<usize>, std::ops::Range<usize>),
    ) -> Cow<'t, str> {
        if !text.contains('{') {
            return Cow::Borrowed(text);
        }
        let filled = self.filled(text, leaders, Some(names), put);
        if filled == text || (filled.trim().is_empty() && !text.trim().is_empty()) {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(filled)
        }
    }

    /// A table's typed `text` as it is drawn and printed: as a note with no leaders reads
    /// ([`Self::fill`]), but one that reads nothing is nothing (its cell is still there).
    pub fn fill_cell(&self, text: &str) -> String {
        if text.contains('{') {
            self.filled(text, &[], None, &mut |_, _| {})
        } else {
            text.to_owned()
        }
    }

    fn filled(
        &self,
        text: &str,
        leaders: &[SheetLeader],
        names: Option<Named>,
        put: &mut dyn FnMut(std::ops::Range<usize>, std::ops::Range<usize>),
    ) -> String {
        let (doc, sheet) = (self.doc, self.sheet);
        let reads = self.reads();
        let project = doc.project();
        let port = leaders.iter().find_map(|l| l.port);
        // The view's name, scale, number and sheet.
        let or_dash = |s: &str| if s.is_empty() { "–" } else { s }.to_owned();
        let named = names.and_then(|n| n.view).and_then(|r| {
            let v = doc.view(r.view)?;
            let at = doc.placement_read(r.view, r.port);
            let port = at.and_then(|(s, k)| doc.sheet(s)?.viewports.get(k));
            let scale = port
                .and_then(|p| doc.framed(p))
                .map_or(v.scale, |v| v.scale);
            let (number, on) = doc
                .view_reference_at(r.view, r.port)
                .unwrap_or_else(|| (or_dash(""), or_dash("")));
            Some((v.title().to_owned(), scale, number, on))
        });
        let view = named.or_else(|| {
            let v = port.and_then(|p| doc.port_view(sheet, p))?;
            let on = or_dash(reads.fields.number.trim());
            Some((v.title().to_owned(), v.scale, v.number.clone(), on))
        });
        let imperial = !doc.units().length.is_metric();
        let keynote = names.and_then(|n| n.keynote).and_then(|k| doc.keynote(k));
        let value = |token: &str| {
            let read = match token {
                "keynote" if keynote.is_some() => keynote.map(|k| k.key.clone()),
                // (With its key beside it, one that has no text writes that once.)
                "keynote_text" if keynote.is_some() => keynote.map(|k| {
                    let key = drift_core::title_template::tokens(text).any(|t| t == "keynote");
                    if key { &k.text } else { k.said() }.to_owned()
                }),
                "view" => view.as_ref().map(|v| v.0.clone()),
                "view_scale" => view
                    .as_ref()
                    .map(|v| drift_core::sheets::scale_label(v.1, imperial)),
                "view_number" => view.as_ref().map(|v| v.2.clone()),
                "view_sheet" => view.as_ref().map(|v| v.3.clone()),
                // (A drawing's own field of a tag's name, from before there was that one, goes
                // on reading where nothing is pointed at that has it.)
                t if drift_core::tags::is_token(t) => {
                    (self.host_reads(t, leaders)).or_else(|| project.custom_text(sheet, t))
                }
                "sheet" | "sheet_no" | "sheets" => reads.place.and_then(|place| {
                    sheet_token(
                        token,
                        &reads.sheet,
                        &reads.fields,
                        project,
                        &reads.scale,
                        place,
                    )
                }),
                _ => {
                    // (The place is read by its own fields only.)
                    let read = sheet_token(
                        token,
                        &reads.sheet,
                        &reads.fields,
                        project,
                        &reads.scale,
                        (1, 1),
                    );
                    // (A drawing's own field of a keynote's name, from before there were any,
                    // goes on reading.)
                    let note = names.is_some() && drift_core::keynotes::is_token(token);
                    let other = if note {
                        Field::Missing(NO_KEYNOTE)
                    } else {
                        Field::Unknown
                    };
                    return read.map_or(other, Field::Reads);
                }
            };
            read.map_or(Field::Nothing, Field::Reads)
        };
        fill_fields(text, value, put)
    }
}

/// One annotation of a sheet (`on`) laid out on `paper` (`None` for one that can't be
/// drawn: its view or geometry is missing, which a document never keeps). A note's fields
/// are filled ([`SheetFields::fill`]).
pub fn layout_sheet_annotation(
    painter: &egui::Painter,
    on: &SheetFields,
    paper: &ScreenMap,
    id: SheetAnnotationId,
    a: &SheetAnnotation,
) -> Option<SheetLayout> {
    layout_sheet_annotation_as(painter, on, paper, id, a, false)
}

/// [`layout_sheet_annotation`], a note's text as it is written (its `{fields}` not filled)
/// if `written`: how the note being typed is laid out, so the caret is where the typing goes.
pub fn layout_sheet_annotation_as(
    painter: &egui::Painter,
    on: &SheetFields,
    paper: &ScreenMap,
    id: SheetAnnotationId,
    a: &SheetAnnotation,
    written: bool,
) -> Option<SheetLayout> {
    let (doc, sheet) = (on.doc, on.sheet);
    let style = a.look().apply(&doc.draft_style());
    match a {
        SheetAnnotation::Dimension {
            port,
            measure,
            label,
            spot,
            note,
            ..
        } => {
            let view = doc.port_view(sheet, *port)?;
            // Left out with its geometry, as a model dimension is: when every curve it is on
            // is left out of its view (it comes back with them).
            let of: Vec<_> = measure.entities().collect();
            let hidden = on.left_out(&view).all(doc, &of);
            if hidden {
                return None;
            }
            let own = DimOwn {
                style,
                note: note.clone(),
                spot: *spot,
            };
            let (layout, space) =
                layout_sheet_dimension(painter, doc, paper, &view, measure, *label, &own)?;
            Some(SheetLayout {
                id,
                shape: SheetShape::Dimension(Box::new(layout)),
                space,
                style,
            })
        }
        SheetAnnotation::Note {
            text,
            at,
            leaders,
            style: note_style,
            reads,
            keynote,
            ..
        } => {
            let space = paper_space(paper);
            let s = |p: DVec2| space.map.to_screen(p);
            let tips: Vec<_> = leaders
                .iter()
                .filter_map(|l| {
                    let tip = doc.sheet_leader_tip(sheet, l)?;
                    let bend = match l.leader.shape {
                        LeaderShape::Bent(b) => Some(s(tip + b)),
                        _ => None,
                    };
                    Some((l.leader, s(tip), bend))
                })
                .collect();
            let font = space.style(&style).text;
            let (text, note_style) = if written {
                (Cow::Borrowed(text.as_str()), Cow::Borrowed(note_style))
            } else {
                on.fill_note(
                    text,
                    note_style,
                    leaders,
                    Named {
                        view: *reads,
                        keynote: *keynote,
                    },
                )
            };
            let mut layout = notes::layout_note(
                painter,
                AnnotationId(id.0),
                &text,
                s(*at),
                &tips,
                &note_style,
                font,
                space.sizing,
            );
            tag_leaders(&mut layout, leaders);
            Some(SheetLayout {
                id,
                shape: SheetShape::Note(space.note_to_screen(layout)),
                space,
                style,
            })
        }
        SheetAnnotation::Line { shape, pen, ends } => Some(SheetLayout {
            id,
            shape: SheetShape::Line(crate::sheet_lines::LineLayout::of(
                paper,
                shape,
                pen,
                *ends,
                style.arrow_size,
            )),
            space: paper_space(paper),
            style,
        }),
        SheetAnnotation::Region { shape, .. } => Some(SheetLayout {
            id,
            shape: SheetShape::Line(crate::sheet_lines::LineLayout::area(paper, shape)),
            space: paper_space(paper),
            style,
        }),
        SheetAnnotation::Cloud(c) => Some(SheetLayout {
            id,
            shape: SheetShape::Line(crate::sheet_clouds::layout(paper, doc, sheet, c)?),
            space: paper_space(paper),
            style,
        }),
        SheetAnnotation::Table(t) => {
            let b = crate::sheet_tables::boxes(on, t).outer;
            let shape = drift_core::PaperShape::rectangle(b.min, b.max);
            Some(SheetLayout {
                id,
                shape: SheetShape::Line(crate::sheet_lines::LineLayout::area(paper, &shape)),
                space: paper_space(paper),
                style,
            })
        }
        SheetAnnotation::Symbol { what, at, angle } => {
            let scale = crate::sheet_symbols::view_scale(doc, sheet, what);
            Some(SheetLayout {
                id,
                shape: SheetShape::Line(crate::sheet_symbols::layout(
                    paper, doc, what, *at, *angle, scale,
                )),
                space: paper_space(paper),
                style,
            })
        }
    }
}

/// The leaders of a tag, among a note's as laid out: on the very thing it reads, as an area
/// on its fill is, it needs no line; and a plain line to a framed tag ends where it comes to
/// the frame, whichever side that is.
fn tag_leaders(layout: &mut NoteLayout, leaders: &[SheetLeader]) {
    let Some(text) = layout.text.as_ref().map(|t| (t.clone(), t.center)) else {
        return;
    };
    let ring = match layout.frame {
        drift_core::NoteFrame::None => Vec::new(),
        _ if !layout.outline.is_empty() => layout.outline.clone(),
        _ => text.0.corners(notes::FRAME_ROOM).to_vec(),
    };
    for (path, l) in layout.leaders.iter_mut().zip(leaders) {
        let Some(tip) = path.points.first().copied().filter(|_| l.host.is_some()) else {
            continue;
        };
        if text.0.contains(tip, 0.0) || notes::in_polygon(&ring, tip) {
            path.points.truncate(1);
            (path.bend, path.shoulder, path.curve) = (None, None, None);
            continue;
        }
        let plain = l.leader.end == drift_core::LeaderEnd::None
            && !l.leader.shoulder
            && l.leader.shape == LeaderShape::Straight
            && l.leader.attach == drift_core::Attach::Middle;
        let to = text.1 - tip;
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        let meets = sides.filter_map(|(a, b)| {
            let (side, from) = (*b - *a, *a - tip);
            let d = to.x * side.y - to.y * side.x;
            let t = (from.x * side.y - from.y * side.x) / d;
            let u = (from.x * to.y - from.y * to.x) / d;
            (d != 0.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
        });
        if let Some(t) = meets.min_by(f32::total_cmp).filter(|_| plain) {
            path.landing = tip + to * t;
            path.points = vec![tip, path.landing];
        }
    }
}

/// Every annotation of `sheet` laid out on `paper`, in drawing order, as it prints.
#[cfg(test)]
pub fn layout_sheet_annotations(
    painter: &egui::Painter,
    doc: &Document,
    sheet: &Sheet,
    paper: &ScreenMap,
) -> Vec<SheetLayout> {
    layout_sheet_annotations_typing(painter, &SheetFields::of(doc, sheet), paper, None)
}

/// [`layout_sheet_annotations`] of a sheet (`on`), with note `typing` as it is written
/// ([`layout_sheet_annotation_as`]).
pub fn layout_sheet_annotations_typing(
    painter: &egui::Painter,
    on: &SheetFields,
    paper: &ScreenMap,
    typing: Option<SheetAnnotationId>,
) -> Vec<SheetLayout> {
    let mut out: Vec<SheetLayout> = on
        .sheet
        .drawing_order()
        .into_iter()
        .filter_map(|id| {
            let a = on.sheet.annotations.get(&id)?;
            let written = typing == Some(id);
            layout_sheet_annotation_as(painter, on, paper, id, a, written)
        })
        .collect();
    merge_sheet_chains(&mut out);
    out
}

/// The sheet's dimensions on one line drawn as one chain (#781), among those in one colour.
fn merge_sheet_chains(out: &mut [SheetLayout]) {
    let mut dims: Vec<DimLayout> = out
        .iter()
        .filter_map(|l| match &l.shape {
            SheetShape::Dimension(d) => Some((**d).clone()),
            SheetShape::Note(_) | SheetShape::Line(_) => None,
        })
        .collect();
    // The colour each is drawn in (its layout has none of its own).
    let colours: Vec<_> = out
        .iter()
        .filter(|l| matches!(l.shape, SheetShape::Dimension(_)))
        .map(|l| l.style.color)
        .collect();
    crate::dim_merge::merge_lined_up(&mut dims, |i, _| colours[i]);
    let mut it = dims.into_iter();
    for l in out.iter_mut() {
        if let SheetShape::Dimension(d) = &mut l.shape
            && let Some(m) = it.next()
        {
            d.chain = m.chain;
        }
    }
}

/// The sheet's dimensions drawn as one chain with dimension `id` (#781), itself first and
/// the rest in drawing order: just itself for one drawn on its own. Empty if `id` isn't a
/// dimension laid out.
pub fn chain_of(layouts: &[SheetLayout], id: SheetAnnotationId) -> Vec<SheetAnnotationId> {
    let (keys, laid): (Vec<_>, Vec<DimLayout>) = layouts
        .iter()
        .filter_map(|l| match &l.shape {
            SheetShape::Dimension(d) => Some(((l.id, l.style.color), (**d).clone())),
            SheetShape::Note(_) | SheetShape::Line(_) => None,
        })
        .unzip();
    let Some(at) = keys.iter().position(|k| k.0 == id) else {
        return Vec::new();
    };
    let group = crate::dim_merge::lined_up(&laid, |i, _| keys.get(i).map(|k| k.1))
        .into_iter()
        .find(|g| g.members.contains(&at));
    let rest = group
        .iter()
        .flat_map(|g| g.members.iter().filter(|i| **i != at))
        .filter_map(|i| Some(keys.get(*i)?.0));
    std::iter::once(id).chain(rest).collect()
}

pub use drift_edit::sheet_leaders::port_at;

#[cfg(test)]
pub(crate) mod tests {
    use drift_core::{
        Anchor, Bounds, EntityId, NoteStyle, PortId, SheetId, SheetLeader, StyleOverride, View,
        ViewId, Viewport,
    };
    use drift_draft::page::{Drawing, Prim};
    use drift_edit::editor::Editor;
    use drift_edit::fills::PatternLibrary;

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// A painter for laying out text, on a context that never draws.
    pub(crate) fn painter() -> egui::Painter {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        egui::Painter::new(
            ctx,
            egui::LayerId::background(),
            egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 1000.0)),
        )
    }

    /// A 1000 mm line from the origin along x, in a view of it at 1:10 placed with its middle
    /// at (200, 150) on a sheet (so the line runs from 150 to 250 across the paper at
    /// y = 150), and a second empty sheet.
    pub(crate) struct Plan {
        pub ed: Editor,
        pub a: EntityId,
        pub b: EntityId,
        pub line: EntityId,
        pub view: ViewId,
        pub sheet: SheetId,
        pub other: SheetId,
        pub port: PortId,
    }

    pub(crate) fn plan() -> Plan {
        let mut doc = Document::new();
        let a = doc.add_point(V(0.0, 0.0));
        let b = doc.add_point(V(1000.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let view = doc.add_view(View::new(
            "Plan",
            Bounds {
                min: V(-500.0, -500.0),
                max: V(1500.0, 500.0),
            },
            10.0,
        ));
        let mut s = Sheet::new("A-101");
        s.title_block = drift_core::TitleBlock::None;
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let sheet = doc.add_sheet(s);
        let mut blank = Sheet::new("A-102");
        blank.title_block = drift_core::TitleBlock::None;
        let other = doc.add_sheet(blank);
        let port = doc.tie_viewport(sheet, 0).unwrap();
        Plan {
            ed: Editor::new(doc),
            a,
            b,
            line,
            view,
            sheet,
            other,
            port,
        }
    }

    impl Plan {
        /// The line's length, its label 10 mm below it on the paper.
        pub fn dimension(&mut self) -> SheetAnnotationId {
            let c = Constraint::Distance {
                a: self.a,
                b: self.b,
                value: 0.0,
            };
            self.ed
                .doc
                .add_sheet_annotation(
                    self.sheet,
                    SheetAnnotation::dimension(self.port, c, Some(V(0.0, -10.0))),
                )
                .unwrap()
        }

        /// "DOOR" at (300, 220) with a leader to the line's middle through the view.
        pub fn note(&mut self) -> SheetAnnotationId {
            let note = SheetAnnotation::Note {
                reads: None,
                keynote: None,
                text: "DOOR".into(),
                at: V(300.0, 220.0),
                leaders: vec![SheetLeader::through(
                    self.port,
                    Anchor::Curve {
                        curve: self.line,
                        t: 0.5,
                    },
                )],
                style: NoteStyle::default(),
                look: StyleOverride::default(),
            };
            self.ed.doc.add_sheet_annotation(self.sheet, note).unwrap()
        }

        pub fn page(&mut self, sheet: SheetId) -> Drawing {
            self.page_with(sheet, &PatternLibrary::default())
        }

        pub fn page_with(&mut self, sheet: SheetId, patterns: &PatternLibrary) -> Drawing {
            let s = self.ed.doc.sheet(sheet).unwrap().clone();
            let views = self.ed.doc.placed_views(&s);
            crate::output::sheet_drawing(&mut self.ed, patterns, &painter(), &s, &views, (1, 2))
        }
    }

    /// The annotation layer's text, with where each piece starts.
    pub(crate) fn texts(d: &Drawing) -> Vec<(String, DVec2, f64)> {
        d.items
            .iter()
            .filter(|i| i.layer == "ANNOTATIONS")
            .filter_map(|i| match &i.prim {
                Prim::Text {
                    text, at, height, ..
                } => Some((text.clone(), *at, *height)),
                _ => None,
            })
            .collect()
    }

    /// The annotation layer's straight lines.
    fn lines(d: &Drawing) -> Vec<(DVec2, DVec2)> {
        d.items
            .iter()
            .filter(|i| i.layer == "ANNOTATIONS")
            .filter_map(|i| match &i.prim {
                Prim::Line(a, b) => Some((*a, *b)),
                _ => None,
            })
            .collect()
    }

    /// The dimension line: a horizontal line of the annotation layer `len` mm long from
    /// arrow tip to arrow tip (the line itself stops inside the arrowheads, whose tips are
    /// the points of the annotation layer's fills on its axis).
    fn dimension_line(d: &Drawing, len: f64) -> Option<(DVec2, DVec2)> {
        let tips: Vec<DVec2> = d
            .items
            .iter()
            .filter(|i| i.layer == "ANNOTATIONS")
            .filter_map(|i| match &i.prim {
                Prim::Fill { rings, .. } => Some(rings.concat()),
                _ => None,
            })
            .flatten()
            .collect();
        lines(d).into_iter().find_map(|(a, b)| {
            if (a.y - b.y).abs() >= 1e-6 {
                return None;
            }
            let on_axis = tips.iter().filter(|t| (t.y - a.y).abs() < 1e-6);
            let left = on_axis.clone().map(|t| t.x).fold(a.x.min(b.x), f64::min);
            let right = on_axis.map(|t| t.x).fold(a.x.max(b.x), f64::max);
            ((right - left - len).abs() < 0.05)
                .then(|| (DVec2::new(left, a.y), DVec2::new(right, a.y)))
        })
    }

    /// The plan's note with `text` for its words.
    fn worded(p: &mut Plan, text: &str) -> SheetAnnotationId {
        let id = p.note();
        let mut a = p.ed.doc.sheet_annotation(p.sheet, id).unwrap().clone();
        let SheetAnnotation::Note { text: words, .. } = &mut a else {
            panic!("a note");
        };
        *words = text.to_owned();
        p.ed.doc.set_sheet_annotation(p.sheet, id, a).unwrap();
        id
    }

    /// The annotation layer's words, in the order they are written.
    fn words(d: &Drawing) -> Vec<String> {
        texts(d).into_iter().map(|t| t.0).collect()
    }

    /// The plan with a wall 50 thick across the view and a door in it, their lines made.
    fn with_door() -> (Plan, drift_core::OpeningId, drift_core::WallId) {
        let mut p = plan();
        let doc = &mut p.ed.doc;
        doc.begin();
        let ends = [V(-400.0, 200.0), V(1400.0, 200.0)].map(|at| doc.add_point(at));
        let line = doc.add_line(ends[0], ends[1]).unwrap();
        let path = drift_core::Path {
            curves: vec![line],
            closed: false,
        };
        let path = doc.add_path(path).unwrap();
        let wall = drift_core::Wall::new(path, 50.0, drift_core::LayerId::DEFAULT);
        let wall = doc.add_wall(wall).unwrap();
        let mut o = drift_core::Opening::new(wall, 0, 300.0);
        o.symbol = drift_core::Symbol::Library {
            family: "door.single".into(),
            type_name: String::new(),
        };
        let door = doc.add_opening(o).unwrap();
        assert!(p.ed.commit("Wall"));
        (p, door, wall)
    }

    /// A note of `text` on the plan with a leader to `to`, made in a step as a tool makes it.
    fn pointing(p: &mut Plan, text: &str, to: Anchor) -> SheetAnnotationId {
        let mut a = SheetAnnotation::note(text, V(300.0, 220.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut a {
            leaders.push(SheetLeader::through(p.port, to));
        }
        p.ed.doc.begin();
        let id = p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap();
        p.ed.commit("Note");
        id
    }

    #[test]
    fn a_note_pointing_at_a_door_writes_its_mark_and_follows_a_change() {
        let (mut p, door, _) = with_door();
        let arc = {
            let made = &p.ed.doc.opening(door).unwrap().made;
            let mut curves = made.curves.values().copied();
            let is_arc = |e: &drift_core::EntityId| {
                matches!(p.ed.doc.shape(*e), Some(drift_core::Shape::Arc { .. }))
            };
            curves.find(is_arc).expect("its swing")
        };
        let Some(drift_core::Shape::Arc { start, .. }) = p.ed.doc.shape(arc) else {
            panic!("an arc");
        };
        let to = Anchor::Curve {
            curve: arc,
            t: start,
        };
        let id = pointing(&mut p, "Door {mark} {height|as built}", to);
        assert_eq!(words(&p.page(p.sheet)), ["Door D01 as built"]);
        let set = |p: &mut Plan, f: &dyn Fn(&mut drift_core::Opening)| {
            let mut o = p.ed.doc.opening(door).unwrap().clone();
            f(&mut o);
            p.ed.doc.begin();
            p.ed.doc.set_opening(door, o).unwrap();
            assert!(p.ed.commit("Door"));
        };
        set(&mut p, &|o| o.mark = Some("D07".into()));
        assert_eq!(words(&p.page(p.sheet)), ["Door D07 as built"]);
        // Without a swing it points at the door's middle, and still reads it.
        set(&mut p, &|o| {
            o.symbol = drift_core::Symbol::Library {
                family: "door.pocket".into(),
                type_name: String::new(),
            };
        });
        assert!(p.ed.doc.get(arc).is_none(), "its swing went");
        assert_eq!(words(&p.page(p.sheet)), ["Door D07 as built"]);
        let Some(SheetAnnotation::Note { leaders, .. }) = p.ed.doc.sheet_annotation(p.sheet, id)
        else {
            panic!("the note");
        };
        assert_eq!(leaders[0].leader.to, Anchor::Free(V(500.0, 200.0)));
        // A field its door hasn't got stays as written, or writes its stand-in.
        let on = SheetFields::of(&p.ed.doc, p.ed.doc.sheet(p.sheet).unwrap());
        assert_eq!(
            on.fill("{thickness} {area|-}", leaders, Named::default()),
            "{thickness} -"
        );
        assert_eq!(on.fill("{mark}", &[], Named::default()), "{mark}");
    }

    #[test]
    fn a_note_reads_a_blocks_type_a_walls_thickness_and_a_fills_area() {
        let (mut p, _, wall) = with_door();
        let centre = p.ed.doc.path(p.ed.doc.wall(wall).unwrap().centre).unwrap();
        let to = Anchor::Curve {
            curve: centre.curves[0],
            t: 0.1,
        };
        pointing(&mut p, "{thickness} thick", to);
        assert_eq!(words(&p.page(p.sheet)), ["50 thick"]);
        // A square room, and a leader dropped in it.
        let doc = &mut p.ed.doc;
        let at = [
            V(0.0, -400.0),
            V(400.0, -400.0),
            V(400.0, -100.0),
            V(0.0, -100.0),
        ];
        let c = at.map(|q| doc.add_point(q));
        let sides = (0..4).map(|i| doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
        let sides: Vec<_> = sides.collect();
        let fill = drift_core::Fill::new(sides, V(200.0, -250.0), drift_core::FillKind::Solid);
        let fill = doc.add_fill(fill);
        p.ed.sync();
        p.ed.fill_shapes();
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let v = p.ed.doc.placed_views(&sheet).remove(0);
        let spot =
            p.ed.sheet_spot(&sheet, v.to_paper(V(200.0, -250.0)), 1.0, true);
        assert_eq!(spot.host, Some(TagHost::Fill(fill)));
        let note = SheetAnnotation::note("{area}", V(300.0, 240.0));
        let note = drift_edit::sheet_leaders::with_leader(&note, None, &spot, &sheet);
        p.ed.doc.add_sheet_annotation(p.sheet, note).unwrap();
        assert_eq!(words(&p.page(p.sheet)), ["50 thick", "0.12 m²"]);
    }

    #[test]
    fn a_sheet_note_writes_the_sheets_number_for_its_token() {
        let mut p = plan();
        let number = |p: &mut Plan, n: &str| {
            let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
            s.fields.number = n.to_owned();
            p.ed.doc.set_sheet(p.sheet, s);
        };
        number(&mut p, "A-101");
        let id = worded(&mut p, "SEE {number}");
        assert_eq!(words(&p.page(p.sheet)), ["SEE A-101"]);
        // The note keeps the field, so it follows the sheet: renumbered, it prints the new
        // number with nothing done to the note.
        number(&mut p, "A-201");
        assert_eq!(words(&p.page(p.sheet)), ["SEE A-201"]);
        let Some(SheetAnnotation::Note { text, .. }) = p.ed.doc.sheet_annotation(p.sheet, id)
        else {
            panic!("a note");
        };
        assert_eq!(text, "SEE {number}");
    }

    #[test]
    fn a_sheet_note_reads_the_sheet_the_project_and_the_view_it_points_into() {
        let mut p = plan();
        let mut project = p.ed.doc.project().clone();
        project.name = "Mill House".into();
        p.ed.doc.set_project(project);
        let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
        s.revisions.push(drift_core::Revision {
            rev: "B".into(),
            date: String::new(),
            description: String::new(),
            by: String::new(),
            issue: None,
        });
        p.ed.doc.set_sheet(p.sheet, s);
        let id = worded(&mut p, "x");
        let read = |p: &Plan, sheet: SheetId, text: &str| {
            let s = p.ed.doc.sheet(sheet).unwrap();
            let leaders = match s.annotations.get(&id) {
                Some(SheetAnnotation::Note { leaders, .. }) => leaders.clone(),
                _ => Vec::new(),
            };
            SheetFields::of(&p.ed.doc, s)
                .fill(text, &leaders, Named::default())
                .into_owned()
        };
        // The sheet's fields as its title block reads them, and its place among the sheets.
        assert_eq!(
            read(&p, p.sheet, "{project} / {name}"),
            "Mill House / A-101"
        );
        assert_eq!(read(&p, p.sheet, "REV {rev}, {scale}"), "REV B, 1:10");
        assert_eq!(read(&p, p.sheet, "{sheet}"), "1 / 2");
        assert_eq!(
            read(&p, p.other, "{sheet} {sheet_no}/{sheets}"),
            "2 / 2 02/02"
        );
        // A sheet with no revision reads "-", an empty field its stand-in.
        assert_eq!(read(&p, p.other, "{rev} {client|TBC}"), "- TBC");
        // The view its leader points into: its name, scale and number on the sheet.
        assert_eq!(
            read(&p, p.sheet, "{view} {view_scale} ({view_number})"),
            "Plan 1:10 (1)"
        );
        // With no leader into a view those write their stand-in, or stay as written, as
        // does anything else in braces; text with no braces is the note's own.
        assert_eq!(
            read(&p, p.other, "{view} {view_scale}"),
            "{view} {view_scale}"
        );
        assert_eq!(read(&p, p.other, "{view|-} {view_number|none}"), "- none");
        assert_eq!(read(&p, p.sheet, "{view|-}"), "Plan");
        assert_eq!(read(&p, p.sheet, "{x} {} {number"), "{x} {} {number");
        assert!(matches!(
            SheetFields::of(&p.ed.doc, p.ed.doc.sheet(p.sheet).unwrap()).fill(
                "DOOR",
                &[],
                Named::default()
            ),
            Cow::Borrowed("DOOR")
        ));
        // A doubled brace opens no field: the token as written, for a note about one.
        assert_eq!(
            read(&p, p.sheet, "NAMED {{name}}-{{rev}.pdf: {name}-{rev}.pdf"),
            "NAMED {name}-{rev}.pdf: A-101-B.pdf"
        );
        assert_eq!(read(&p, p.sheet, "{{ {{} {{a {name}"), "{ {} {a A-101");
        assert_eq!(read(&p, p.sheet, "Ø{{x|y}} {{"), "Ø{x|y} {");
    }

    #[test]
    fn a_sheet_note_reads_its_own_sheets_place_whichever_copy_of_the_sheet_is_laid_out() {
        let mut p = plan();
        // A note on each sheet (so each sheet holds annotation ids), each naming its place.
        worded(&mut p, "{sheet}");
        let second = SheetAnnotation::note("{sheet} {sheet_no}/{sheets}", V(100.0, 100.0));
        p.ed.doc.add_sheet_annotation(p.other, second).unwrap();
        let doc = &p.ed.doc;
        let (first, other) = (doc.sheet(p.sheet).unwrap(), doc.sheet(p.other).unwrap());
        let place = |on: SheetFields| on.fill("{sheet}", &[], Named::default()).into_owned();
        assert_eq!(place(SheetFields::of(doc, first)), "1 / 2");
        assert_eq!(place(SheetFields::of(doc, other)), "2 / 2");
        // A copy with something changed is still that sheet: found by what it holds.
        let mut renamed = other.clone();
        renamed.name = "A-109".into();
        assert_eq!(place(SheetFields::of(doc, &renamed)), "2 / 2");
        let mut bare = first.clone();
        bare.annotations.clear();
        assert_eq!(
            place(SheetFields::of(doc, &bare)),
            "1 / 2",
            "by its viewport"
        );
        // One changed past knowing (copies held over a sheet with nothing on it) reads the
        // place of the sheet it is said to be; with nothing said it has no place, and says
        // so by staying as written rather than reading another sheet's.
        let mut blank = Sheet::new("A-103");
        blank.title_block = drift_core::TitleBlock::None;
        let mut p3 = plan();
        let third = p3.ed.doc.add_sheet(blank.clone());
        let doc3 = &p3.ed.doc;
        let mut held = doc3.sheet(third).unwrap().clone();
        held.name = "held".into();
        assert_eq!(place(SheetFields::at(doc3, &held, third)), "3 / 3");
        assert_eq!(place(SheetFields::of(doc3, &held)), "{sheet}");
        assert_eq!(
            SheetFields::of(doc3, &held).fill("{sheet|?} {sheets} {name}", &[], Named::default()),
            "? {sheets} held"
        );
        assert_eq!(place(SheetFields::of(&Document::new(), &blank)), "{sheet}");

        // Printed, each page's note reads what its title block does.
        let page = |p: &mut Plan, sheet: SheetId, number: usize| {
            let mut s = p.ed.doc.sheet(sheet).unwrap().clone();
            s.title_block = Sheet::new("x").title_block;
            p.ed.doc.set_sheet(sheet, s.clone());
            let views = p.ed.doc.placed_views(&s);
            crate::output::sheet_drawing(
                &mut p.ed,
                &PatternLibrary::default(),
                &painter(),
                &s,
                &views,
                (number, 2),
            )
        };
        for (sheet, number, note) in [(p.sheet, 1, "1 / 2"), (p.other, 2, "2 / 2 02/02")] {
            let d = page(&mut p, sheet, number);
            assert_eq!(words(&d), [note]);
            let block: Vec<&str> = d
                .items
                .iter()
                .filter(|i| i.layer != "ANNOTATIONS")
                .filter_map(|i| match &i.prim {
                    Prim::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            // (The block writes its place as `01` and `/ 02`.)
            let place = format!("{number:02}");
            assert!(
                block.contains(&place.as_str()) && block.contains(&"/ 02"),
                "{place} of 02 in {block:?}"
            );
        }
    }

    #[test]
    fn a_hatched_region_prints_at_paper_size() {
        use drift_core::{FillKind, FillStyle, Hatch, PaperShape};
        let mut p = plan();
        let hatched = |at: DVec2| SheetAnnotation::Region {
            shape: PaperShape::rectangle(at, at + V(30.0, 30.0)),
            fill: FillStyle {
                kind: FillKind::Hatch(Hatch::new("ANSI31")),
                ..FillStyle::default()
            },
            outline: None,
        };
        let id =
            p.ed.doc
                .add_sheet_annotation(p.sheet, hatched(V(20.0, 20.0)))
                .unwrap();
        // The lines on the page within the region at `at`, from its corner.
        let lines = |p: &mut Plan, at: DVec2| -> Vec<[DVec2; 2]> {
            let d = p.page(p.sheet);
            assert!(!d.items.iter().any(|i| matches!(i.prim, Prim::Hatch(_))));
            d.items
                .iter()
                .filter(|i| i.layer == "ANNOTATIONS")
                .filter_map(|i| match i.prim {
                    Prim::Line(a, b) => Some([a - at, b - at]),
                    _ => None,
                })
                .collect()
        };
        let was = lines(&mut p, V(20.0, 20.0));
        // The pattern's own spacing, whatever the drawing's scale and the view's (1:10).
        let library = PatternLibrary::default();
        let want = library.get("ANSI31").unwrap().min_spacing();
        let across = V(1.0, -1.0).normalize();
        let mut at: Vec<f64> = was.iter().map(|[a, _]| a.dot(across)).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        assert!(at.len() > 5);
        for w in at.windows(2) {
            assert!((w[1] - w[0] - want).abs() < 1e-6, "{at:?} {want}");
        }
        // Moved, its lines keep their place in it.
        let a = p.ed.doc.sheet_annotation(p.sheet, id).unwrap().clone();
        let by = V(13.7, 4.1);
        let a = drift_edit::sheet_annotations::moved(&a, by, Default::default());
        p.ed.doc.set_sheet_annotation(p.sheet, id, a).unwrap();
        let now = lines(&mut p, V(20.0, 20.0) + by);
        assert_eq!(now.len(), was.len());
        for l in &now {
            assert!(
                was.iter()
                    .any(|w| w[0].distance(l[0]) < 1e-6 && w[1].distance(l[1]) < 1e-6),
                "{l:?}"
            );
        }
    }

    #[test]
    fn a_region_that_crosses_itself_fills_by_the_even_odd_rule() {
        use drift_core::{FillKind, FillStyle, PaperShape};
        let mut p = plan();
        // A five-pointed star: its middle is wound twice, so it is clear.
        let star: Vec<DVec2> = (0..5)
            .map(|k| {
                V(50.0, 50.0) + DVec2::from_angle(f64::from(k) * 0.8 * std::f64::consts::PI) * 30.0
            })
            .collect();
        let shape = PaperShape::Polyline {
            points: star.clone(),
            closed: true,
        };
        let a = SheetAnnotation::Region {
            shape,
            fill: FillStyle {
                kind: FillKind::Paper,
                ..FillStyle::default()
            },
            outline: None,
        };
        let id = p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap();
        let d = p.page(p.sheet);
        let triangles = d
            .items
            .iter()
            .find_map(|i| match &i.prim {
                Prim::Fill {
                    triangles, rings, ..
                } if rings[0].len() == 5 => Some(triangles.clone()),
                _ => None,
            })
            .expect("the star");
        let covers = |q: DVec2| {
            triangles.iter().any(|[a, b, c]| {
                let s = [(*a, *b), (*b, *c), (*c, *a)].map(|(u, v)| (v - u).perp_dot(q - u));
                s.iter().all(|x| *x > 0.0) || s.iter().all(|x| *x < 0.0)
            })
        };
        assert!(!covers(V(50.3, 50.2)), "its middle");
        let arm = star[0] + (V(50.0, 50.0) - star[0]) * 0.3;
        assert!(covers(arm), "its arm");
        // It is picked where it is filled.
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let paper = ScreenMap {
            rect: egui::Rect::from_center_size(Pos2::ZERO, egui::vec2(800.0, 600.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(50.0, 50.0),
                scale: 10.0,
            },
        };
        let l = layout_sheet_annotations(&painter(), &p.ed.doc, &sheet, &paper);
        let l = l.iter().find(|l| l.id == id).unwrap();
        assert!(l.hit(paper.to_screen(arm)) && !l.hit(paper.to_screen(V(50.3, 50.2))));
    }

    #[test]
    fn a_bow_tie_with_no_net_area_is_filled() {
        use drift_core::{FillStyle, PaperShape};
        let mut p = plan();
        // Two triangles wound opposite ways: their areas cancel to rounding noise.
        let (a, b) = (V(20.1, 30.7), V(71.3, 62.9));
        let points = vec![a, b, V(b.x, a.y), V(a.x, b.y)];
        let shape = PaperShape::Polyline {
            points,
            closed: true,
        };
        let tie = SheetAnnotation::Region {
            shape,
            fill: FillStyle::solid(),
            outline: None,
        };
        p.ed.doc.add_sheet_annotation(p.sheet, tie).unwrap();
        let d = p.page(p.sheet);
        let area: f64 = d
            .items
            .iter()
            .filter(|i| i.layer == "ANNOTATIONS")
            .filter_map(|i| match &i.prim {
                Prim::Fill { triangles, .. } => Some(triangles),
                _ => None,
            })
            .flatten()
            .map(|[a, b, c]| (*b - *a).perp_dot(*c - *a).abs() / 2.0)
            .sum();
        let want = (b.x - a.x) * (b.y - a.y) / 2.0;
        assert!((area - want).abs() < 0.01, "{area} of {want}");
    }

    #[test]
    fn a_sheet_without_regions_prints_as_before() {
        // Lines first whatever their ids, then notes and dimensions in the order they were
        // made.
        let mut p = plan();
        p.note();
        p.dimension();
        let line = drift_core::PaperShape::line(V(20.0, 20.0), V(60.0, 20.0));
        let line = SheetAnnotation::line(line, drift_core::PaperPen::default());
        p.ed.doc.add_sheet_annotation(p.sheet, line).unwrap();
        let d = p.page(p.sheet);
        let own: Vec<&Prim> = d
            .items
            .iter()
            .filter(|i| i.layer == "ANNOTATIONS")
            .map(|i| &i.prim)
            .collect();
        assert!(matches!(own[0], Prim::Line(a, _) if *a == V(20.0, 20.0)));
        let words: Vec<String> = texts(&d).into_iter().map(|(t, ..)| t).collect();
        assert_eq!(words, ["DOOR", "1000"]);
    }

    #[test]
    fn a_note_whose_fields_all_read_empty_is_drawn_as_written() {
        let mut p = plan();
        // No client yet: a note that is only that field would be drawn as nothing, with
        // nothing to see or pick. It reads as written until there is one.
        worded(&mut p, "{client}");
        assert_eq!(words(&p.page(p.sheet)), ["{client}"]);
        let paper = ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 700.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(210.0, 148.0),
                scale: 2.0,
            },
        };
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let layouts = layout_sheet_annotations(&painter(), &p.ed.doc, &sheet, &paper);
        let rect = layouts[0].text_rect().unwrap();
        assert!(rect.width() > 30.0, "wide enough to pick: {rect:?}");
        let read = |p: &Plan, text: &str| {
            SheetFields::of(&p.ed.doc, p.ed.doc.sheet(p.sheet).unwrap())
                .fill(text, &[], Named::default())
                .into_owned()
        };
        assert_eq!(
            read(&p, "{client} {material}\n{status}"),
            "{client} {material}\n{status}"
        );
        // With anything else to read, or a stand-in, an empty field is empty.
        assert_eq!(read(&p, "FOR {client}"), "FOR ");
        assert_eq!(read(&p, "{client|TBC}"), "TBC");
        let mut project = p.ed.doc.project().clone();
        project.client = "Acme".into();
        p.ed.doc.set_project(project);
        assert_eq!(words(&p.page(p.sheet)), ["Acme"]);
    }

    /// What is written for a field is bold where the field is, and the words after it keep their
    /// own places.
    #[test]
    fn a_bold_field_reads_bold() {
        use drift_core::note_runs::RunKind;
        let mut p = plan();
        let mut project = p.ed.doc.project().clone();
        project.client = "Acme and Sons".into();
        p.ed.doc.set_project(project);
        let sheet = p.ed.doc.sheet(p.sheet).unwrap();
        let of = SheetFields::of(&p.ed.doc, sheet);
        let text = "FOR {client}, {{x}} ONLY";
        let bold = |parts: &[[usize; 2]]| {
            let mut style = drift_core::NoteStyle::default();
            for [from, to] in parts {
                style.set_part(RunKind::Bold, *from..*to, true);
            }
            let (filled, style) = of.fill_note(text, &style, &[], Named::default());
            assert_eq!(filled, "FOR Acme and Sons, {x} ONLY");
            let spans = style.spans(&filled).into_iter().filter(|s| s.bold);
            let words: Vec<String> = spans.map(|s| filled[s.bytes].to_owned()).collect();
            words
        };
        assert_eq!(bold(&[[4, 12]]), ["Acme and Sons"]);
        // Part of a field is all of it.
        assert_eq!(bold(&[[6, 8]]), ["Acme and Sons"]);
        assert_eq!(bold(&[[0, 3], [20, 24]]), ["FOR", "ONLY"]);
        assert_eq!(bold(&[[14, 19]]), ["{x}"]);
    }

    #[test]
    fn the_note_being_typed_is_laid_out_as_written() {
        let mut p = plan();
        let id = worded(&mut p, "SEE {name}");
        let paper = ScreenMap {
            rect: egui::Rect::from_center_size(Pos2::ZERO, egui::vec2(1.0, 1.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: f64::from(annotations::PT_PER_MM),
            },
        };
        let sheet = p.ed.doc.sheet(p.sheet).unwrap();
        let text = |typing| {
            layout_sheet_annotations_typing(
                &painter(),
                &SheetFields::at(&p.ed.doc, sheet, p.sheet),
                &paper,
                typing,
            )
            .into_iter()
            .find(|l| l.id == id)
            .and_then(|l| match l.shape {
                SheetShape::Note(n) => n.text.map(|t| t.text),
                SheetShape::Dimension(_) | SheetShape::Line(_) => None,
            })
            .unwrap()
        };
        assert_eq!(text(None), "SEE A-101");
        assert_eq!(text(Some(id)), "SEE {name}");
    }

    #[test]
    fn a_sheet_dimension_prints_true_size_at_any_scale_and_follows_its_view() {
        let mut p = plan();
        p.dimension();
        let d = p.page(p.sheet);
        // It reads the model's 1000 mm, at the drafting style's 3.5 mm on paper.
        let t = texts(&d);
        assert_eq!(t.len(), 1, "{t:?}");
        assert_eq!(t[0].0, "1000");
        assert!((t[0].2 - 3.5).abs() < 0.01, "{t:?}");
        // Its line is 100 mm on the paper (1000 at 1:10), 10 mm under the line at y = 150.
        let (a, b) = dimension_line(&d, 100.0).expect("the dimension line");
        assert!((a.y - 140.0).abs() < 0.05, "{a} {b}");
        assert!((a.x.min(b.x) - 150.0).abs() < 0.05, "{a} {b}");
        // Nothing of it is clipped to the view's frame, and nothing is on the other sheet.
        assert!(
            d.items
                .iter()
                .filter(|i| i.layer == "ANNOTATIONS")
                .all(|i| i.clip.is_none())
        );
        assert!(texts(&p.page(p.other)).is_empty());

        // The view at 1:20: still 1000, the same size text, a line half as long, still
        // 10 mm under the geometry.
        let mut v = p.ed.doc.view(p.view).unwrap().clone();
        v.scale = 20.0;
        p.ed.doc.set_view(p.view, v);
        let d = p.page(p.sheet);
        let t = texts(&d);
        assert_eq!(t[0].0, "1000");
        assert!((t[0].2 - 3.5).abs() < 0.01, "{t:?}");
        let (a, b) = dimension_line(&d, 50.0).expect("the dimension line at 1:20");
        assert!((a.y - 140.0).abs() < 0.05, "{a} {b}");
        assert!((a.x.min(b.x) - 175.0).abs() < 0.05, "{a} {b}");

        // The view moved 30 right and 20 up on the sheet: the dimension goes with it.
        let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
        s.viewports[0].at = V(230.0, 170.0);
        p.ed.doc.set_sheet(p.sheet, s);
        let d = p.page(p.sheet);
        let (a, b) = dimension_line(&d, 50.0).expect("the dimension line, moved");
        assert!((a.y - 160.0).abs() < 0.05, "{a} {b}");
        assert!((a.x.min(b.x) - 205.0).abs() < 0.05, "{a} {b}");

        // The geometry changes: the value follows.
        p.ed.doc.set_point(p.b, V(750.0, 0.0)).unwrap();
        let d = p.page(p.sheet);
        assert_eq!(texts(&d)[0].0, "750");
        assert!(dimension_line(&d, 37.5).is_some());

        // The view hides the layer its geometry is on: it is left out with it, as the
        // model's own dimensions are, and comes back with the layer.
        let layer = p.ed.doc.get(p.line).unwrap().layer;
        let mut v = p.ed.doc.view(p.view).unwrap().clone();
        v.hidden_layers.insert(layer);
        p.ed.doc.set_view(p.view, v.clone());
        assert!(texts(&p.page(p.sheet)).is_empty());
        v.hidden_layers.clear();
        p.ed.doc.set_view(p.view, v);
        assert_eq!(texts(&p.page(p.sheet))[0].0, "750");
    }

    #[test]
    fn every_kind_of_sheet_dimension_is_drawn() {
        let mut p = plan();
        let (a, line, sheet, port) = (p.a, p.line, p.sheet, p.port);
        let doc = &mut p.ed.doc;
        // A circle, a point 400 above the line, and a second line at 45° from its start.
        let c = doc.add_point(V(500.0, 250.0));
        let circle = doc.add_circle(c, 200.0).unwrap();
        let ring = doc.add_circle(c, 230.0).unwrap();
        let above = doc.add_point(V(250.0, 400.0));
        let far = doc.add_point(V(500.0, 500.0));
        let slope = doc.add_line(a, far).unwrap();
        let up = doc.add_point(V(0.0, 300.0));
        let measures = [
            Constraint::Distance {
                a,
                b: above,
                value: 0.0,
            },
            Constraint::HorizontalDistance {
                a,
                b: far,
                value: 0.0,
            },
            Constraint::VerticalDistance {
                a,
                b: above,
                value: 0.0,
            },
            Constraint::PointLineDistance {
                point: c,
                line,
                value: 0.0,
            },
            Constraint::Radius {
                curve: circle,
                value: 0.0,
            },
            Constraint::Diameter {
                curve: circle,
                value: 0.0,
            },
            Constraint::RadialGap {
                a: ring,
                b: circle,
                value: 0.0,
            },
            Constraint::Angle {
                a: line,
                b: slope,
                degrees: 0.0,
            },
            // From straight up round to 45° up: the long way.
            Constraint::PointAngle {
                at: a,
                a: up,
                b: far,
                degrees: 0.0,
            },
        ];
        for m in measures {
            doc.add_sheet_annotation(sheet, SheetAnnotation::dimension(port, m, None))
                .unwrap();
        }
        let d = p.page(sheet);
        let shown: Vec<String> = texts(&d).into_iter().map(|t| t.0).collect();
        // Each reads what the model measures, at 1:10 as at any scale.
        assert_eq!(shown.len(), 9, "{shown:?}");
        for want in ["500", "400", "250", "R200", "Ø400", "30", "45°", "315°"] {
            assert!(shown.iter().any(|t| t == want), "{want} in {shown:?}");
        }
        // (The slanted distance from the origin to (250, 400) is not a round number.)
        assert!(shown.iter().any(|t| t.contains("471.69")), "{shown:?}");
        // On screen each is laid out too, and can be picked by its text.
        let s = p.ed.doc.sheet(sheet).unwrap().clone();
        let paper = ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 700.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(210.0, 148.0),
                scale: 2.0,
            },
        };
        let layouts = layout_sheet_annotations(&painter(), &p.ed.doc, &s, &paper);
        assert_eq!(layouts.len(), 9);
        for l in &layouts {
            let SheetShape::Dimension(dim) = &l.shape else {
                panic!("a dimension");
            };
            assert!(l.hit(dim.text_rect.center()), "{:?}", dim.label);
        }
    }

    #[test]
    fn a_dimension_is_cut_at_the_views_frame() {
        let mut p = plan();
        p.dimension();
        let crop = |p: &mut Plan, min: DVec2, max: DVec2| {
            let mut v = p.ed.doc.view(p.view).unwrap().clone();
            let fresh = View::new("Plan", Bounds { min, max }, 10.0);
            (v.center, v.size) = (fresh.center, fresh.size);
            p.ed.doc.set_view(p.view, v);
        };
        let reach = |d: &Drawing| {
            d.items
                .iter()
                .filter(|i| i.layer == "ANNOTATIONS")
                .flat_map(|i| match &i.prim {
                    Prim::Line(a, b) => vec![*a, *b],
                    Prim::Polyline { points, .. } => points.clone(),
                    Prim::Fill { rings, .. } => rings.concat(),
                    _ => Vec::new(),
                })
                .fold((f64::MAX, f64::MIN), |(lo, hi), q| {
                    (lo.min(q.x), hi.max(q.x))
                })
        };
        // All in the frame: from end to end, (150..250) on the paper.
        let d = p.page(p.sheet);
        let (lo, hi) = reach(&d);
        assert!(lo < 150.5 && hi > 249.5, "{lo} {hi}");
        // Cropped to the line's left 300 mm (frame 180 to 220 on the paper, the line's start
        // at 190): it stops at the frame, its value the true one, its label in the frame.
        crop(&mut p, V(-100.0, -200.0), V(300.0, 200.0));
        let d = p.page(p.sheet);
        let (lo, hi) = reach(&d);
        assert!(lo > 185.0 && hi < 223.0, "cut at the frame: {lo} {hi}");
        let t = texts(&d);
        assert_eq!(t.len(), 1);
        assert!(t[0].0.contains("1000") || t[0].0.contains("1,000"), "{t:?}");
        assert!((180.0..220.0).contains(&t[0].1.x), "{t:?}");
        // Its middle only: both ends are cut.
        crop(&mut p, V(300.0, -200.0), V(700.0, 200.0));
        let (lo, hi) = reach(&p.page(p.sheet));
        assert!(lo > 177.0 && hi < 223.0, "{lo} {hi}");
        // Nothing of it in the frame: not drawn.
        crop(&mut p, V(2000.0, -200.0), V(2400.0, 200.0));
        assert!(texts(&p.page(p.sheet)).is_empty());
        // Placed outside the frame, of ends inside it: whole.
        crop(&mut p, V(-100.0, -50.0), V(1100.0, 50.0));
        let (lo, hi) = reach(&p.page(p.sheet));
        assert!(lo < 150.5 && hi > 249.5, "{lo} {hi}");
    }

    #[test]
    fn a_sheet_note_keeps_its_place_and_its_leader_follows() {
        let mut p = plan();
        p.note();
        let tip_of = |d: &Drawing, tip: DVec2| {
            lines(d)
                .iter()
                .any(|(a, b)| a.distance(tip) < 0.05 || b.distance(tip) < 0.05)
                || d.items.iter().any(|i| match &i.prim {
                    Prim::Polyline { points, .. } => points.iter().any(|q| q.distance(tip) < 0.05),
                    _ => false,
                })
        };
        let d = p.page(p.sheet);
        let t = texts(&d);
        assert_eq!(t.len(), 1, "{t:?}");
        assert_eq!(t[0].0, "DOOR");
        let text_at = t[0].1;
        assert!(text_at.distance(V(300.0, 220.0)) < 12.0, "{text_at}");
        // Its leader's tip is the line's middle (500, 0) through the view: (200, 150).
        assert!(tip_of(&d, V(200.0, 150.0)), "{:?}", lines(&d));
        // The view is rescaled and moved: the tip follows, the text does not move at all.
        let mut v = p.ed.doc.view(p.view).unwrap().clone();
        v.scale = 5.0;
        v.center = V(0.0, 0.0);
        p.ed.doc.set_view(p.view, v);
        let d = p.page(p.sheet);
        assert_eq!(texts(&d)[0].1, text_at);
        assert!(tip_of(&d, V(300.0, 150.0)), "{:?}", lines(&d));
    }

    #[test]
    fn sheet_annotations_reach_the_pdf_and_stay_out_of_the_model() {
        let mut p = plan();
        p.dimension();
        p.note();
        let pages = [p.page(p.sheet), p.page(p.other)];
        let pdf = drift_io::pdf::write(&pages, "Test");
        let words = crate::ui_tests::pdf_words(&pdf);
        assert!(words.contains("1000") && words.contains("DOOR"), "{words}");
        // The sheet's SVG has them too.
        let svg = drift_io::svg::write(&pages[0]);
        assert!(svg.contains("DOOR") && svg.contains("1000"), "{svg}");
        assert!(!drift_io::svg::write(&pages[1]).contains("DOOR"));
        // Once each: on its own sheet's page only.
        assert_eq!(words.matches("DOOR").count(), 1, "{words}");
        assert_eq!(words.matches("1000").count(), 1, "{words}");
        // The 100 mm dimension line is in the PDF at that length.
        let (_, lengths) = crate::output::pdf_page_and_lines(&pdf);
        assert!(
            lengths.iter().any(|l| (l - 100.0).abs() < 0.1),
            "{lengths:?}"
        );
        // The model's own export has neither: they are the sheet's.
        let model = crate::output::model_drawing(&mut p.ed, &PatternLibrary::default(), &painter());
        assert!(texts(&model).is_empty());
        assert_eq!(p.ed.doc.annotations().count(), 0);
        assert_eq!(p.ed.doc.constraints().count(), 0);
    }

    #[test]
    fn nothing_that_is_not_a_number_reaches_the_page() {
        // A leader to a model point so far off that its place on the paper is past what
        // the layout's 32-bit points hold (a model point may be anywhere; only paper is
        // bounded). The page leaves out what it can't place rather than write `inf` or
        // `NaN`, and the rest of the sheet is as it was.
        let mut p = plan();
        p.dimension();
        let far = SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: "FAR".into(),
            at: V(300.0, 220.0),
            leaders: vec![SheetLeader::through(p.port, Anchor::Free(V(1e300, -1e300)))],
            style: NoteStyle::default(),
            look: StyleOverride::default(),
        };
        p.ed.doc.add_sheet_annotation(p.sheet, far).unwrap();
        let d = p.page(p.sheet);
        let finite = |q: &DVec2| q.is_finite();
        for i in d.items.iter().filter(|i| i.layer == "ANNOTATIONS") {
            let ok = match &i.prim {
                Prim::Line(a, b) => finite(a) && finite(b),
                Prim::Polyline { points, .. } => points.iter().all(finite),
                Prim::Fill {
                    rings, triangles, ..
                } => rings.iter().flatten().all(finite) && triangles.iter().flatten().all(finite),
                Prim::Text { at, height, .. } => finite(at) && height.is_finite(),
                _ => true,
            };
            assert!(ok, "{:?}", i.prim);
        }
        let shown: Vec<String> = texts(&d).into_iter().map(|t| t.0).collect();
        assert!(shown.contains(&"1000".to_owned()) && shown.contains(&"FAR".to_owned()));
        let pdf = drift_io::pdf::write(std::slice::from_ref(&d), "Test");
        let pdf_text = String::from_utf8_lossy(&pdf);
        let svg = drift_io::svg::write(&d);
        for bad in ["inf", "NaN", "nan"] {
            assert!(!svg.contains(bad), "{bad} in the SVG");
            assert!(!pdf_text.contains(&format!(" {bad} ")), "{bad} in the PDF");
        }
        // On screen it is laid out without a panic too.
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let paper = ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 700.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(210.0, 148.0),
                scale: 2.0,
            },
        };
        assert_eq!(
            layout_sheet_annotations(&painter(), &p.ed.doc, &sheet, &paper).len(),
            2
        );
    }

    /// The plan with the model's own annotations: a driving dimension of the line (its label
    /// 10 mm of paper below it) and a bold note with a leader to the line.
    pub(crate) fn annotate_model(
        p: &mut Plan,
    ) -> (drift_core::ConstraintId, drift_core::AnnotationId) {
        let dim =
            p.ed.add_dimension(
                Constraint::Distance {
                    a: p.a,
                    b: p.b,
                    value: 1000.0,
                },
                None,
            )
            .unwrap();
        p.ed.doc.set_placement(dim, V(0.0, -10.0)).unwrap();
        let note =
            p.ed.doc
                .add_annotation(drift_core::Annotation::Note {
                    text: "SILL".into(),
                    at: V(300.0, 250.0),
                    leaders: vec![drift_core::Leader::to(Anchor::Curve {
                        curve: p.line,
                        t: 0.25,
                    })],
                    style: NoteStyle {
                        bold: true,
                        ..NoteStyle::default()
                    },
                })
                .unwrap();
        p.ed.commit("Annotate");
        (dim, note)
    }

    #[test]
    fn a_page_looks_the_same_after_its_views_annotations_move_onto_the_sheet() {
        use drift_edit::sheet_annotations::{SheetPort, ToSheet};
        let mut p = plan();
        let (dim, note) = annotate_model(&mut p);
        // Laid out for the view's own scale, 1:10, so the page shows them as the canvas does
        // (#426).
        let style = p.ed.doc.draft_style();
        p.ed.doc.begin();
        p.ed.doc.set_draft_style(drift_core::DraftStyle {
            scale: 10.0,
            ..style
        });
        p.ed.commit("Drafting style");
        // What the page shows of the model's annotations, by what and where.
        let seen = |d: &Drawing| {
            let mut t = texts(d);
            t.sort_by(|a, b| a.0.cmp(&b.0));
            let mut l: Vec<(DVec2, DVec2)> = lines(d);
            l.sort_by(|a, b| {
                (a.0.x, a.0.y, a.1.x, a.1.y)
                    .partial_cmp(&(b.0.x, b.0.y, b.1.x, b.1.y))
                    .unwrap()
            });
            (t, l)
        };
        let before = seen(&p.page(p.sheet));
        assert_eq!(
            before.0.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
            ["1000", "SILL"]
        );
        let shows = p.ed.view_shows(p.view);
        assert_eq!(shows.len(), 2);
        let port = SheetPort::of(p.ed.doc.sheet(p.sheet).unwrap(), 0).unwrap();
        let brought =
            p.ed.bring_to_sheet(p.sheet, port, &shows, ToSheet::Move)
                .unwrap();
        assert_eq!((brought.made.len(), brought.kept), (2, 1));
        // The note left the model; the dimension holds the line still but prints no more in
        // the view: the page has each once, from the sheet, exactly where it was.
        assert!(p.ed.doc.annotation(note).is_none());
        assert!(p.ed.doc.constraint(dim).is_some());
        let after = seen(&p.page(p.sheet));
        assert_eq!(after.0.len(), before.0.len(), "{:?}", after.0);
        for (a, b) in after.0.iter().zip(&before.0) {
            assert_eq!(a.0, b.0);
            assert!(
                a.1.distance(b.1) < 0.01,
                "{} at {} was at {}",
                a.0,
                a.1,
                b.1
            );
            assert!(
                (a.2 - b.2).abs() < 1e-6,
                "{} is {} high, was {}",
                a.0,
                a.2,
                b.2
            );
        }
        assert_eq!(
            after.1.len(),
            before.1.len(),
            "{:?} / {:?}",
            after.1,
            before.1
        );
        for (a, b) in after.1.iter().zip(&before.1) {
            assert!(
                a.0.distance(b.0) < 0.01 && a.1.distance(b.1) < 0.01,
                "{a:?} was {b:?}"
            );
        }
        // The other sheet has none of it; the model's own export keeps its dimension.
        assert!(texts(&p.page(p.other)).is_empty());
        // A copy instead leaves the model's on the page beside the sheet's: each twice.
        assert!(p.ed.undo());
        p.ed.bring_to_sheet(p.sheet, port, &shows, ToSheet::Copy)
            .unwrap();
        let both = seen(&p.page(p.sheet));
        assert_eq!(
            both.0.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
            ["1000", "1000", "SILL", "SILL"]
        );
    }

    #[test]
    fn a_models_annotation_is_found_where_it_shows_on_the_sheet() {
        let mut p = plan();
        let (dim, note) = annotate_model(&mut p);
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let view = p.ed.doc.placed_views(&sheet).remove(0);
        let shown = p.ed.view_shows(p.view);
        let paper = ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::new(40.0, 20.0), egui::vec2(800.0, 600.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(210.0, 148.0),
                scale: 3.0,
            },
        };
        let at = |paper_mm: DVec2| {
            model_annotation_at(
                &painter(),
                &p.ed.doc,
                &paper,
                &view,
                &shown,
                paper.to_screen(paper_mm),
            )
        };
        // The dimension line is 10 mm of paper under the line (y = 150): on it, the
        // dimension; on the note's text (model (550, 250): paper (205, 175)), the note; on
        // bare paper, nothing.
        assert_eq!(
            at(V(165.0, 140.0)),
            Some(drift_core::AnnotationRef::Dimension(dim))
        );
        assert_eq!(
            at(V(205.0, 175.0)),
            Some(drift_core::AnnotationRef::Annotation(note))
        );
        assert_eq!(at(V(165.0, 190.0)), None);
        // One the view doesn't show isn't found.
        assert_eq!(
            model_annotation_at(
                &painter(),
                &p.ed.doc,
                &paper,
                &view,
                &[],
                paper.to_screen(V(165.0, 140.0))
            ),
            None
        );
    }

    #[test]
    fn the_screen_layout_matches_the_page_at_any_zoom() {
        let mut p = plan();
        let dim = p.dimension();
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        // The sheet shown at 3 screen points to the paper mm, panned.
        let paper = ScreenMap {
            rect: egui::Rect::from_min_size(Pos2::new(40.0, 20.0), egui::vec2(800.0, 600.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: V(210.0, 148.0),
                scale: 3.0,
            },
        };
        let layouts = layout_sheet_annotations(&painter(), &p.ed.doc, &sheet, &paper);
        assert_eq!(layouts.len(), 1);
        assert_eq!(layouts[0].id, dim);
        let SheetShape::Dimension(d) = &layouts[0].shape else {
            panic!("a dimension");
        };
        // Its dimension line's ends on screen are the page's (150, 140) and (250, 140).
        let crate::annotations::DimShape::Linear { d: ends, .. } = &d.shape else {
            panic!("linear");
        };
        for (end, page) in ends.iter().zip([V(150.0, 140.0), V(250.0, 140.0)]) {
            let want = paper.to_screen(page);
            assert!((*end - want).length() < 0.2, "{end:?} vs {want:?}");
        }
        assert_eq!(d.label.plain(), "1000");
        // Picked on its text and on its line, not off it.
        assert!(layouts[0].hit(d.text_rect.center()));
        assert!(layouts[0].hit(paper.to_screen(V(160.0, 140.0))));
        assert!(!layouts[0].hit(paper.to_screen(V(160.0, 200.0))));
    }

    /// `a` with keynote `id`, saying `text`.
    fn keynoted(text: &str, id: Option<drift_core::KeynoteId>, at: DVec2) -> SheetAnnotation {
        let mut a = SheetAnnotation::note(text, at);
        if let SheetAnnotation::Note { keynote, .. } = &mut a {
            *keynote = id;
        }
        a
    }

    fn keynote(key: &str, text: &str) -> drift_core::Keynote {
        drift_core::Keynote {
            key: key.into(),
            text: text.into(),
            group: String::new(),
        }
    }

    #[test]
    fn a_keynote_note_writes_its_key_and_follows_a_renamed_text() {
        let mut p = plan();
        let id = p.ed.new_keynote(&keynote("A3", "Gypsum board")).unwrap();
        for (text, y) in [
            ("{keynote}", 40.0),
            ("{keynote_text}", 60.0),
            ("{keynote} {keynote_text}", 80.0),
            ("{keynote} TYP.", 100.0),
        ] {
            let a = keynoted(text, Some(id), V(60.0, y));
            p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap();
        }
        let page = p.page(p.sheet);
        assert_eq!(
            words(&page),
            ["A3", "Gypsum board", "A3 Gypsum board", "A3 TYP."]
        );
        p.ed.change_keynote(id, &keynote("B12", "Plywood")).unwrap();
        let page = p.page(p.sheet);
        assert_eq!(words(&page), ["B12", "Plywood", "B12 Plywood", "B12 TYP."]);
        // One with no text writes its key, once.
        p.ed.change_keynote(id, &keynote("B12", "")).unwrap();
        let page = p.page(p.sheet);
        let page: Vec<String> = words(&page).iter().map(|w| w.trim().to_owned()).collect();
        assert_eq!(page, ["B12", "B12", "B12", "B12 TYP."]);
        // Deleted: a question mark, and undone it is back.
        p.ed.delete_keynote(id);
        assert_eq!(words(&p.page(p.sheet)), ["?", "?", "? ?", "? TYP."]);
        p.ed.undo();
        assert_eq!(words(&p.page(p.sheet))[3], "B12 TYP.");
    }

    #[test]
    fn a_note_with_no_keynote_writes_its_stand_in_or_a_question_mark() {
        let mut p = plan();
        let read = |p: &Plan, text: &str| {
            let sheet = p.ed.doc.sheet(p.sheet).unwrap();
            let on = SheetFields::at(&p.ed.doc, sheet, p.sheet);
            let note = on.fill(text, &[], Named::default()).into_owned();
            (note, on.fill_cell(text))
        };
        // In a table's cell it is no field.
        assert_eq!(read(&p, "{keynote}"), ("?".into(), "{keynote}".into()));
        assert_eq!(read(&p, "{keynote|-}").0, "-");
        assert_eq!(read(&p, "{{keynote}}").0, "{keynote}");
        // A drawing's own field of that name, from before there were keynotes, goes on reading.
        let mut project = p.ed.doc.project().clone();
        project.custom.push(drift_core::CustomField {
            name: "keynote".into(),
            value: "SEE SPEC".into(),
        });
        p.ed.doc.set_project(project);
        let own = "SEE SPEC".to_owned();
        assert_eq!(read(&p, "{keynote}"), (own.clone(), own));
    }

    #[test]
    fn a_drawings_own_field_of_a_tags_name_reads_where_no_leader_has_it() {
        let mut p = plan();
        let mut project = p.ed.doc.project().clone();
        project.custom.push(drift_core::CustomField {
            name: "head".into(),
            value: "Ann".into(),
        });
        p.ed.doc.set_project(project);
        let sheet = p.ed.doc.sheet(p.sheet).unwrap();
        let on = SheetFields::at(&p.ed.doc, sheet, p.sheet);
        let note = on.fill("Head: {head} {sill}", &[], Named::default());
        assert_eq!(note, "Head: Ann {sill}");
        assert_eq!(on.fill_cell("{head}"), "Ann");
    }

    #[test]
    fn a_legend_keeps_its_row_while_its_note_is_typed_and_wraps_long_texts() {
        use drift_core::{PaperTable, TableSource};
        let mut p = plan();
        let long = "Two layers of 5/8\" type X gypsum board, joints staggered, taped and \
                    finished to level 4, to the underside of the deck above, both sides";
        let id = p.ed.new_keynote(&keynote("A3", long)).unwrap();
        let note = keynoted("{keynote}", Some(id), V(60.0, 40.0));
        let note = p.ed.doc.add_sheet_annotation(p.sheet, note).unwrap();
        let table = PaperTable::new(TableSource::Keynotes, V(20.0, 280.0));
        let mut sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let rows = |p: &Plan, sheet: &Sheet| {
            let on = SheetFields::at(&p.ed.doc, sheet, p.sheet);
            let texts = crate::sheet_tables::texts(&on, &table);
            let boxes = crate::sheet_tables::boxes(&on, &table);
            assert_eq!(texts.rows.len(), boxes.cells.len());
            (texts.rows, boxes.cells[0][0].size().y)
        };
        let (now, tall) = rows(&p, &sheet);
        let lines: Vec<&str> = now[0][1].split('\n').collect();
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.join(" "), long);
        let height = p.ed.doc.draft_style().text_height;
        let want = drift_draft::table::row_height(lines.len(), height);
        assert!((tall - want).abs() < 1e-9);
        // The page is drawn without a note being typed: the legend has it still.
        sheet.annotations.remove(&note);
        assert_eq!(rows(&p, &sheet).0, now);
        // All of it is printed, none of it shrunk.
        let a = SheetAnnotation::Table(table.clone());
        p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap();
        let page = p.page(p.sheet);
        let printed = texts(&page);
        for line in &lines {
            let found = printed.iter().find(|t| t.0 == *line);
            assert!(found.is_some(), "{line} in {printed:?}");
        }
    }

    #[test]
    fn a_note_reads_the_view_it_names() {
        let mut p = plan();
        let crop = drift_core::Bounds {
            min: V(0.0, 0.0),
            max: V(100.0, 100.0),
        };
        let other =
            p.ed.doc
                .add_view(drift_core::View::new("Stair", crop, 20.0));
        let mut s = p.ed.doc.sheet(p.other).unwrap().clone();
        s.fields.number = "A-201".into();
        p.ed.doc.set_sheet(p.other, s);
        let all = "{view} {view_scale} {view_number}/{view_sheet}";
        let read = |p: &Plan, view| {
            let names = Named {
                view,
                keynote: None,
            };
            let leaders = [SheetLeader::through(p.port, drift_core::Anchor::Point(p.a))];
            SheetFields::of(&p.ed.doc, p.ed.doc.sheet(p.sheet).unwrap())
                .fill(all, &leaders, names)
                .into_owned()
        };
        // Naming none, its leader's; naming one on no sheet, its name and scale.
        assert_eq!(read(&p, None), "Plan 1:10 1/–");
        let stair = |port| Some(ViewRef { view: other, port });
        assert_eq!(read(&p, stair(None)), "Stair 1:20 –/–");
        // On another sheet, twice, the second at a scale of its own.
        let mut s = p.ed.doc.sheet(p.other).unwrap().clone();
        let first = s.viewports.len();
        for x in [100.0, 200.0] {
            s.viewports
                .push(drift_core::Viewport::new(other, V(x, 100.0)));
        }
        p.ed.doc.set_sheet(p.other, s);
        let sheet = p.ed.doc.sheet(p.other).unwrap().clone();
        let mut placed = p.ed.doc.placed_views(&sheet).remove(first + 1);
        (placed.own, placed.scale) = (true, 5.0);
        p.ed.doc.set_placed_view(p.other, first + 1, &placed);
        let mut placed =
            p.ed.doc
                .placed_views(p.ed.doc.sheet(p.other).unwrap())
                .remove(first + 1);
        placed.scale = 5.0;
        p.ed.doc.set_placed_view(p.other, first + 1, &placed);
        let port = p.ed.doc.tie_viewport(p.other, first + 1);
        let n = first + 1;
        assert_eq!(read(&p, stair(None)), format!("Stair 1:20 {n}/A-201"));
        assert_eq!(read(&p, stair(port)), format!("Stair 1:5 {}/A-201", n + 1));
    }
}
