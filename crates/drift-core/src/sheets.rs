//! Sheets: a paper size and a drawing scale, a view of the sketch, a title block and a
//! revision table.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::DVec2;

use crate::QuarterTurn;
use crate::sheet_annotations::{PortId, SheetAnnotation, SheetAnnotationId};
use crate::title_template::TitleBlockTemplate;
use crate::{Bounds, LayerId, LayerLook, Rgb};

/// Stable identifier of a sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetId(pub u32);

impl std::fmt::Display for SheetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "s{}", self.0)
    }
}

/// A standard paper size (ISO A-series or ANSI), or a custom one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaperSize {
    A4,
    A3,
    A2,
    A1,
    A0,
    AnsiA,
    AnsiB,
    AnsiC,
    AnsiD,
    AnsiE,
    /// Width and height in mm (landscape: width ≥ height).
    Custom(f64, f64),
}

impl PaperSize {
    pub const STANDARD: [PaperSize; 10] = [
        PaperSize::A4,
        PaperSize::A3,
        PaperSize::A2,
        PaperSize::A1,
        PaperSize::A0,
        PaperSize::AnsiA,
        PaperSize::AnsiB,
        PaperSize::AnsiC,
        PaperSize::AnsiD,
        PaperSize::AnsiE,
    ];

    /// The long and short sides in mm.
    pub fn sides(self) -> (f64, f64) {
        const IN: f64 = crate::units::MM_PER_INCH;
        match self {
            PaperSize::A4 => (297.0, 210.0),
            PaperSize::A3 => (420.0, 297.0),
            PaperSize::A2 => (594.0, 420.0),
            PaperSize::A1 => (841.0, 594.0),
            PaperSize::A0 => (1189.0, 841.0),
            PaperSize::AnsiA => (11.0 * IN, 8.5 * IN),
            PaperSize::AnsiB => (17.0 * IN, 11.0 * IN),
            PaperSize::AnsiC => (22.0 * IN, 17.0 * IN),
            PaperSize::AnsiD => (34.0 * IN, 22.0 * IN),
            PaperSize::AnsiE => (44.0 * IN, 34.0 * IN),
            PaperSize::Custom(w, h) => (w.max(h), w.min(h)),
        }
    }

    pub fn label(self) -> String {
        match self {
            PaperSize::A4 => "A4".into(),
            PaperSize::A3 => "A3".into(),
            PaperSize::A2 => "A2".into(),
            PaperSize::A1 => "A1".into(),
            PaperSize::A0 => "A0".into(),
            PaperSize::AnsiA => "ANSI A (letter)".into(),
            PaperSize::AnsiB => "ANSI B (tabloid)".into(),
            PaperSize::AnsiC => "ANSI C".into(),
            PaperSize::AnsiD => "ANSI D".into(),
            PaperSize::AnsiE => "ANSI E".into(),
            PaperSize::Custom(w, h) => format!("{w} × {h} mm"),
        }
    }

    /// The name used in files.
    pub fn key(self) -> String {
        match self {
            PaperSize::A4 => "A4".into(),
            PaperSize::A3 => "A3".into(),
            PaperSize::A2 => "A2".into(),
            PaperSize::A1 => "A1".into(),
            PaperSize::A0 => "A0".into(),
            PaperSize::AnsiA => "ANSI-A".into(),
            PaperSize::AnsiB => "ANSI-B".into(),
            PaperSize::AnsiC => "ANSI-C".into(),
            PaperSize::AnsiD => "ANSI-D".into(),
            PaperSize::AnsiE => "ANSI-E".into(),
            PaperSize::Custom(..) => "custom".into(),
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::STANDARD.into_iter().find(|p| p.key() == key)
    }

    pub fn is_ansi(self) -> bool {
        matches!(
            self,
            PaperSize::AnsiA
                | PaperSize::AnsiB
                | PaperSize::AnsiC
                | PaperSize::AnsiD
                | PaperSize::AnsiE
        )
    }
}

/// Which title block a sheet carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TitleBlock {
    /// Drift's own: a full-width strip along the bottom, set in the Swiss manner.
    #[default]
    Modern,
    /// ISO 7200: a 180 mm block in the bottom-right corner.
    Iso,
    /// ASME Y14.1: a block along the bottom-right with the drawing number and size.
    Ansi,
    /// No title block: only the border and centring marks (what "none" meant before blank
    /// paper, so files keep it).
    Border,
    /// Blank paper: nothing drawn.
    None,
}

impl TitleBlock {
    pub const ALL: [TitleBlock; 5] = [
        TitleBlock::Modern,
        TitleBlock::Iso,
        TitleBlock::Ansi,
        TitleBlock::Border,
        TitleBlock::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TitleBlock::Modern => "Modern",
            TitleBlock::Iso => "ISO 7200",
            TitleBlock::Ansi => "ASME Y14.1",
            TitleBlock::Border => "Border only",
            TitleBlock::None => "None",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            TitleBlock::Modern => "modern",
            TitleBlock::Iso => "iso",
            TitleBlock::Ansi => "ansi",
            TitleBlock::Border => "none",
            TitleBlock::None => "blank",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }
}

/// The colours a sheet is printed and exported in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetColours {
    /// Layer and item colours, as drawn.
    #[default]
    Colour,
    /// Every colour as its luminance grey.
    Greyscale,
    /// Monochrome, as a CAD monochrome plot style: lines, text and hatch lines black, solid
    /// fills their luminance grey (so a dark fill doesn't bury the lines on it). White stays
    /// white: it is the paper's colour (lettering knocked out of a dark box).
    BlackWhite,
}

impl SheetColours {
    pub const ALL: [SheetColours; 3] = [
        SheetColours::Colour,
        SheetColours::Greyscale,
        SheetColours::BlackWhite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SheetColours::Colour => "Colour",
            SheetColours::Greyscale => "Greyscale",
            SheetColours::BlackWhite => "Black & white",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            SheetColours::Colour => "colour",
            SheetColours::Greyscale => "greyscale",
            SheetColours::BlackWhite => "mono",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == s)
    }

    /// How `c` prints: as a stroke (lines, text, hatch lines) or as an area (`fill`).
    pub fn map(self, c: Rgb, fill: bool) -> Rgb {
        match self {
            SheetColours::Colour => c,
            SheetColours::BlackWhite if !fill && c != Rgb([255, 255, 255]) => Rgb([0, 0, 0]),
            SheetColours::Greyscale | SheetColours::BlackWhite => {
                let v = luminance(c);
                Rgb([v, v, v])
            }
        }
    }
}

/// The grey a colour prints as (Rec. 601 luma, as print drivers use).
pub fn luminance(c: Rgb) -> u8 {
    let [r, g, b] = c.0.map(f64::from);
    (0.299 * r + 0.587 * g + 0.114 * b)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// One row of a revision table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Revision {
    pub rev: String,
    pub date: String,
    pub description: String,
    pub by: String,
    /// The entry of the drawing's list it is ([`Issue`]), whose text it then holds; `None`:
    /// the sheet's own.
    pub issue: Option<IssueId>,
}

impl Revision {
    /// Whether nothing is written in it.
    pub fn is_blank(&self) -> bool {
        let all = [&self.rev, &self.date, &self.description, &self.by];
        all.iter().all(|t| t.trim().is_empty())
    }
}

/// Stable identifier of one of the drawing's revisions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IssueId(pub u32);

impl std::fmt::Display for IssueId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "j{}", self.0)
    }
}

/// One of the drawing's revisions, which any of its sheets can have a row of
/// ([`Document::issues`](crate::Document::issues)).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Issue {
    pub rev: String,
    pub date: String,
    pub description: String,
    pub by: String,
    /// Who it was issued to.
    pub to: String,
    /// It has gone out: its text and its clouds aren't changed any more, until this is taken
    /// off.
    pub issued: bool,
    /// How much of its clouds the sheets draw.
    pub clouds: CloudShow,
}

/// How much of a revision's clouds is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CloudShow {
    #[default]
    All,
    TagOnly,
    Hidden,
}

impl CloudShow {
    pub const ALL: [CloudShow; 3] = [CloudShow::All, CloudShow::TagOnly, CloudShow::Hidden];

    pub fn key(self) -> &'static str {
        match self {
            CloudShow::All => "all",
            CloudShow::TagOnly => "tag",
            CloudShow::Hidden => "hidden",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            CloudShow::All => "Shown",
            CloudShow::TagOnly => "Tag only",
            CloudShow::Hidden => "Hidden",
        }
    }
}

impl Issue {
    /// The row a sheet has for it, `id` being its own.
    pub fn row(&self, id: IssueId) -> Revision {
        Revision {
            rev: self.rev.clone(),
            date: self.date.clone(),
            description: self.description.clone(),
            by: self.by.clone(),
            issue: Some(id),
        }
    }

    /// An entry that reads as `row` does.
    pub fn of(row: &Revision) -> Self {
        Self {
            rev: row.rev.clone(),
            date: row.date.clone(),
            description: row.description.clone(),
            by: row.by.clone(),
            to: String::new(),
            issued: false,
            clouds: CloudShow::All,
        }
    }

    /// Whether `row` reads just as its row would.
    pub fn reads_as(&self, row: &Revision) -> bool {
        (&self.rev, &self.date, &self.description, &self.by)
            == (&row.rev, &row.date, &row.description, &row.by)
    }
}

/// A sheet's own title block fields. Scale, sheet number and revision are filled in
/// automatically; a title or company left empty is the project's (see [`Project`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TitleFields {
    pub title: String,
    pub number: String,
    pub author: String,
    pub checked: String,
    pub date: String,
    pub company: String,
    pub material: String,
    /// What the sheet is issued for (`For permit`, `For construction`).
    pub status: String,
}

/// Which fields the title blocks carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldSet {
    /// Parts and assemblies: material.
    #[default]
    Mechanical,
    /// Buildings: client, address, project number and status.
    Architectural,
}

impl FieldSet {
    pub const ALL: [FieldSet; 2] = [FieldSet::Mechanical, FieldSet::Architectural];

    pub fn label(self) -> &'static str {
        match self {
            FieldSet::Mechanical => "Mechanical",
            FieldSet::Architectural => "Architectural",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            FieldSet::Mechanical => "mechanical",
            FieldSet::Architectural => "architectural",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// What every sheet of the drawing shares: the project it is for (Revit's Project
/// Information). A sheet's own title or company, where set, wins over the project's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Project {
    /// The project's name: the title on every sheet.
    pub name: String,
    pub number: String,
    pub client: String,
    pub address: String,
    pub company: String,
    pub fields: FieldSet,
    /// What the files of sheets exported one by one are called, with the sheets' `{fields}`;
    /// empty for their numbers and names.
    pub file_names: String,
    /// The fields of its own every sheet has, in order.
    pub custom: Vec<CustomField>,
}

/// A field of the drawing's own that every sheet has (#805): Phase, Consultant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomField {
    pub name: String,
    /// What a sheet with none of its own reads.
    pub value: String,
}

impl Project {
    /// What custom field `name` reads on `sheet`: the sheet's own value, else the drawing's.
    /// `None` if there is no such field.
    pub fn custom_text(&self, sheet: &Sheet, name: &str) -> Option<String> {
        let field = self.custom.iter().find(|f| f.name == name)?;
        let own = sheet.custom.get(name).filter(|v| !v.trim().is_empty());
        Some(own.unwrap_or(&field.value).clone())
    }
}

/// Common sheet statuses, offered when setting one.
pub const STATUSES: [&str; 7] = [
    "Preliminary",
    "For review",
    "For approval",
    "For permit",
    "For tender",
    "For construction",
    "As built",
];

/// Where a view sits on the paper: its middle and its size, in paper millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFrame {
    pub at: DVec2,
    pub size: DVec2,
}

impl ViewFrame {
    pub fn bounds(&self) -> Bounds {
        Bounds {
            min: self.at - self.size * 0.5,
            max: self.at + self.size * 0.5,
        }
    }
}

/// Stable identifier of a view (`w1`: `v` is taken by variables).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ViewId(pub u32);

impl std::fmt::Display for ViewId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "w{}", self.0)
    }
}

/// The shape of a detail view's crop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailShape {
    /// The circle in the view's crop, which is square.
    #[default]
    Circle,
    Rectangle,
}

impl DetailShape {
    pub fn key(self) -> &'static str {
        match self {
            DetailShape::Circle => "circle",
            DetailShape::Rectangle => "rectangle",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [DetailShape::Circle, DetailShape::Rectangle]
            .into_iter()
            .find(|d| d.key() == s)
    }
}

/// What makes a view a detail of another: its crop's outline is drawn, with its letter, on
/// the view it was called out from.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    /// The view it was called out from. `None` once that is gone: the detail stays, with no
    /// callout.
    pub parent: Option<ViewId>,
    /// Its letter (`A`).
    pub label: String,
    pub shape: DetailShape,
    /// Where the letter sits round the outline (radians counter-clockwise from +x).
    pub angle: f64,
    /// Set for a callout that is a bubble, its number over its sheet, in place of the letter:
    /// how long the leader to it is (paper mm), straight out from the outline along `angle`.
    pub bubble: Option<f64>,
    pub set: crate::MarkSet,
}

/// The longest leader a callout's bubble has (paper mm).
pub const BUBBLE_LEADER_MAX: f64 = 500.0;

impl Detail {
    pub fn new(parent: ViewId, label: impl Into<String>) -> Self {
        Self {
            parent: Some(parent),
            label: label.into(),
            shape: DetailShape::Circle,
            angle: std::f64::consts::FRAC_PI_4,
            bubble: None,
            set: crate::MarkSet::default(),
        }
    }

    /// The name a detail has until it is given another.
    pub fn name(label: &str) -> String {
        format!("Detail {label}")
    }
}

/// A detail's outline on the view it was called out from.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailCallout {
    /// The detail view.
    pub view: ViewId,
    /// Its middle and half its size, in world mm.
    pub center: DVec2,
    pub half: DVec2,
    pub shape: DetailShape,
    pub angle: f64,
    /// Its letter, the sheet it is on when that is another one, and what is written beside it.
    pub text: String,
    /// What is drawn in place of that, for a bubble.
    pub bubble: Option<CalloutBubble>,
}

/// A detail callout's bubble.
#[derive(Clone, Debug, PartialEq)]
pub struct CalloutBubble {
    /// How long the leader to it is (paper mm).
    pub leader: f64,
    /// The detail's number on its sheet, and that sheet's.
    pub number: String,
    pub sheet: String,
    /// Written beside it.
    pub note: String,
}

/// The `n`th detail letter (from 0): `A`…`Z` less I, O and Q (ASME Y14.3), then `AA`….
pub fn detail_letter(n: usize) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHJKLMNPRSTUVWXYZ";
    let mut n = n + 1;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(LETTERS[n % LETTERS.len()]);
        n /= LETTERS.len();
    }
    out.iter().rev().map(|b| char::from(*b)).collect()
}

/// The scale (1 : n) a detail of a view at 1 : `parent` starts at: the standard scale nearest
/// twice the size, and never smaller than that.
pub fn detail_scale(parent: f64, imperial: bool) -> f64 {
    let want = parent / 2.0;
    standard_scales(imperial)
        .into_iter()
        .filter(|n| *n <= want * (1.0 + 1e-9) && *n >= want * 0.5)
        .fold(None, |best: Option<f64>, n| {
            Some(best.map_or(n, |b| b.max(n)))
        })
        .unwrap_or(want)
        .clamp(*SCALE_RANGE.start(), *SCALE_RANGE.end())
}

/// Whether two scales (1 : n) are the same one.
pub fn same_scale(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1e-9)
}

/// A view of the model: a named crop rectangle in model space, at a scale. It is drawn on
/// the canvas and placed on sheets (several, if need be); reframing it changes every sheet
/// it is on, but where a placement has a [`Framing`] of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// Its title (`Plan`, `Detail A`), written under it on a sheet; may be empty.
    pub name: String,
    /// The drawing scale, 1 : `scale`.
    pub scale: f64,
    /// The world point at the middle of the crop.
    pub center: DVec2,
    /// The crop's width and height in world mm.
    pub size: DVec2,
    /// Show dimensions (ordinates included) in this view.
    pub dimensions: bool,
    /// Show notes and callouts in this view.
    pub notes: bool,
    /// Show construction geometry in this view on sheets: thin, light dashed guides (off by
    /// default; points and an import's fill edges stay out).
    pub construction: bool,
    /// Show the crop and its name on the canvas (Revit's "Crop Region Visible"). Crops never
    /// print.
    pub crop_visible: bool,
    /// Layers left out of this view on sheets and in exports (Revit's visibility/graphics),
    /// whatever their visibility in the model.
    pub hidden_layers: BTreeSet<LayerId>,
    /// How some layers look in this view on sheets, where that isn't as they do in the
    /// drawing. (One with nothing set isn't kept.)
    pub layer_looks: BTreeMap<LayerId, LayerLook>,
    /// Things of the model left out of this view on sheets, one by one.
    pub hidden_things: BTreeSet<crate::ViewThing>,
    /// How single things look in this view on sheets, over what they have themselves (kept for
    /// one that is hidden).
    pub thing_looks: BTreeMap<crate::ViewThing, LayerLook>,
    /// Show fills and hatches in this view on sheets.
    pub fills: bool,
    /// Show the model's text (the Text tool's) in this view on sheets.
    pub texts: bool,
    /// Show the marks of the doors, windows and openings in this view on sheets.
    pub opening_marks: bool,
    /// Set for a detail view.
    pub detail: Option<Detail>,
    /// The template it follows, whose settings it has (see
    /// [`Document::view_templates`](crate::Document::view_templates)).
    pub template: Option<crate::ViewTemplateId>,
}

impl View {
    pub fn new(name: impl Into<String>, crop: Bounds, scale: f64) -> Self {
        Self {
            name: name.into(),
            scale,
            center: crop.center(),
            size: crop.size(),
            dimensions: true,
            notes: true,
            construction: false,
            crop_visible: true,
            hidden_layers: BTreeSet::new(),
            layer_looks: BTreeMap::new(),
            hidden_things: BTreeSet::new(),
            thing_looks: BTreeMap::new(),
            fills: true,
            texts: true,
            opening_marks: false,
            detail: None,
            template: None,
        }
    }

    /// Whether it shows a circle rather than its whole crop.
    pub fn is_round(&self) -> bool {
        self.detail
            .as_ref()
            .is_some_and(|d| d.shape == DetailShape::Circle)
    }

    /// With its Dimensions and Notes switches set as a new view's are (#426): on at the
    /// annotation scale `drawing_scale`, the scale the model's dimensions and notes are laid out
    /// for (and the canvas previews), off at any other, where they would crowd or spread. A
    /// view at another scale gets the sheet's own, brought onto it once.
    #[must_use]
    pub fn annotated_for(mut self, drawing_scale: f64) -> Self {
        let on = same_scale(self.scale, drawing_scale);
        self.dimensions = on;
        self.notes = on;
        self
    }

    /// Whether its Dimensions and Notes switches are as [`Self::annotated_for`] sets them for
    /// `drawing_scale`: not set by hand since, so they may follow its scale (#426).
    pub fn has_default_switches(&self, drawing_scale: f64) -> bool {
        let on = same_scale(self.scale, drawing_scale);
        self.dimensions == on && self.notes == on
    }

    /// Whether it shows the model's dimensions or notes at a scale other than the annotation
    /// scale `drawing_scale`, which they are laid out for (#426).
    pub fn annotated_off_scale(&self, drawing_scale: f64) -> bool {
        (self.dimensions || self.notes) && !same_scale(self.scale, drawing_scale)
    }

    /// As a document keeps it: a round detail's crop is square.
    pub(crate) fn settled(mut self) -> Self {
        if self.is_round() && self.size.x != self.size.y {
            self.size = DVec2::splat(self.size.min_element());
        }
        self.thing_looks
            .retain(|t, look| t.takes_look() && !look.is_empty());
        if let Some(d) = &mut self.detail {
            d.bubble = d.bubble.filter(|l| (0.0..=BUBBLE_LEADER_MAX).contains(l));
            if !d.set.holds() {
                d.set.coarsest = None;
            }
        }
        self
    }

    /// The crop in world mm.
    pub fn crop(&self) -> Bounds {
        Bounds {
            min: self.center - self.size * 0.5,
            max: self.center + self.size * 0.5,
        }
    }

    /// Its name, or `View` if it has none.
    pub fn title(&self) -> &str {
        match self.name.trim() {
            "" => "View",
            n => n,
        }
    }

    /// Its size on paper (mm): the crop at the scale.
    pub fn paper_size(&self) -> DVec2 {
        self.size / self.scale
    }
}

/// A view placed on a sheet (a viewport): which view, where its middle is on the paper, and
/// how it is labelled there. Its size on the paper is the view's crop at the view's scale, or
/// its own ([`Self::framing`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Viewport {
    pub view: ViewId,
    /// The middle of its frame on the paper (mm).
    pub at: DVec2,
    /// Write the title and scale under the view.
    pub title: bool,
    /// Draw the frame's outline.
    pub border: bool,
    /// What the sheet's annotations name it by, once one is tied to it (see
    /// [`Document::tie_viewport`](crate::Document::tie_viewport)). A document gives every
    /// viewport one when it is placed; `None` only on a sheet read from an older file, until
    /// its views are placed, removed or put in another order or one of them is given a
    /// number (from then on every viewport of the sheet has one).
    pub id: Option<PortId>,
    /// Its number on the sheet, in its title's ring and in the marks that point at its view:
    /// kept once it is typed, or once the sheet's views are placed, removed or put in
    /// another order, so none of that renumbers it. `None`: by its place among the sheet's
    /// views (see [`Sheet::view_numbers`]), as every file before numbers were kept has it.
    pub number: Option<String>,
    /// How its title is set up, where it has one.
    pub caption: Caption,
    /// Its own crop and scale, where they aren't the view's.
    pub framing: Option<Framing>,
    /// The colours it prints in; `None` is the sheet's.
    pub colours: Option<SheetColours>,
    /// All of it at half strength.
    pub halftone: bool,
    /// Its own paper isn't drawn, so what is under it on the sheet shows. (Never of a round
    /// detail, whose paper is what hides its corners.)
    pub clear: bool,
    /// How far it is turned on the paper, about its middle.
    pub turn: QuarterTurn,
}

/// A placement's own crop and scale, and the switches that go by its scale. The rest of what
/// it shows is the view's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    /// 1 : `scale`.
    pub scale: f64,
    /// The middle of the crop (world mm).
    pub center: DVec2,
    /// The crop's size (world mm).
    pub size: DVec2,
    pub dimensions: bool,
    pub notes: bool,
}

impl Framing {
    /// Whether a frame can be drawn by it.
    pub fn holds(&self) -> bool {
        self.scale.is_finite()
            && self.scale > 0.0
            && self.center.is_finite()
            && self.size.is_finite()
            && self.size.min_element() > 0.0
    }

    /// With its switches as a new view's are at its scale (see [`View::annotated_for`]).
    #[must_use]
    pub(crate) fn annotated_for(mut self, drawing_scale: f64) -> Self {
        let on = same_scale(self.scale, drawing_scale);
        (self.dimensions, self.notes) = (on, on);
        self
    }

    /// Whether its switches weren't set by hand (see [`View::has_default_switches`]).
    pub(crate) fn has_default_switches(&self, drawing_scale: f64) -> bool {
        *self == self.annotated_for(drawing_scale)
    }

    /// What takes `was`'s place, as [`Document::set_view`](crate::Document::set_view) has it
    /// for a view: a new scale brings the switches along while they aren't set by hand.
    pub(crate) fn after(self, was: &Self, drawing_scale: f64) -> Self {
        if !same_scale(was.scale, self.scale)
            && was.has_default_switches(drawing_scale)
            && (self.dimensions, self.notes) == (was.dimensions, was.notes)
        {
            self.annotated_for(drawing_scale)
        } else {
            self
        }
    }
}

/// How a placed view's title is set up; as it is by default, a title is under the frame's
/// lower left: the view's name over a rule that fits it, and its scale.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caption {
    /// How far it is from its usual spot (paper mm).
    pub offset: DVec2,
    /// Its own text, in place of the view's name; empty for the name.
    pub text: String,
    /// The rule's length (paper mm); `None` fits the text.
    pub rule: Option<f64>,
    /// A scale bar under the scale.
    pub bar: bool,
    /// A line naming the sheets with something on them that refers to the view.
    pub references: bool,
}

/// The longest rule a view's title has (paper mm).
pub const MOST_RULE: f64 = 1000.0;

impl Viewport {
    pub fn new(view: ViewId, at: DVec2) -> Self {
        Self {
            view,
            at,
            title: false,
            border: false,
            id: None,
            number: None,
            caption: Caption::default(),
            framing: None,
            colours: None,
            halftone: false,
            clear: false,
            turn: QuarterTurn::None,
        }
    }

    /// How big its frame is on the paper (mm), showing `view`.
    pub fn paper_size(&self, view: &View) -> DVec2 {
        self.turn.sides(self.framed(view).paper_size())
    }

    /// `view`, which it shows, as it shows it: in its own crop and scale if it has them.
    pub fn framed<'a>(&self, view: &'a View) -> Cow<'a, View> {
        let Some(f) = &self.framing else {
            return Cow::Borrowed(view);
        };
        let mut view = view.clone();
        (view.scale, view.center, view.size) = (f.scale, f.center, f.size);
        (view.dimensions, view.notes) = (f.dimensions, f.notes);
        Cow::Owned(view.settled())
    }
}

/// The most characters a view's number holds: what its ring has room for.
pub const VIEW_NUMBER_LENGTH: usize = 6;

/// The numbers of views in order, given the one each keeps (`None`, or blank, for one that
/// keeps none): the one place a view's number is worked out (see [`Sheet::view_numbers`]).
pub fn view_numbers_of<'a>(kept: impl Iterator<Item = Option<&'a str>>) -> Vec<String> {
    let mut taken: BTreeSet<&str> = BTreeSet::new();
    // (A number kept twice counts for the first: see `Sheet::settle_annotations`.)
    let kept: Vec<Option<&str>> = kept
        .map(|n| n.filter(|n| !n.trim().is_empty() && taken.insert(n)))
        .collect();
    let mut next = 0_u32;
    kept.into_iter()
        .map(|n| match n {
            Some(n) => n.to_owned(),
            None => loop {
                next += 1;
                let n = next.to_string();
                if !taken.contains(n.as_str()) {
                    break n;
                }
            },
        })
        .collect()
}

/// Whether `number`, trimmed, is one a view can keep: not blank, at most
/// [`VIEW_NUMBER_LENGTH`] characters, and none of them a control character.
fn view_number_fits(number: &str) -> bool {
    !number.is_empty()
        && number.chars().count() <= VIEW_NUMBER_LENGTH
        && !number.chars().any(char::is_control)
}

/// Why a view can't have the number typed for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewNumberError {
    /// Nothing was typed.
    Blank,
    /// More than [`VIEW_NUMBER_LENGTH`] characters.
    Long,
    /// Another view on the sheet has it.
    Taken,
}

/// A viewport with its view: everything needed to draw it, move it and crop it on a sheet.
/// Made by [`Document::placed_views`](crate::Document::placed_views), and written back with
/// [`Document::set_placed_view`](crate::Document::set_placed_view).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedView {
    pub id: ViewId,
    pub name: String,
    pub scale: f64,
    /// The world point at the middle of the frame.
    pub center: DVec2,
    /// Where it sits on the paper.
    pub frame: ViewFrame,
    pub dimensions: bool,
    pub notes: bool,
    pub construction: bool,
    /// Layers this view leaves out.
    pub hidden_layers: BTreeSet<LayerId>,
    /// How some layers look in it.
    pub layer_looks: BTreeMap<LayerId, LayerLook>,
    pub hidden_things: BTreeSet<crate::ViewThing>,
    pub thing_looks: BTreeMap<crate::ViewThing, LayerLook>,
    pub fills: bool,
    pub texts: bool,
    pub opening_marks: bool,
    pub title: bool,
    pub border: bool,
    /// The viewport's id, if the sheet's annotations name it (not changed by [`Self::apply`]).
    pub port: Option<PortId>,
    /// Its number on the sheet (see [`Sheet::view_numbers`]). Written back by
    /// [`Document::set_placed_view`](crate::Document::set_placed_view), not by
    /// [`Self::apply`]: whether it is free is the sheet's to say.
    pub number: String,
    /// How its title is set up.
    pub caption: Caption,
    /// The sheets that refer to it (their numbers), where its title says so. Worked out by
    /// [`Document::placed_views`](crate::Document::placed_views); never written back.
    pub referenced_on: Vec<String>,
    /// Set for a detail view.
    pub detail: Option<Detail>,
    /// Whether its crop, scale, `dimensions` and `notes` are this placement's own, rather
    /// than the view's (see [`Viewport::framing`]).
    pub own: bool,
    /// How it prints here (see [`Viewport::colours`] and the two after it).
    pub colours: Option<SheetColours>,
    pub halftone: bool,
    pub clear: bool,
    /// How far it is turned on the paper ([`Viewport::turn`]). Its frame is as it lies there.
    pub turn: QuarterTurn,
}

impl PlacedView {
    pub fn new(id: ViewId, view: &View, port: &Viewport) -> Self {
        let view = port.framed(view);
        Self {
            id,
            name: view.name.clone(),
            scale: view.scale,
            center: view.center,
            frame: ViewFrame {
                at: port.at,
                size: port.turn.sides(view.paper_size()),
            },
            dimensions: view.dimensions,
            notes: view.notes,
            construction: view.construction,
            hidden_layers: view.hidden_layers.clone(),
            layer_looks: view.layer_looks.clone(),
            hidden_things: view.hidden_things.clone(),
            thing_looks: view.thing_looks.clone(),
            fills: view.fills,
            texts: view.texts,
            opening_marks: view.opening_marks,
            title: port.title,
            border: port.border,
            port: port.id,
            number: port.number.clone().unwrap_or_default(),
            caption: port.caption.clone(),
            referenced_on: Vec::new(),
            detail: view.detail.clone(),
            own: port.framing.is_some(),
            colours: port.colours,
            halftone: port.halftone,
            clear: port.clear,
            turn: port.turn,
        }
    }

    /// Its crop in world mm.
    pub fn crop(&self) -> Bounds {
        let half = self.turn.sides(self.frame.size) * self.scale * 0.5;
        Bounds {
            min: self.center - half,
            max: self.center + half,
        }
    }

    /// Whether it shows a circle rather than its whole frame.
    pub fn is_round(&self) -> bool {
        self.detail
            .as_ref()
            .is_some_and(|d| d.shape == DetailShape::Circle)
    }

    /// Where a model point is on the paper (mm), through this view.
    pub fn to_paper(&self, world: DVec2) -> DVec2 {
        self.frame.at + self.turn.apply(world - self.center) / self.scale
    }

    /// The way `v` in the model runs on the paper, as long as it was.
    pub fn paper_way(&self, v: DVec2) -> DVec2 {
        self.turn.apply(v)
    }

    /// The way `v` on the paper runs in the model, as long as it was.
    pub fn model_way(&self, v: DVec2) -> DVec2 {
        self.turn.undo(v)
    }

    /// The model point at a paper point (mm), through this view (inside its frame or not).
    pub fn to_world(&self, paper: DVec2) -> DVec2 {
        self.center + self.turn.undo(paper - self.frame.at) * self.scale
    }

    /// `view` and `port` changed to match this. With a crop and scale of its own, the view's
    /// stay as they are; and so they do as it lets go of its own, to go by them again.
    pub fn apply(&self, view: &mut View, port: &mut Viewport) {
        view.name.clone_from(&self.name);
        let size = self.turn.sides(self.frame.size) * self.scale;
        let had = port.framing.take().is_some();
        if self.own {
            port.framing = Some(Framing {
                scale: self.scale,
                center: self.center,
                size,
                dimensions: self.dimensions,
                notes: self.notes,
            });
        } else if !had {
            view.scale = self.scale;
            view.center = self.center;
            view.size = size;
            view.dimensions = self.dimensions;
            view.notes = self.notes;
        }
        view.construction = self.construction;
        view.hidden_layers.clone_from(&self.hidden_layers);
        view.layer_looks.clone_from(&self.layer_looks);
        view.layer_looks.retain(|_, look| !look.is_empty());
        view.hidden_things.clone_from(&self.hidden_things);
        view.thing_looks.clone_from(&self.thing_looks);
        view.fills = self.fills;
        view.texts = self.texts;
        view.opening_marks = self.opening_marks;
        view.detail.clone_from(&self.detail);
        port.at = self.frame.at;
        port.title = self.title;
        port.border = self.border;
        port.caption.clone_from(&self.caption);
        port.colours = self.colours;
        port.halftone = self.halftone;
        port.clear = self.clear;
        port.turn = self.turn;
    }

    /// What its title on the sheet says: its own text, or its name.
    pub fn caption_text(&self) -> &str {
        match self.caption.text.trim() {
            "" => self.title(),
            own => own,
        }
    }

    /// Its name, or `View` if it has none.
    pub fn title(&self) -> &str {
        match self.name.trim() {
            "" => "View",
            n => n,
        }
    }
}

/// The scale for a title block: the views' scale if they share one, else `As shown` (`-`
/// with none), written for a drawing in feet and inches if `imperial`.
pub fn scale_text(scales: impl IntoIterator<Item = f64>, imperial: bool) -> String {
    let mut scales = scales.into_iter();
    match scales.next() {
        None => "-".into(),
        Some(first) if scales.all(|s| s == first) => scale_label(first, imperial),
        Some(_) => "As shown".into(),
    }
}

/// Something on a sheet that can be locked or grouped there: a view placed on it, by its
/// viewport's id, or an annotation of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SheetItem {
    View(PortId),
    Annotation(SheetAnnotationId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub paper: PaperSize,
    pub portrait: bool,
    /// Whether tables list it (a sheet index, a revision list, a view list).
    pub listed: bool,
    /// Whether it is among the sheets exported and printed, until they are chosen anew.
    pub exported: bool,
    /// The views placed on the sheet, in drawing order.
    pub viewports: Vec<Viewport>,
    pub title_block: TitleBlock,
    /// A title block template (#445), drawn instead of the built-in `title_block` while that
    /// is the template's [`fallback`](TitleBlockTemplate::fallback): see [`Self::template`].
    /// Shared, as many sheets carry the same one.
    pub template: Option<Arc<TitleBlockTemplate>>,
    /// The title block master it follows, whose title block those two then are.
    pub master: Option<crate::SheetMasterId>,
    pub fields: TitleFields,
    pub revisions: Vec<Revision>,
    /// The colours it prints and exports in (and shows in the sheet preview).
    pub colours: SheetColours,
    /// The notes, leaders and dimensions placed on this sheet (#432): its own, shown nowhere
    /// else. Each is tied only to viewports of this sheet that have an id; a sheet kept in a
    /// document always is so (see [`Self::settle_annotations`]).
    pub annotations: BTreeMap<SheetAnnotationId, SheetAnnotation>,
    /// The order its annotations are drawn in, the undermost first, once one has been
    /// arranged; empty while they are in the order their kinds are drawn in. Read it through
    /// [`Self::drawing_order`], which places the ones made since.
    pub order: Vec<SheetAnnotationId>,
    /// What is locked: it stays where it is and stays on the sheet, until it is unlocked.
    /// Said by the editor alone; a view or a sheet deleted from the drawing goes all the same.
    pub locked: BTreeSet<SheetItem>,
    /// What is picked together. Each thing is in one at most, and each has two or more.
    pub groups: Vec<BTreeSet<SheetItem>>,
    /// The group it is in among the drawing's sheets (Plans, Details); empty for none.
    pub set_group: String,
    /// Its own values of the project's custom fields, by name.
    pub custom: BTreeMap<String, String>,
}

impl Sheet {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            paper: PaperSize::A3,
            portrait: false,
            listed: true,
            exported: true,
            viewports: Vec::new(),
            title_block: TitleBlock::Modern,
            template: None,
            master: None,
            fields: TitleFields::default(),
            revisions: Vec::new(),
            colours: SheetColours::Colour,
            annotations: BTreeMap::new(),
            order: Vec::new(),
            locked: BTreeSet::new(),
            groups: Vec::new(),
            set_group: String::new(),
            custom: BTreeMap::new(),
        }
    }

    /// Its annotations in the order they are drawn while none has been arranged: regions,
    /// tables,
    /// linework and symbols, then notes and dimensions, each kind in the order it was made.
    fn default_order(&self) -> Vec<SheetAnnotationId> {
        let mut ids: Vec<SheetAnnotationId> = self.annotations.keys().copied().collect();
        ids.sort_by_key(|id| (self.tier(*id), *id));
        ids
    }

    /// Which kind `id` is drawn with ([`SheetAnnotation::tier`]).
    fn tier(&self, id: SheetAnnotationId) -> u8 {
        self.annotations.get(&id).map_or(0, SheetAnnotation::tier)
    }

    /// Its annotations in the order they are drawn, the undermost first (so the last one
    /// under the pointer is the one seen). One made since they were arranged goes just under
    /// the lowest of a kind drawn over its own, or on top if there is none: a new fill never
    /// lands on a note.
    pub fn drawing_order(&self) -> Vec<SheetAnnotationId> {
        if self.order.is_empty() {
            return self.default_order();
        }
        let mut seen = BTreeSet::new();
        let mut out: Vec<SheetAnnotationId> = self
            .order
            .iter()
            .copied()
            .filter(|id| self.annotations.contains_key(id) && seen.insert(*id))
            .collect();
        for id in self.default_order() {
            if seen.insert(id) {
                let tier = self.tier(id);
                let at = out.iter().position(|o| self.tier(*o) > tier);
                out.insert(at.unwrap_or(out.len()), id);
            }
        }
        out
    }

    /// Draw its annotations in the order `ids`, the undermost first.
    pub fn set_drawing_order(&mut self, ids: Vec<SheetAnnotationId>) {
        self.order = ids;
        self.tidy_order();
    }

    /// Keep [`Self::order`] to what is on the sheet, each once, and to nothing while it says
    /// what they are drawn in anyway. Returns whether it changed.
    pub(crate) fn tidy_order(&mut self) -> bool {
        if self.order.is_empty() {
            return false;
        }
        let was = std::mem::take(&mut self.order);
        let mut seen = BTreeSet::new();
        self.order = was
            .iter()
            .copied()
            .filter(|id| self.annotations.contains_key(id) && seen.insert(*id))
            .collect();
        if self.drawing_order() == self.default_order() {
            self.order.clear();
        }
        self.order != was
    }

    /// The viewport with id `port`, and its index.
    pub fn port(&self, port: PortId) -> Option<(usize, &Viewport)> {
        self.viewports
            .iter()
            .enumerate()
            .find(|(_, p)| p.id == Some(port))
    }

    /// Every view's number on the sheet, in the order of its viewports: the one it keeps,
    /// else the lowest whole number from 1 that no view keeps and no earlier view without
    /// one took. So a sheet whose views keep none numbers them 1, 2, 3 in order, and no two
    /// views ever show the same number.
    pub fn view_numbers(&self) -> Vec<String> {
        view_numbers_of(self.viewports.iter().map(|p| p.number.as_deref()))
    }

    /// Viewport `index`'s number (see [`Self::view_numbers`]).
    pub fn view_number(&self, index: usize) -> Option<String> {
        self.view_numbers().into_iter().nth(index)
    }

    /// The lowest whole number from 1 that no view on the sheet has: a newly placed view's.
    pub fn free_view_number(&self) -> String {
        let taken = self.view_numbers();
        (1_u32..)
            .map(|n| n.to_string())
            .find(|n| !taken.contains(n))
            .unwrap_or_default()
    }

    /// Keep every view's number as it is now, so that placing, removing or reordering views
    /// renumbers none.
    pub fn keep_view_numbers(&mut self) {
        let numbers = self.view_numbers();
        for (p, n) in self.viewports.iter_mut().zip(numbers) {
            p.number = Some(n);
        }
    }

    /// `text` as viewport `index`'s number: trimmed, and refused if it is blank, too long or
    /// another view's on this sheet.
    pub fn checked_view_number(&self, index: usize, text: &str) -> Result<String, ViewNumberError> {
        // (A control character is never part of one.)
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let text = text.trim();
        if text.is_empty() {
            return Err(ViewNumberError::Blank);
        }
        if text.chars().count() > VIEW_NUMBER_LENGTH {
            return Err(ViewNumberError::Long);
        }
        let taken = self
            .view_numbers()
            .iter()
            .enumerate()
            .any(|(i, n)| i != index && n == text);
        if taken {
            return Err(ViewNumberError::Taken);
        }
        Ok(text.to_owned())
    }

    /// Give viewport `index` the number `text` (see [`Self::checked_view_number`]). The
    /// other views keep theirs.
    pub fn set_view_number(&mut self, index: usize, text: &str) -> Result<(), ViewNumberError> {
        let number = self.checked_view_number(index, text)?;
        if index < self.viewports.len() {
            self.keep_view_numbers();
        }
        if let Some(p) = self.viewports.get_mut(index) {
            p.number = Some(number);
        }
        Ok(())
    }

    /// Put the viewports in another order: `order[i]` is the index, as they are now, of the
    /// one that comes to place `i` (the last is drawn over the others). Every view keeps its
    /// number. Nothing happens unless `order` names each viewport once.
    pub fn reorder_views(&mut self, order: &[usize]) {
        let n = self.viewports.len();
        let mut seen = BTreeSet::new();
        if order.len() != n || !order.iter().all(|i| *i < n && seen.insert(*i)) {
            return;
        }
        self.keep_view_numbers();
        let was = std::mem::take(&mut self.viewports);
        self.viewports = order.iter().filter_map(|i| was.get(*i).cloned()).collect();
    }

    /// Make the sheet consistent, as a document keeps it: no two viewports share an id or a
    /// number (a later one loses its own; so does one whose number is blank, longer than
    /// [`VIEW_NUMBER_LENGTH`] or not plain text, and its number is by its place again; a
    /// number has no space before or after it), and no annotation is tied to a viewport the
    /// sheet doesn't have, to geometry that is gone or to geometry it no longer fits (`tie` says which ties
    /// to the model hold: see [`Document::settle_sheet`](crate::Document::settle_sheet)). A
    /// dimension tied to what is gone goes; a note loses those leaders and keeps its text.
    /// The order they are drawn in lets go of what is gone.
    /// Returns whether anything changed.
    pub fn settle_annotations(
        &mut self,
        tie: &dyn Fn(crate::sheet_annotations::Tie) -> bool,
    ) -> bool {
        let mut changed = false;
        let mut seen = BTreeSet::new();
        for p in &mut self.viewports {
            if let Some(id) = p.id
                && !seen.insert(id)
            {
                p.id = None;
                changed = true;
            }
        }
        let mut numbers = BTreeSet::new();
        for p in &mut self.viewports {
            let Some(n) = &p.number else {
                continue;
            };
            let trimmed = n.trim();
            if !view_number_fits(trimmed) || !numbers.insert(trimmed.to_owned()) {
                p.number = None;
                changed = true;
            } else if trimmed.len() != n.len() {
                p.number = Some(trimmed.to_owned());
                changed = true;
            }
        }
        if self.annotations.is_empty() {
            let tidied = self.tidy_items();
            return self.tidy_order() || tidied || changed;
        }
        let port = |p: PortId| seen.contains(&p);
        let ids: Vec<SheetAnnotationId> = self.annotations.keys().copied().collect();
        for id in ids {
            let a = &self.annotations[&id];
            match a.surviving(&port, tie) {
                Some(kept) if kept == *a => {}
                Some(kept) => {
                    self.annotations.insert(id, kept);
                    changed = true;
                }
                None => {
                    self.annotations.remove(&id);
                    changed = true;
                }
            }
        }
        let tidied = self.tidy_items();
        self.tidy_order() || tidied || changed
    }

    /// Whether `item` is on the sheet.
    pub fn has_item(&self, item: SheetItem) -> bool {
        match item {
            SheetItem::View(p) => self.port(p).is_some(),
            SheetItem::Annotation(a) => self.annotations.contains_key(&a),
        }
    }

    /// Viewport `index`, as something to lock or group (one without an id is neither).
    pub fn view_item(&self, index: usize) -> Option<SheetItem> {
        self.viewports.get(index)?.id.map(SheetItem::View)
    }

    /// The group `item` is in.
    pub fn group_of(&self, item: SheetItem) -> Option<&BTreeSet<SheetItem>> {
        self.groups.iter().find(|g| g.contains(&item))
    }

    /// Whether `item` is locked, or grouped with something that is.
    pub fn is_locked(&self, item: SheetItem) -> bool {
        self.locked.contains(&item)
            || self
                .group_of(item)
                .is_some_and(|g| !g.is_disjoint(&self.locked))
    }

    /// Make `items` a group, taking them out of the ones they are in. Nothing happens with
    /// fewer than two.
    pub fn group(&mut self, items: BTreeSet<SheetItem>) {
        if items.len() < 2 {
            return;
        }
        for g in &mut self.groups {
            g.retain(|i| !items.contains(i));
        }
        self.groups.push(items);
        self.tidy_items();
    }

    /// Take apart every group with one of `items` in it.
    pub fn ungroup(&mut self, items: &BTreeSet<SheetItem>) {
        self.groups.retain(|g| g.is_disjoint(items));
    }

    /// Keep what is locked and grouped to what is on the sheet, each in one group at most,
    /// and no group to fewer than two. Returns whether anything changed.
    pub(crate) fn tidy_items(&mut self) -> bool {
        if self.locked.is_empty() && self.groups.is_empty() {
            return false;
        }
        let locked = std::mem::take(&mut self.locked);
        let groups = std::mem::take(&mut self.groups);
        let mut taken = BTreeSet::new();
        let kept_locked = locked.iter().copied().filter(|i| self.has_item(*i));
        let kept_locked = kept_locked.collect();
        let mut kept_groups = Vec::new();
        for g in &groups {
            let kept: BTreeSet<SheetItem> = g
                .iter()
                .copied()
                .filter(|i| self.has_item(*i) && !taken.contains(i))
                .collect();
            if kept.len() > 1 {
                taken.extend(kept.iter().copied());
                kept_groups.push(kept);
            }
        }
        (self.locked, self.groups) = (kept_locked, kept_groups);
        self.locked != locked || self.groups != groups
    }

    /// The title block template it is drawn with, if any: the one it carries, while its
    /// built-in title block is still that template's fallback. (A Drift that doesn't know
    /// templates keeps the template but shows and changes only the built-in one; a change
    /// there lets the template go.)
    pub fn template(&self) -> Option<&TitleBlockTemplate> {
        self.template
            .as_deref()
            .filter(|t| t.fallback() == self.title_block)
    }

    /// Draw it with `template`, or with its built-in title block again (`None`): one of its own, so
    /// that it follows no master.
    pub fn set_template(&mut self, template: Option<Arc<TitleBlockTemplate>>) {
        if let Some(t) = &template {
            self.title_block = t.fallback();
        }
        (self.template, self.master) = (template, None);
    }

    /// Draw it with the built-in `title_block`, letting any template and master go.
    pub fn set_title_block(&mut self, title_block: TitleBlock) {
        self.title_block = title_block;
        (self.template, self.master) = (None, None);
    }

    /// Its title block fields with the project's filled in where its own are empty.
    pub fn fields_with(&self, project: &Project) -> TitleFields {
        let mut f = self.fields.clone();
        if f.title.trim().is_empty() {
            f.title.clone_from(&project.name);
        }
        if f.company.trim().is_empty() {
            f.company.clone_from(&project.company);
        }
        f
    }

    /// Paper width and height in mm, oriented.
    pub fn size(&self) -> DVec2 {
        let (long, short) = self.paper.sides();
        if self.portrait {
            DVec2::new(short, long)
        } else {
            DVec2::new(long, short)
        }
    }

    /// The latest revision's name, if any.
    pub fn revision(&self) -> Option<&str> {
        self.revisions.last().map(|r| r.rev.as_str())
    }
}

/// Preferred drawing scales (1 : n), smallest first. `fit_scale` picks from these.
pub const PREFERRED_SCALES: [f64; 22] = [
    0.1, 0.2, 0.5, 1.0, 2.0, 2.5, 5.0, 10.0, 20.0, 25.0, 50.0, 75.0, 100.0, 125.0, 200.0, 250.0,
    500.0, 1000.0, 2000.0, 2500.0, 5000.0, 10000.0,
];

/// Architectural scales (inches on paper to a foot, and full size and larger as inches to an
/// inch), as 1 : n and as they are written, the largest drawing first.
pub const ARCHITECTURAL_SCALES: [(f64, &str); 15] = [
    (0.5, "2\" = 1\""),
    (1.0, "1\" = 1\""),
    (2.0, "6\" = 1'-0\""),
    (4.0, "3\" = 1'-0\""),
    (8.0, "1-1/2\" = 1'-0\""),
    (12.0, "1\" = 1'-0\""),
    (16.0, "3/4\" = 1'-0\""),
    (24.0, "1/2\" = 1'-0\""),
    (32.0, "3/8\" = 1'-0\""),
    (48.0, "1/4\" = 1'-0\""),
    (64.0, "3/16\" = 1'-0\""),
    (96.0, "1/8\" = 1'-0\""),
    (128.0, "3/32\" = 1'-0\""),
    (192.0, "1/16\" = 1'-0\""),
    (384.0, "1/32\" = 1'-0\""),
];

/// Engineering (civil) scales: an inch on paper to so many feet.
pub const ENGINEERING_SCALES: [(f64, &str); 8] = [
    (120.0, "1\" = 10'"),
    (240.0, "1\" = 20'"),
    (360.0, "1\" = 30'"),
    (480.0, "1\" = 40'"),
    (600.0, "1\" = 50'"),
    (720.0, "1\" = 60'"),
    (1200.0, "1\" = 100'"),
    (2400.0, "1\" = 200'"),
];

/// The smallest and largest n a scale (1 : n) may have.
pub const SCALE_RANGE: std::ops::RangeInclusive<f64> = 0.001..=100_000.0;

/// One group of the scale list: its name and its scales (1 : n), the largest drawing first.
#[derive(Clone, Debug, PartialEq)]
pub struct ScaleGroup {
    pub name: &'static str,
    pub scales: Vec<f64>,
}

/// The one scale list, for the drawing scale, views and underlays: the groups for the
/// drawing's units first (architectural and engineering for feet and inches, else metric).
pub fn scale_list(imperial: bool) -> Vec<ScaleGroup> {
    let metric = ScaleGroup {
        name: "Metric",
        scales: PREFERRED_SCALES.to_vec(),
    };
    let arch = ScaleGroup {
        name: "Architectural",
        scales: ARCHITECTURAL_SCALES.iter().map(|(n, _)| *n).collect(),
    };
    let eng = ScaleGroup {
        name: "Engineering",
        scales: ENGINEERING_SCALES.iter().map(|(n, _)| *n).collect(),
    };
    if imperial {
        vec![arch, eng, metric]
    } else {
        vec![metric, arch, eng]
    }
}

/// The standard scales, the largest drawing first: metric, or (for imperial drawings) the
/// architectural and engineering scales.
pub fn standard_scales(imperial: bool) -> Vec<f64> {
    if imperial {
        imperial_scales().collect()
    } else {
        PREFERRED_SCALES.to_vec()
    }
}

fn imperial_scales() -> impl Iterator<Item = f64> {
    ARCHITECTURAL_SCALES
        .iter()
        .map(|(n, _)| *n)
        .chain(ENGINEERING_SCALES.iter().map(|(n, _)| *n))
}

/// The largest preferred scale (smallest `n`) at which `extent` (world mm) fits in `room`
/// (paper mm): from the architectural and engineering scales for a drawing in feet and
/// inches, else the metric ones.
pub fn fit_scale(extent: DVec2, room: DVec2, imperial: bool) -> f64 {
    let fits = |n: &f64| extent.x / n <= room.x && extent.y / n <= room.y;
    if imperial {
        imperial_scales().find(fits).unwrap_or(2400.0)
    } else {
        PREFERRED_SCALES
            .into_iter()
            .find(fits)
            .unwrap_or(PREFERRED_SCALES[PREFERRED_SCALES.len() - 1])
    }
}

/// The scale for a new view of `extent` (world mm) in `room` (paper mm): the drawing scale
/// `preferred` when the drawing fits at it, so the view prints what the canvas shows, else
/// the largest standard scale that fits.
pub fn new_view_scale(extent: DVec2, room: DVec2, imperial: bool, preferred: f64) -> f64 {
    let fits = preferred.is_finite()
        && SCALE_RANGE.contains(&preferred)
        && extent.x / preferred <= room.x
        && extent.y / preferred <= room.y;
    if fits {
        preferred
    } else {
        fit_scale(extent, room, imperial)
    }
}

/// A scale as it is written on a drawing in its units: `1:50`, `2:1`, `1/4" = 1'-0"`,
/// `1" = 20'`, `1" = 1"`. A drawing in feet and inches writes full, half and double size
/// the architectural way, and so any scale that is a whole number of sixteenths of an inch
/// to the foot, whole inches to the inch, or an inch to a whole ten feet or more.
pub fn scale_label(n: f64, imperial: bool) -> String {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0);
    let listed = ENGINEERING_SCALES
        .iter()
        .chain(
            ARCHITECTURAL_SCALES
                .iter()
                .filter(|(m, _)| imperial || *m > 2.0),
        )
        .find(|(m, _)| near(*m, n));
    if let Some((_, label)) = listed {
        return (*label).to_owned();
    }
    let trim = |v: f64| {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    if imperial && n.is_finite() && n > 0.0 {
        // Inches on paper to an inch, when that's a whole number.
        let per_inch = 1.0 / n;
        if per_inch >= 1.0 && near(per_inch, per_inch.round()) {
            return format!("{}\" = 1\"", per_inch.round());
        }
        // Inches on paper to a foot, in sixteenths.
        let per_foot = 12.0 / n;
        let sixteenths = per_foot * 16.0;
        if per_foot < 12.0 && sixteenths >= 1.0 && near(sixteenths, sixteenths.round()) {
            return format!("{}\" = 1'-0\"", inch_fraction(sixteenths.round() as u64));
        }
        // An inch to so many feet.
        let feet = n / 12.0;
        if feet >= 10.0 && near(feet, feet.round()) {
            return format!("1\" = {}'", feet.round());
        }
    }
    if n < 1.0 {
        format!("{}:1", trim(1.0 / n))
    } else {
        format!("1:{}", trim(n))
    }
}

/// `sixteenths` of an inch written as an architect would: `3/8`, `1-1/2`, `5`.
fn inch_fraction(sixteenths: u64) -> String {
    let (whole, mut num) = (sixteenths / 16, sixteenths % 16);
    let mut den = 16;
    while num > 0 && num % 2 == 0 {
        num /= 2;
        den /= 2;
    }
    match (whole, num) {
        (w, 0) => w.to_string(),
        (0, n) => format!("{n}/{den}"),
        (w, n) => format!("{w}-{n}/{den}"),
    }
}

/// Why a typed scale was refused, in words for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScaleError(pub String);

impl std::fmt::Display for ScaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A typed scale, as n in 1 : n: `1:75`, `2:1`, `75` (1:75), or paper `=` model lengths
/// (`3/8" = 1'-0"`, `1/2"=1'`, `1/4 = 1'`, `1" = 20'`, `2" = 1"`, `10 mm = 1 m`). A bare
/// paper length reads in inches when the model length is in feet or inches, else in the
/// model length's unit.
pub fn parse_scale(text: &str) -> Result<f64, ScaleError> {
    use crate::units::{Dim, LengthFormat};
    let text = text.trim();
    let bad = || {
        ScaleError(format!(
            "Not a scale: {text}. Try 1:50, 2:1 or 1/4\" = 1'-0\""
        ))
    };
    if text.is_empty() {
        return Err(ScaleError(
            "Type a scale, such as 1:50 or 1/4\" = 1'-0\"".into(),
        ));
    }
    let number = |s: &str| -> Result<f64, ScaleError> {
        let q = crate::expr::parse(s.trim())
            .and_then(|e| e.eval(&|_| None, LengthFormat::Millimetre))
            .map_err(|_| bad())?;
        if q.dim.is_none() {
            Ok(q.value)
        } else {
            Err(bad())
        }
    };
    let n = if let Some((a, b)) = text.split_once(':') {
        number(b)? / number(a)?
    } else if let Some((paper, model)) = text.split_once('=') {
        let unit = |s: &str| {
            let s = s.trim().to_ascii_lowercase();
            if s.contains('\'') || s.contains('"') || s.ends_with("ft") || s.ends_with("in") {
                Some(LengthFormat::Inch)
            } else if s.ends_with("mm") {
                Some(LengthFormat::Millimetre)
            } else if s.ends_with("cm") {
                Some(LengthFormat::Centimetre)
            } else if s.ends_with('m') {
                Some(LengthFormat::Metre)
            } else {
                None
            }
        };
        // A bare number reads in the other side's unit (inches against feet and inches).
        let default = unit(model).or_else(|| unit(paper)).unwrap_or_default();
        let length = |s: &str| -> Result<f64, ScaleError> {
            let q = crate::expr::parse(s.trim())
                .and_then(|e| e.eval(&|_| None, default))
                .map_err(|_| bad())?;
            if q.dim.is_none() {
                Ok(q.value * default.mm_per_unit())
            } else if q.dim == Dim::LENGTH {
                Ok(q.value)
            } else {
                Err(bad())
            }
        };
        length(model)? / length(paper)?
    } else {
        number(text)?
    };
    if !n.is_finite() || n <= 0.0 {
        return Err(ScaleError(format!(
            "A scale has to be more than zero: {text}"
        )));
    }
    if !SCALE_RANGE.contains(&n) {
        return Err(ScaleError(format!(
            "Out of range: {text} (from 1000:1 to 1:100000)"
        )));
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_view_shows_the_models_annotations_only_at_the_annotation_scale() {
        let crop = Bounds {
            min: DVec2::ZERO,
            max: DVec2::new(1000.0, 500.0),
        };
        // At the scale they are laid out for: on, as they print what the canvas shows.
        let at = View::new("Plan", crop, 50.0).annotated_for(50.0);
        assert!(at.dimensions && at.notes);
        assert!(!at.annotated_off_scale(50.0));
        // At any other: off, so they don't crowd or spread (#426).
        let other = View::new("Detail", crop, 20.0).annotated_for(50.0);
        assert!(!other.dimensions && !other.notes);
        assert!(!other.annotated_off_scale(50.0));
        // Turned back on there, it is off its scale.
        let on = View {
            notes: true,
            ..other
        };
        assert!(on.annotated_off_scale(50.0));
        // The same scale, give or take rounding.
        assert!(same_scale(50.0, 50.0 + 1e-9));
        assert!(!same_scale(50.0, 48.0));
    }

    #[test]
    fn colour_modes() {
        let red = Rgb([255, 0, 0]);
        let navy = Rgb([0, 0, 128]);
        let white = Rgb([255, 255, 255]);
        assert_eq!(luminance(red), 76);
        assert_eq!(luminance(white), 255);
        assert_eq!(luminance(Rgb([0, 0, 0])), 0);
        // Colour leaves everything alone.
        assert_eq!(SheetColours::Colour.map(red, false), red);
        assert_eq!(SheetColours::Colour.map(navy, true), navy);
        // Greyscale: lines and fills alike, by luminance.
        assert_eq!(SheetColours::Greyscale.map(red, false), Rgb([76, 76, 76]));
        assert_eq!(SheetColours::Greyscale.map(navy, true), Rgb([15, 15, 15]));
        // Fills keep their contrast: a light fill stays lighter than a dark one.
        let pale = Rgb([0xd0, 0xe0, 0xff]);
        assert!(SheetColours::Greyscale.map(pale, true).0[0] > 200);
        // Black & white: every stroke black, fills grey; white (paper) stays white, so
        // lettering knocked out of a dark box still reads.
        for c in [red, navy, Rgb([255, 255, 0])] {
            assert_eq!(SheetColours::BlackWhite.map(c, false), Rgb([0, 0, 0]));
        }
        assert_eq!(SheetColours::BlackWhite.map(white, false), white);
        assert_eq!(SheetColours::BlackWhite.map(red, true), Rgb([76, 76, 76]));
        assert_eq!(SheetColours::BlackWhite.map(white, true), white);
        for c in SheetColours::ALL {
            assert_eq!(SheetColours::parse(c.key()), Some(c));
        }
        assert_eq!(SheetColours::parse("sepia"), None);
        assert_eq!(Sheet::new("A").colours, SheetColours::Colour);
    }

    #[test]
    fn sizes_scales_and_labels() {
        let mut s = Sheet::new("Sheet 1");
        assert_eq!(s.size(), DVec2::new(420.0, 297.0));
        s.portrait = true;
        assert_eq!(s.size(), DVec2::new(297.0, 420.0));
        assert!((PaperSize::AnsiB.sides().0 - 431.8).abs() < 1e-9);
        assert_eq!(PaperSize::parse("ANSI-D"), Some(PaperSize::AnsiD));
        assert_eq!(scale_label(50.0, false), "1:50");
        assert_eq!(scale_label(0.5, false), "2:1");
        assert_eq!(scale_label(1.0, false), "1:1");
        assert_eq!(scale_label(2.0, false), "1:2");
        // Architectural and engineering scales are written their own way.
        assert_eq!(scale_label(48.0, false), "1/4\" = 1'-0\"");
        assert_eq!(scale_label(96.0, true), "1/8\" = 1'-0\"");
        assert_eq!(scale_label(240.0, false), "1\" = 20'");
        // In feet and inches, full, half and double size too.
        assert_eq!(scale_label(1.0, true), "1\" = 1\"");
        assert_eq!(scale_label(2.0, true), "6\" = 1'-0\"");
        assert_eq!(scale_label(0.5, true), "2\" = 1\"");
        // The foot-based scales are none of the metric ones.
        for (n, _) in ARCHITECTURAL_SCALES.iter().filter(|(n, _)| *n > 2.0) {
            assert!(!PREFERRED_SCALES.contains(n), "{n}");
        }
        for (n, _) in &ENGINEERING_SCALES {
            assert!(!PREFERRED_SCALES.contains(n), "{n}");
        }
        // A 40 ft × 30 ft plan on a 24 × 36 sheet's drawing area fits at 1/4" = 1'-0" in
        // feet and inches, at 1:50 in millimetres.
        let plan = DVec2::new(40.0 * 304.8, 30.0 * 304.8);
        let room = DVec2::new(800.0, 560.0);
        assert_eq!(fit_scale(plan, room, true), 24.0);
        assert_eq!(fit_scale(plan * 2.0, room, true), 48.0);
        assert_eq!(fit_scale(plan * 2.0, room, false), 50.0);
        assert_eq!(
            fit_scale(DVec2::new(120.0, 80.0), DVec2::new(380.0, 230.0), false),
            0.5
        );
        assert_eq!(
            fit_scale(
                DVec2::new(12_000.0, 8000.0),
                DVec2::new(380.0, 230.0),
                false
            ),
            50.0
        );
        // Nothing fits: the smallest preferred scale.
        assert_eq!(
            fit_scale(DVec2::splat(1.0e12), DVec2::splat(1.0), false),
            PREFERRED_SCALES[PREFERRED_SCALES.len() - 1]
        );
    }

    #[test]
    fn typed_scales() {
        let ok = |t: &str, n: f64| {
            let got = parse_scale(t).unwrap_or_else(|e| panic!("{t}: {e}"));
            assert!((got - n).abs() < 1e-9 * n.max(1.0), "{t}: {got} not {n}");
        };
        ok("1:75", 75.0);
        ok(" 1 : 75 ", 75.0);
        ok("2:1", 0.5);
        ok("1:2.5", 2.5);
        ok("75", 75.0);
        ok("3/8\" = 1'-0\"", 32.0);
        ok("1/2\"=1'", 24.0);
        ok("1/4 = 1'", 48.0);
        ok("1-1/2\" = 1'", 8.0);
        ok("5\" = 1'-0\"", 2.4);
        ok("1\" = 20'", 240.0);
        ok("1\" = 1\"", 1.0);
        ok("2\" = 1\"", 0.5);
        ok("10 mm = 1 m", 100.0);
        ok("1 = 50", 50.0);
        for bad in [
            "", "0:1", "1:0", "-1:50", "1:-50", "abc", "1:x", "0", "1 = 0'", "1:1e9", "1mm:2",
        ] {
            assert!(parse_scale(bad).is_err(), "{bad}");
        }
        // Every listed scale reads back from its label, in either units.
        for imperial in [false, true] {
            for g in scale_list(imperial) {
                for n in g.scales {
                    let label = scale_label(n, imperial);
                    ok(&label, n);
                }
            }
        }
        // Custom scales are written canonically.
        assert_eq!(
            scale_label(parse_scale("1/2\"=1'").unwrap(), true),
            "1/2\" = 1'-0\""
        );
        assert_eq!(scale_label(2.4, true), "5\" = 1'-0\"");
        assert_eq!(scale_label(37.0, true), "1:37");
        assert_eq!(scale_label(37.0, false), "1:37");
        assert_eq!(scale_label(0.25, true), "4\" = 1\"");
        assert_eq!(scale_label(1800.0, true), "1\" = 150'");
    }

    #[test]
    fn new_views_prefer_the_drawing_scale() {
        let room = DVec2::new(380.0, 230.0);
        // A 2 m × 1 m part fits at 1:20: kept, though 1:10 fits too.
        assert_eq!(
            new_view_scale(DVec2::new(2000.0, 1000.0), room, false, 20.0),
            20.0
        );
        // It doesn't fit at 1:5: the largest standard scale that does.
        assert_eq!(
            new_view_scale(DVec2::new(2000.0, 1000.0), room, false, 5.0),
            10.0
        );
        assert_eq!(
            new_view_scale(DVec2::new(2000.0, 1000.0), room, false, f64::NAN),
            10.0
        );
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;

    #[test]
    fn detail_letters_and_scales() {
        assert_eq!(detail_letter(0), "A");
        assert_eq!(detail_letter(8), "J");
        assert_eq!(detail_letter(22), "Z");
        assert_eq!(detail_letter(23), "AA");
        assert_eq!(detail_scale(48.0, true), 24.0);
        assert_eq!(detail_scale(10.0, false), 5.0);
        assert_eq!(detail_scale(100.0, false), 50.0);
    }
}
