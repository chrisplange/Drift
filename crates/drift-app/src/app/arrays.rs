//! Arrays in the Inspector (#874). With geometry picked, the Array section sets one out and
//! shows the copies on the canvas as a preview: nothing enters the drawing or its undo
//! history until Apply (#455). The array made follows its source; picked by its copies or its
//! source, it shows the same fields, each changing it at once, and handles on the canvas.
//!
//! Either is set on the canvas too, by the Array tool ([`drift_edit::tools`]): the base point
//! to the pointer is the spacing.

use crate::app::inspector::Skeleton;
use std::rc::Rc;

use drift_core::{
    Across, Amount, AnnotationId, Array, ArrayBase, ArrayId, ArrayKind, ArrayLayout, ArrayTie,
    ArrayTies, EntityId, InstanceId, PathSizing, Sizing, SketchItem, Steps, TextId,
};
use drift_edit::arrays::{CanvasSet, OnCanvas, RowBy};

use crate::*;

/// Which array the section makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ArrayMode {
    #[default]
    Linear,
    Circular,
    Path,
}

impl ArrayMode {
    fn kind(self) -> ArrayKind {
        match self {
            ArrayMode::Linear => ArrayKind::Linear,
            ArrayMode::Circular => ArrayKind::Circular,
            ArrayMode::Path => ArrayKind::Path,
        }
    }
}

/// What a row is sized by; the third of count, spacing and length follows. (Along a path, the
/// length is what there is of it: so many, evenly.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SizeBy {
    /// Count and spacing.
    #[default]
    Spacing,
    /// Count and whole length.
    Length,
    /// The most the spacing may be and the whole length.
    Fill,
}

/// The fields' text, so they take expressions and units. Each kind of array has its own, so
/// looking at another leaves them as they are.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ArrayFields {
    pub(crate) mode: ArrayMode,
    pub(crate) size_by: SizeBy,
    pub(crate) linear_count: String,
    pub(crate) spacing: String,
    pub(crate) length: String,
    pub(crate) direction: String,
    pub(crate) clear: bool,
    pub(crate) circular_count: String,
    pub(crate) angle: String,
    pub(crate) cx: String,
    pub(crate) cy: String,
    /// A second direction, and what it is when it is on.
    pub(crate) grid: bool,
    pub(crate) path_size_by: SizeBy,
    pub(crate) path_count: String,
    pub(crate) path_spacing: String,
    /// Along a path: the copies turn with it, and go against the way it is drawn.
    pub(crate) align: bool,
    pub(crate) reverse: bool,
    pub(crate) across: AcrossFields,
}

/// The fields of a grid's second direction.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AcrossFields {
    pub(crate) size_by: SizeBy,
    pub(crate) rows: String,
    pub(crate) spacing: String,
    pub(crate) length: String,
    /// From the first direction.
    pub(crate) angle: String,
    pub(crate) clear: bool,
}

impl Default for ArrayFields {
    fn default() -> Self {
        Self {
            mode: ArrayMode::Linear,
            size_by: SizeBy::Spacing,
            linear_count: "3".into(),
            spacing: "20".into(),
            length: "100".into(),
            direction: "0".into(),
            clear: false,
            circular_count: "6".into(),
            angle: "360".into(),
            cx: "0".into(),
            cy: "0".into(),
            grid: false,
            path_size_by: SizeBy::Spacing,
            path_count: "3".into(),
            path_spacing: "20".into(),
            align: true,
            reverse: false,
            across: AcrossFields {
                size_by: SizeBy::Spacing,
                rows: "3".into(),
                spacing: "20".into(),
                length: "40".into(),
                angle: "90".into(),
                clear: false,
            },
        }
    }
}

impl ArrayFields {
    /// Show the fields of another kind.
    fn choose(&mut self, mode: ArrayMode) {
        self.mode = mode;
        let unset = ArrayFields::default();
        // (Not set yet, those along a path are the row's.)
        if mode == ArrayMode::Path
            && (self.path_size_by, &self.path_count, &self.path_spacing)
                == (unset.path_size_by, &unset.path_count, &unset.path_spacing)
        {
            self.path_size_by = self.size_by;
            self.path_count = self.linear_count.clone();
            self.path_spacing = self.spacing.clone();
        }
    }

    /// Take the fields `from` has for the kind it is, leaving the other kinds'.
    fn take(&mut self, from: ArrayFields) {
        self.mode = from.mode;
        match from.mode {
            ArrayMode::Linear => {
                self.size_by = from.size_by;
                self.linear_count = from.linear_count;
                self.spacing = from.spacing;
                self.length = from.length;
                self.direction = from.direction;
                self.clear = from.clear;
                self.grid = from.grid;
                // (Without a second direction, it says only what one would start as.)
                if from.grid {
                    self.across = from.across;
                }
            }
            ArrayMode::Circular => {
                self.circular_count = from.circular_count;
                self.angle = from.angle;
                (self.cx, self.cy) = (from.cx, from.cy);
            }
            ArrayMode::Path => {
                self.path_size_by = from.path_size_by;
                self.path_count = from.path_count;
                self.path_spacing = from.path_spacing;
                self.align = from.align;
            }
        }
    }
}

/// The Array section: its fields, and the preview.
#[derive(Default)]
pub(crate) struct ArrayUi {
    pub(crate) fields: ArrayFields,
    /// The base point chosen for the array being set out.
    base: ArrayBase,
    /// The arrays the Inspector shows, while one of their fields is being typed into.
    editing: std::collections::BTreeMap<ArrayId, Editing>,
    /// Open the fold and bring it into view (Modify → Linear / Circular array).
    pub(crate) reveal: bool,
    /// The preview is on: from the Modify menu, the palette or the rail, or any change made
    /// in the section. Apply, Cancel and Esc end it.
    pub(crate) active: bool,
    /// The last layout whose fields all worked out, previewed while one is being fixed.
    last_good: Option<(ArrayLayout, Steps)>,
    /// What the canvas draws, and the frame the section last drew it for.
    preview: Option<Preview>,
    /// The frame the section was last drawn in (with something picked).
    drawn: u64,
}

/// An array's fields being typed into: good only while that array is shown, frame after
/// frame, as it was.
struct Editing {
    frame: u64,
    was: ArrayFields,
    fields: ArrayFields,
}

/// The preview's copies, and what they were worked out from.
struct Preview {
    frame: u64,
    key: PreviewKey,
    items: Rc<Vec<SketchItem>>,
}

/// What a preview depends on: the steps, the picks and the drawing's revision.
#[derive(PartialEq)]
struct PreviewKey {
    steps: Steps,
    ids: Rc<[EntityId]>,
    instances: Vec<InstanceId>,
    texts: Vec<TextId>,
    notes: Vec<AnnotationId>,
    revision: u64,
}

impl ArrayUi {
    /// Open the section on an array and start its preview (Modify → Linear / Circular
    /// array).
    pub(crate) fn open(&mut self, circular: bool) {
        let mode = if circular {
            ArrayMode::Circular
        } else {
            ArrayMode::Linear
        };
        if mode != self.fields.mode {
            self.last_good = None;
        }
        self.fields.mode = mode;
        self.reveal = true;
        self.active = true;
    }

    /// End the preview, leaving the drawing as it is. True if one was on.
    pub(crate) fn cancel(&mut self) -> bool {
        self.last_good = None;
        self.preview = None;
        self.base = ArrayBase::default();
        std::mem::take(&mut self.active)
    }

    /// End a preview whose section is no longer drawn (the picks went, or the Inspector
    /// closed), so it doesn't come back by itself.
    pub(crate) fn drop_unseen(&mut self, frame: u64) {
        if self.active && !self.reveal && self.drawn + 1 < frame {
            self.cancel();
        }
    }

    /// The preview's copies, if the section drew them this frame or the last (the panels
    /// come before the canvas, but a floating one may not).
    pub(crate) fn preview_items(&self, frame: u64) -> Option<Rc<Vec<SketchItem>>> {
        self.preview
            .as_ref()
            .filter(|p| self.active && p.frame + 1 >= frame)
            .map(|p| p.items.clone())
    }
}

/// The picks an array copies: curves, block copies, and the texts and notes picked with them.
type Picks = (Rc<[EntityId]>, Vec<InstanceId>, drift_edit::picks::Riders);

/// The values an array's fields show, exactly (their text rounds): its own, and for what its
/// layout doesn't say, what that comes to.
#[derive(Clone, Default)]
struct Exact {
    linear_count: Amount,
    spacing: Amount,
    length: Amount,
    direction: Amount,
    circular_count: Amount,
    angle: Amount,
    cx: Amount,
    cy: Amount,
    rows: Amount,
    row_spacing: Amount,
    row_length: Amount,
    row_angle: Amount,
    path_count: Amount,
    path_spacing: Amount,
}

/// What was done in an array's fields.
#[derive(Default)]
struct Touched {
    /// Any of them changed, by typing too.
    changed: bool,
    /// A choice was made or a field left: an array already made takes them.
    settled: bool,
    enter: bool,
    esc: bool,
}

/// How wide the fields' names are.
const LABEL_WIDTH: f32 = 72.0;

/// An array's fields. `bad` says why one doesn't work out: it is red then, with the reason on
/// hover.
fn array_fields(
    ui: &mut egui::Ui,
    f: &mut ArrayFields,
    bad: &dyn Fn(&str, Kind) -> Option<String>,
) -> Touched {
    let mut t = Touched::default();
    let modes = [
        (ArrayMode::Linear, "Linear"),
        (ArrayMode::Circular, "Circular"),
        (ArrayMode::Path, "Path"),
    ];
    if let Some(mode) = theme::segmented(ui, f.mode, &modes) {
        f.choose(mode);
        (t.changed, t.settled) = (true, true);
    }
    ui.add_space(6.0);
    let mut field = |ui: &mut egui::Ui, label: &str, text: &mut String, kind: Kind, tip: &str| {
        let error = bad(text, kind);
        let red = ui.visuals().error_fg_color;
        let response = ui
            .horizontal(|ui| {
                let size = egui::vec2(LABEL_WIDTH, ui.spacing().interact_size.y);
                let left = egui::Layout::left_to_right(egui::Align::Center);
                let label = ui.allocate_ui_with_layout(size, left, |ui| {
                    ui.set_min_width(LABEL_WIDTH);
                    ui.label(label)
                });
                theme::field(
                    ui,
                    egui::TextEdit::singleline(text)
                        .desired_width(ui.available_width())
                        .text_color_opt(error.is_some().then_some(red)),
                )
                .labelled_by(label.inner.id)
            })
            .inner;
        let tip = error.as_deref().unwrap_or(tip);
        let response = if tip.is_empty() {
            response
        } else {
            response.on_hover_text(tip)
        };
        if response.lost_focus() {
            t.enter |= ui.input(|i| i.key_pressed(Key::Enter));
            t.esc |= ui.input(|i| i.key_pressed(Key::Escape));
            t.settled = true;
        }
        t.changed |= response.changed();
    };
    // (A choice, not a field typed into.)
    let mut chosen = false;
    let count = "How many, the original too; takes an expression, as in ceil(Width / (16in)) + 1";
    match f.mode {
        ArrayMode::Linear => {
            let own = RowFields {
                size_by: &mut f.size_by,
                count: ("Count", &mut f.linear_count, count),
                spacing: &mut f.spacing,
                length: &mut f.length,
                angle: ("Direction", &mut f.direction, "0° is to the right, 90° up"),
                clear: &mut f.clear,
            };
            chosen |= row_fields(ui, own, &mut field);
            ui.add_space(4.0);
            if theme::checkbox(ui, &mut f.grid, "Second direction")
                .on_hover_text("Rows of the row, for a grid")
                .changed()
            {
                chosen = true;
                // (Not set yet, the rows are as far apart as the copies.)
                let unset = f.across == ArrayFields::default().across;
                if f.grid && unset && f.size_by != SizeBy::Length {
                    f.across.spacing = f.spacing.clone();
                }
            }
            if f.grid {
                let x = &mut f.across;
                let rows = "How many rows, the first too";
                let turn = "From the first direction: 90° is square, anything else slants";
                let second = RowFields {
                    size_by: &mut x.size_by,
                    count: ("Rows", &mut x.rows, rows),
                    spacing: &mut x.spacing,
                    length: &mut x.length,
                    angle: ("Angle", &mut x.angle, turn),
                    clear: &mut x.clear,
                };
                ui.push_id("across", |ui| chosen |= row_fields(ui, second, &mut field));
            }
        }
        ArrayMode::Path => {
            let by = [
                (SizeBy::Spacing, "Spacing"),
                (SizeBy::Length, "Evenly"),
                (SizeBy::Fill, "Fill"),
            ];
            let picked = theme::segmented(ui, f.path_size_by, &by);
            ui.add_space(6.0);
            let next = "Along the path, from each to the next. Those past its end are left off";
            let most = "The most the spacing may be: as many as it takes, evenly";
            let every = &mut f.path_spacing;
            if f.path_size_by != SizeBy::Fill {
                field(ui, "Count", &mut f.path_count, Kind::Number, count);
            }
            match f.path_size_by {
                SizeBy::Spacing => field(ui, "Every", every, Kind::Length, next),
                SizeBy::Fill => field(ui, "At most", every, Kind::Length, most),
                SizeBy::Length => {}
            }
            if let Some(by) = picked {
                (f.path_size_by, chosen) = (by, true);
            }
            chosen |= theme::checkbox(ui, &mut f.align, "Turn with the path")
                .on_hover_text("Off, the copies stay the way the original is")
                .changed();
            chosen |= theme::checkbox(ui, &mut f.reverse, "Other way")
                .on_hover_text("From the original along the path the other way")
                .changed();
        }
        ArrayMode::Circular => {
            let round = "360° spreads the copies evenly round the full circle";
            field(ui, "Count", &mut f.circular_count, Kind::Number, count);
            field(ui, "Angle", &mut f.angle, Kind::Angle, round);
            field(ui, "Center X", &mut f.cx, Kind::Length, "");
            field(ui, "Center Y", &mut f.cy, Kind::Length, "");
        }
    }
    t.changed |= chosen;
    t.settled |= chosen;
    t
}

/// The fields a row is set by: a name, the text and a tip for those that differ between a
/// row and a grid's second direction.
struct RowFields<'a> {
    size_by: &'a mut SizeBy,
    count: (&'a str, &'a mut String, &'a str),
    spacing: &'a mut String,
    length: &'a mut String,
    angle: (&'a str, &'a mut String, &'a str),
    clear: &'a mut bool,
}

/// Draws a field: its name, its text, what it takes and its tip.
type DrawField<'a> = &'a mut dyn FnMut(&mut egui::Ui, &str, &mut String, Kind, &str);

/// A row's fields. Whether a choice was made in them.
fn row_fields(ui: &mut egui::Ui, f: RowFields<'_>, field: DrawField<'_>) -> bool {
    let by = [
        (SizeBy::Spacing, "Spacing"),
        (SizeBy::Length, "Length"),
        (SizeBy::Fill, "Fill"),
    ];
    let picked = theme::segmented(ui, *f.size_by, &by);
    ui.add_space(6.0);
    let (name, text, tip) = f.count;
    let length = "From the first to the last";
    match f.size_by {
        SizeBy::Spacing => {
            field(ui, name, text, Kind::Number, tip);
            let next = "From each to the next";
            field(ui, "Every", f.spacing, Kind::Length, next);
        }
        SizeBy::Length => {
            field(ui, name, text, Kind::Number, tip);
            field(ui, "Over", f.length, Kind::Length, length);
        }
        SizeBy::Fill => {
            let most = "The most the spacing may be: as many as it takes, evenly";
            field(ui, "At most", f.spacing, Kind::Length, most);
            field(ui, "Over", f.length, Kind::Length, length);
        }
    }
    let (name, text, tip) = f.angle;
    field(ui, name, text, Kind::Angle, tip);
    let mut chosen = picked.is_some();
    if let Some(by) = picked {
        *f.size_by = by;
    }
    if *f.size_by != SizeBy::Length {
        chosen |= theme::checkbox(ui, f.clear, "Clear gap between copies")
            .on_hover_text("The spacing is the gap left, not center to center")
            .changed();
    }
    chosen
}

/// A row's sizing from its fields.
fn sizing_of(
    by: SizeBy,
    count: impl Fn() -> Result<Amount, String>,
    spacing: impl Fn() -> Result<Amount, String>,
    length: impl Fn() -> Result<Amount, String>,
) -> Result<Sizing, String> {
    Ok(match by {
        SizeBy::Spacing => Sizing::Spacing {
            count: count()?,
            spacing: spacing()?,
        },
        SizeBy::Length => Sizing::Length {
            count: count()?,
            length: length()?,
        },
        SizeBy::Fill => Sizing::Fill {
            most: spacing()?,
            length: length()?,
        },
    })
}

/// What a row is sized by, its values put in their places.
fn sized_by(s: &Sizing, n: &mut Amount, spacing: &mut Amount, length: &mut Amount) -> SizeBy {
    match s.clone() {
        Sizing::Spacing {
            count,
            spacing: next,
        } => {
            (*n, *spacing) = (count, next);
            SizeBy::Spacing
        }
        Sizing::Length {
            count,
            length: whole,
        } => {
            (*n, *length) = (count, whole);
            SizeBy::Length
        }
        Sizing::Fill {
            most,
            length: whole,
        } => {
            (*spacing, *length) = (most, whole);
            SizeBy::Fill
        }
    }
}

/// How far apart the copies of `a`, `step` apart now, start as in a row or along a path. A
/// ring's may be nearer than the source is wide, or turn on the spot: then with a gap.
fn first_spacing(ed: &drift_edit::editor::Editor, a: &Array, step: f64) -> f64 {
    if !matches!(a.layout, ArrayLayout::Circular { .. }) {
        return step;
    }
    let long = |along| drift_geom::arrays::source_extent(&ed.doc, a, along);
    let own = long(drift_core::DVec2::X);
    if step > own.max(drift_core::tolerance::NONE) {
        return step;
    }
    // (A source with no width is as far apart as it is high.)
    let own = if own > drift_core::tolerance::NONE {
        own
    } else {
        long(drift_core::DVec2::Y)
    };
    own * 1.5
}

/// Whether the places of `s` run on in a straight line from `base` by `way`. Those of a ring
/// don't, two of them neither: a row made of it is level.
fn runs_straight(s: &Steps, base: drift_core::DVec2, way: drift_core::DVec2) -> bool {
    let Some(along) = way.try_normalize() else {
        return false;
    };
    let near = 1e-6 * way.length().max(1.0);
    let on = |k| along.perp_dot(s.point(k, base) - base).abs() <= near;
    !matches!(s.step, drift_core::Step::Turn { .. }) && (1..s.count).all(on)
}

/// What the pointer sets first of a new array on the canvas.
fn first_set(layout: &ArrayLayout) -> CanvasSet {
    match layout {
        ArrayLayout::Circular { .. } => CanvasSet::Center,
        ArrayLayout::Path { .. } => CanvasSet::Path,
        ArrayLayout::Linear {
            sizing: Sizing::Spacing { .. },
            ..
        } => CanvasSet::Spacing,
        ArrayLayout::Linear { .. } => CanvasSet::Length,
    }
}

/// The editor's name for a way of sizing.
fn row_by(by: SizeBy) -> RowBy {
    match by {
        SizeBy::Spacing => RowBy::Spacing,
        SizeBy::Length => RowBy::Length,
        SizeBy::Fill => RowBy::Fill,
    }
}

impl DriftApp {
    fn array_picks(&mut self) -> Picks {
        let ids = self.drawing.pick_memo.curves(&self.drawing.editor);
        let ed = &self.drawing.editor;
        let instances = ed
            .selected_instances
            .iter()
            .copied()
            .filter(|i| ed.doc.instance(*i).is_some())
            .collect();
        (ids, instances, ed.riders())
    }

    /// The fields worked out as a layout, or what's wrong with the first that isn't. With what
    /// they showed (`shown`), a field left as it was is its value exactly, not the rounded one
    /// it reads.
    fn array_layout(
        &self,
        f: &ArrayFields,
        shown: Option<&(ArrayFields, Exact)>,
        path: &[EntityId],
    ) -> Result<ArrayLayout, String> {
        let ed = &self.drawing.editor;
        let value = |text: fn(&ArrayFields) -> &String, exact: fn(&Exact) -> &Amount, kind| {
            let text_now = text(f);
            if let Some((was, values)) = shown
                && text(was) == text_now
            {
                return Ok(exact(values).clone());
            }
            ed.array_amount(text_now, kind)
                .map_err(|e| format!("\"{text_now}\": {e}"))
        };
        let count = || value(|f| &f.linear_count, |x| &x.linear_count, Kind::Number);
        let spacing = || value(|f| &f.spacing, |x| &x.spacing, Kind::Length);
        let length = || value(|f| &f.length, |x| &x.length, Kind::Length);
        let along = || value(|f| &f.path_count, |x| &x.path_count, Kind::Number);
        let every = || value(|f| &f.path_spacing, |x| &x.path_spacing, Kind::Length);
        Ok(match f.mode {
            ArrayMode::Linear => ArrayLayout::Linear {
                direction: value(|f| &f.direction, |x| &x.direction, Kind::Angle)?,
                sizing: sizing_of(f.size_by, count, spacing, length)?,
                clear: f.clear && f.size_by != SizeBy::Length,
                across: match f.grid {
                    false => None,
                    true => Some(Across {
                        angle: value(|f| &f.across.angle, |x| &x.row_angle, Kind::Angle)?,
                        sizing: sizing_of(
                            f.across.size_by,
                            || value(|f| &f.across.rows, |x| &x.rows, Kind::Number),
                            || value(|f| &f.across.spacing, |x| &x.row_spacing, Kind::Length),
                            || value(|f| &f.across.length, |x| &x.row_length, Kind::Length),
                        )?,
                        clear: f.across.clear && f.across.size_by != SizeBy::Length,
                    }),
                },
            },
            ArrayMode::Path => ArrayLayout::Path {
                path: path.to_vec(),
                reverse: f.reverse,
                sizing: match f.path_size_by {
                    SizeBy::Spacing => PathSizing::Spacing {
                        count: along()?,
                        spacing: every()?,
                    },
                    SizeBy::Length => PathSizing::Even { count: along()? },
                    SizeBy::Fill => PathSizing::Fill { most: every()? },
                },
                align: f.align,
            },
            ArrayMode::Circular => ArrayLayout::Circular {
                center: [
                    value(|f| &f.cx, |x| &x.cx, Kind::Length)?,
                    value(|f| &f.cy, |x| &x.cy, Kind::Length)?,
                ],
                count: value(|f| &f.circular_count, |x| &x.circular_count, Kind::Number)?,
                angle: value(|f| &f.angle, |x| &x.angle, Kind::Angle)?,
            },
        })
    }

    /// The layout array `a` takes from its fields, which showed `shown`, of the same kind. A row sized another way
    /// stays the row it is, with what was typed just before (a click on Length ends the
    /// typing of a count, and is the choice).
    fn settled_layout(
        &self,
        a: &Array,
        fields: &ArrayFields,
        shown: &(ArrayFields, Exact),
    ) -> Result<ArrayLayout, String> {
        let was = &shown.0;
        let first = fields.size_by != was.size_by;
        let second = fields.grid && was.grid && fields.across.size_by != was.across.size_by;
        let along = fields.mode == ArrayMode::Path;
        if along && was.mode == ArrayMode::Path && fields.path_size_by != was.path_size_by {
            // (What was typed just before, then the same places sized the other way.)
            let mut typed = fields.clone();
            typed.path_size_by = was.path_size_by;
            let mut a = a.clone();
            a.layout = self.array_layout(&typed, Some(shown), a.layout.path())?;
            return self.path_sized_by(&a, fields.path_size_by);
        }
        if along || !(first || second) {
            return self.array_layout(fields, Some(shown), a.layout.path());
        }
        let mut typed = fields.clone();
        typed.size_by = was.size_by;
        typed.across.size_by = was.across.size_by;
        let mut a = a.clone();
        if typed != *was {
            a.layout = self.array_layout(&typed, Some(shown), &[])?;
        }
        let ed = &self.drawing.editor;
        if first {
            a.layout = ed.array_sized_by(&a, false, row_by(fields.size_by))?;
        }
        if second {
            a.layout = ed.array_sized_by(&a, true, row_by(fields.across.size_by))?;
        }
        Ok(a.layout)
    }

    /// The layout of array `a`, along a path, sized `by` something else: the same places. What
    /// means the same either way keeps its expression.
    fn path_sized_by(&self, a: &Array, by: SizeBy) -> Result<ArrayLayout, String> {
        let ed = &self.drawing.editor;
        let mut layout = a.layout.clone();
        let places = f64::from(ed.array_steps(a)?.count);
        let step = drift_geom::arrays::path_step(&ed.doc, a).unwrap_or(0.0);
        let step = (step * 1e9).round() / 1e9;
        if let ArrayLayout::Path { sizing, .. } = &mut layout {
            // (A count that all fit, by its floor, is the count.)
            let count = match &*sizing {
                PathSizing::Spacing { count, .. } | PathSizing::Even { count }
                    if (count.value + 1e-6).floor() == places =>
                {
                    count.clone()
                }
                _ => places.into(),
            };
            let spacing = match &*sizing {
                PathSizing::Spacing { spacing, .. } => spacing.clone(),
                _ => step.into(),
            };
            *sizing = match by {
                SizeBy::Spacing => PathSizing::Spacing { count, spacing },
                SizeBy::Length => PathSizing::Even { count },
                SizeBy::Fill => PathSizing::Fill { most: spacing },
            };
        }
        Ok(layout)
    }

    /// The fields that say array `a`'s layout, and the values they show. What the layout
    /// doesn't say is where the other kinds of array would start from: round the middle of the
    /// row, a level row with its copies as far apart as the ring's, or on along a straight path.
    fn fields_of(&self, a: &Array) -> (ArrayFields, Exact) {
        let ed = &self.drawing.editor;
        let mut x = Exact {
            angle: 360.0.into(),
            ..Exact::default()
        };
        if let (Ok(s), Some(base)) = (ed.array_steps(a), ed.array_base(a)) {
            let gaps = s.count.saturating_sub(1).max(1);
            let way = s.point(1, base) - base;
            let apart = first_spacing(ed, a, way.length());
            let middle = (base + s.point(gaps, base)) * 0.5;
            x.linear_count = f64::from(s.count).into();
            x.circular_count = x.linear_count.clone();
            x.spacing = apart.into();
            x.length = (apart * f64::from(gaps)).into();
            if runs_straight(&s, base, way) {
                x.direction = way.to_angle().to_degrees().into();
            }
            (x.cx, x.cy) = (middle.x.into(), middle.y.into());
            // (A second direction not there yet: three rows, or as many as there may be, as far
            // apart as the copies are.)
            let grid = s.rows > 1;
            let next = if grid { s.across.length() } else { apart };
            // (Measured between places, so off by a rounding.)
            let next = (next * 1e9).round() / 1e9;
            let fit = drift_core::arrays::MOST_PLACES / s.count.max(1);
            let rows = if grid { s.rows } else { fit.clamp(1, 3) };
            x.rows = f64::from(rows).into();
            x.row_spacing = next.into();
            x.row_length = (next * f64::from(rows - 1)).into();
        }
        x.row_angle = 90.0.into();
        let mut f = ArrayFields::default();
        match &a.layout {
            ArrayLayout::Linear {
                direction,
                sizing,
                clear,
                across,
            } => {
                x.direction = direction.clone();
                f.clear = *clear;
                f.size_by = sized_by(sizing, &mut x.linear_count, &mut x.spacing, &mut x.length);
                if let Some(y) = across {
                    f.grid = true;
                    f.across.clear = y.clear;
                    x.row_angle = y.angle.clone();
                    let (next, whole) = (&mut x.row_spacing, &mut x.row_length);
                    f.across.size_by = sized_by(&y.sizing, &mut x.rows, next, whole);
                }
                f.path_size_by = f.size_by;
                x.path_count = x.linear_count.clone();
                x.path_spacing = x.spacing.clone();
            }
            ArrayLayout::Path {
                reverse,
                sizing,
                align,
                ..
            } => {
                f.mode = ArrayMode::Path;
                (f.align, f.reverse) = (*align, *reverse);
                // (Along the path, not across its bends.)
                x.path_count = x.linear_count.clone();
                x.path_spacing = x.spacing.clone();
                if let Some(step) = drift_geom::arrays::path_step(&ed.doc, a) {
                    x.path_spacing = ((step * 1e9).round() / 1e9).into();
                }
                f.path_size_by = match sizing {
                    PathSizing::Spacing { count, spacing } => {
                        (x.path_count, x.path_spacing) = (count.clone(), spacing.clone());
                        SizeBy::Spacing
                    }
                    PathSizing::Even { count } => {
                        x.path_count = count.clone();
                        SizeBy::Length
                    }
                    PathSizing::Fill { most } => {
                        x.path_spacing = most.clone();
                        SizeBy::Fill
                    }
                };
                f.size_by = f.path_size_by;
                x.linear_count = x.path_count.clone();
                x.spacing = x.path_spacing.clone();
            }
            ArrayLayout::Circular {
                center: [cx, cy],
                count,
                angle,
            } => {
                f.mode = ArrayMode::Circular;
                (x.cx, x.cy) = (cx.clone(), cy.clone());
                (x.circular_count, x.angle) = (count.clone(), angle.clone());
                x.path_count = x.linear_count.clone();
                x.path_spacing = x.spacing.clone();
            }
        }
        let units = ed.doc.units();
        let plain = |v: f64| {
            let s = format!("{v:.6}");
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        };
        let text = |a: &Amount, shown: &dyn Fn(f64) -> String| {
            a.expr.clone().unwrap_or_else(|| shown(a.value))
        };
        let length = |a: &Amount| text(a, &|v| units.format_readout(v));
        let angle = |a: &Amount| text(a, &|v| format!("{}°", plain(v)));
        f.linear_count = text(&x.linear_count, &plain);
        f.circular_count = text(&x.circular_count, &plain);
        f.path_count = text(&x.path_count, &plain);
        f.path_spacing = length(&x.path_spacing);
        (f.spacing, f.length) = (length(&x.spacing), length(&x.length));
        (f.direction, f.angle) = (angle(&x.direction), angle(&x.angle));
        (f.cx, f.cy) = (length(&x.cx), length(&x.cy));
        f.across.rows = text(&x.rows, &plain);
        f.across.spacing = length(&x.row_spacing);
        f.across.length = length(&x.row_length);
        f.across.angle = angle(&x.row_angle);
        (f, x)
    }

    /// Whether the preview is on the canvas now, with its picks still picked (so Enter
    /// applies it and Esc ends it).
    pub(crate) fn array_previewing(&mut self, ctx: &egui::Context) -> bool {
        self.arrays
            .preview_items(ctx.cumulative_frame_nr())
            .is_some()
            && {
                let (ids, instances, riders) = self.array_picks();
                !(ids.is_empty() && instances.is_empty() && riders.is_empty())
            }
    }

    /// Make the array, as one undo step, and end the preview. What can't be an array that
    /// follows its source (walls, texts) is copied, and says so.
    pub(crate) fn apply_array(&mut self, now: f64) {
        // (A path is only said by a click on it.)
        let on = self.drawing.editor.array_on_canvas.as_ref();
        if self.tool.kind() == ToolKind::Array && on.is_some_and(|on| on.set == CanvasSet::Path) {
            self.set_status("Click a line or a curve to array along".into(), false, now);
            return;
        }
        // (Being set on the canvas: this is instead of the click there.)
        if self.tool.kind() == ToolKind::Array {
            self.set_tool(ToolKind::Select);
        }
        match self.array_layout(&self.arrays.fields, None, &[]) {
            // (Along which path is still to be picked.)
            Ok(ArrayLayout::Path { .. }) => {
                let picks = self.array_picks();
                self.new_array_on_canvas(picks, now);
            }
            Ok(layout) => self.make_array(layout, ArrayTies::default(), now),
            Err(e) => self.set_status(format!("Array: {e}"), true, now),
        }
    }

    fn make_array(&mut self, layout: ArrayLayout, ties: ArrayTies, now: f64) {
        let (ids, instances, riders) = self.array_picks();
        let base = self.arrays.base;
        let ed = &mut self.drawing.editor;
        let mut draft = ed.array_draft(&ids, &instances, layout, base);
        draft.ties = ties;
        let plain = ed.no_live_array(&ids, &instances, &riders);
        let made = ed.array_steps(&draft).and_then(|steps| {
            if steps.total() < 2 {
                return Err(if draft.layout.path().is_empty() {
                    "the count must be at least 2".to_owned()
                } else {
                    "there is no room on the path for a copy".to_owned()
                });
            }
            let Some(why) = plain else {
                return ed
                    .make_array(draft)
                    .map(|id| (steps.total(), Ok(id)))
                    .map_err(|e| e.to_string());
            };
            ed.array_plain(&ids, &instances, &riders, &steps)
                .map(|_| (steps.total(), Err(why)))
                .map_err(|e| e.to_string())
        });
        match made {
            Ok((count, how)) => {
                self.arrays.cancel();
                let says = match how {
                    Ok(_) => {
                        format!("Array of {count}: it follows its source. Pick a copy to change it")
                    }
                    Err(why) => format!(
                        "Array: added {} plain copies. An array {why} doesn't follow its source",
                        count - 1
                    ),
                };
                self.set_status(says, false, now);
            }
            Err(e) => self.set_status(format!("Array: {e}"), true, now),
        }
    }

    // ----- An array already made ----------------------------------------------------------

    /// The Inspector for an array picked by its copies. False when none is, or other things
    /// are picked with it.
    pub(crate) fn array_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
        if self.copies_inspector(ui, sk) {
            return true;
        }
        let ed = &self.drawing.editor;
        let picked = ed.selected_arrays();
        let (Some(&id), 1) = (picked.first(), picked.len()) else {
            return false;
        };
        let Some(a) = ed.doc.array(id) else {
            return false;
        };
        // (Nothing else is picked. Of its own, what is hidden or locked isn't.)
        let own = |c: &&EntityId| ed.selection.contains(c);
        if ed.selection.len() != a.made.curves.values().filter(own).count()
            || ed.selected_instances.len() != a.made.blocks.len()
            || ed.picks_annotations()
        {
            return false;
        }
        let count = ed.array_steps(a).map_or(0, |s| s.total());
        let detail = format!("{count} places, the source's too");
        sk.title(ui, Some(ToolKind::Array), &format!("Array {id}"), &detail);
        theme::section(ui, "Array");
        self.array_settings(ui, id);
        theme::hint(
            ui,
            "Double-click a copy to pick it by itself: to leave it out, or to detach it",
        );
        true
    }

    /// The Inspector for copies picked by themselves, in the open array.
    fn copies_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
        let ed = &self.drawing.editor;
        let Some((id, places)) = ed.picked_copies() else {
            return false;
        };
        let Some(a) = ed.doc.array(id) else {
            return false;
        };
        let of = |k: &u32| places.contains(k);
        let own = |c: &EntityId| ed.selection.contains(c);
        let curves = (a.made.curves.iter())
            .filter(|((k, _), c)| of(k) && own(c))
            .count();
        let blocks = a.made.blocks.keys().filter(|(k, _)| of(k)).count();
        if ed.selection.len() != curves
            || ed.selected_instances.len() != blocks
            || ed.picks_annotations()
        {
            return false;
        }
        let several = places.len() > 1;
        // (Counted as the array's Count is: the source is 1.)
        let name = match places.first() {
            Some(k) if !several => {
                let (along, row) = drift_core::arrays::place_of(*k);
                let grid = ed.array_steps(a).is_ok_and(|s| s.rows > 1);
                if grid {
                    format!("Copy {}, row {} of {id}", along + 1, row + 1)
                } else {
                    format!("Copy {} of {id}", along + 1)
                }
            }
            _ => format!("{} copies of {id}", places.len()),
        };
        let detail = "Shift adds another · Esc: whole array";
        sk.title(ui, Some(ToolKind::Array), &name, detail);
        ui.add_space(8.0);
        let ed = &mut self.drawing.editor;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Leave out")
                .on_hover_text("Leave the place empty (Delete). Click its mark to put it back")
                .clicked()
                && let Err(e) = ed.leave_out(id, &places)
            {
                ed.out.notice = Some(e.to_string());
            }
            let (detach, tip) = if several {
                (
                    "Detach copies",
                    "Plain geometry that no longer follows the source",
                )
            } else {
                (
                    "Detach copy",
                    "Plain geometry, to edit by itself: it no longer follows the source",
                )
            };
            if ui.button(detach).on_hover_text(tip).clicked() {
                ed.detach_copies(id, &places);
            }
            if ui.button("Whole array").clicked() {
                ed.close_open_array();
            }
        });
        true
    }

    /// The points array `id` is tied to, each to let go of.
    fn tie_rows(&mut self, ui: &mut egui::Ui, id: ArrayId) {
        let ed = &mut self.drawing.editor;
        let Some(mut ties) = ed.doc.array(id).map(|a| a.ties) else {
            return;
        };
        for (tie, _) in (ties.each_mut().into_iter()).filter(|(_, to)| to.is_some()) {
            let (says, button) = match tie {
                ArrayTie::Center => ("Center tied to a point", "Untie center"),
                ArrayTie::End => ("End tied to a point", "Untie end"),
                ArrayTie::Across => ("Rows' end tied to a point", "Untie rows"),
            };
            ui.horizontal(|ui| {
                ui.label(says);
                if ui
                    .button(button)
                    .on_hover_text("The array stays as it is, and no longer follows the point")
                    .clicked()
                {
                    ed.untie_array(id, tie);
                }
            });
        }
    }

    /// Whether what each of array `id`'s rows is sized by shows as a dimension.
    fn dimension_rows(&mut self, ui: &mut egui::Ui, id: ArrayId) {
        let ed = &mut self.drawing.editor;
        for across in [false, true] {
            if !ed.array_has_dimension(id, across) {
                continue;
            }
            let ring = (ed.doc.array(id)).filter(|a| !a.layout.has_row(false));
            let what = match (across, ed.array_row_is_length(id, across)) {
                _ if ring.is_some_and(|a| a.layout.is_full_circle()) => {
                    "Dimension the angle between copies"
                }
                _ if ring.is_some() => "Dimension the angle",
                (false, false) => "Dimension the spacing",
                (false, true) => "Dimension the length",
                (true, false) => "Dimension the rows' spacing",
                (true, true) => "Dimension the rows' length",
            };
            let mut shown = ed.array_dimension(id, across).is_some();
            if theme::checkbox(ui, &mut shown, what)
                .on_hover_text("On the drawing: double-click it to change it, drag it to move it")
                .changed()
            {
                ed.show_array_dimension(id, across, shown);
            }
        }
    }

    /// The places of array `id` left empty, and Put back.
    fn empty_places_row(&mut self, ui: &mut egui::Ui, id: ArrayId) {
        let ed = &mut self.drawing.editor;
        let Some(a) = ed.doc.array(id) else {
            return;
        };
        let empty: std::collections::BTreeSet<u32> =
            ed.empty_places(a).into_iter().map(|(k, _)| k).collect();
        if empty.is_empty() {
            return;
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let n = empty.len();
            ui.label(if n == 1 {
                "1 copy left out".to_owned()
            } else {
                format!("{n} copies left out")
            });
            if ui
                .button("Put back")
                .on_hover_text("Every one. For one alone, click its mark on the canvas")
                .clicked()
                && let Err(e) = ed.put_copies_back(id, &empty)
            {
                ed.out.notice = Some(e.to_string());
            }
        });
    }

    /// An array's settings: its fields, each changing it as one undo step, and its buttons.
    fn array_settings(&mut self, ui: &mut egui::Ui, id: ArrayId) {
        let ed = &self.drawing.editor;
        let Some(a) = ed.doc.array(id).cloned() else {
            return;
        };
        let shown = self.fields_of(&a);
        let as_is = shown.0.clone();
        let frame = ui.ctx().cumulative_frame_nr();
        // (Another drawing's array, or one not shown a moment ago, has its own.)
        self.arrays.editing.retain(|_, e| e.frame + 1 >= frame);
        let mut fields = match self.arrays.editing.get(&id) {
            Some(e) if e.was == as_is => e.fields.clone(),
            _ => as_is.clone(),
        };
        let ed = &self.drawing.editor;
        let bad = |text: &str, kind| ed.array_amount(text, kind).err().map(|e| e.to_string());
        let t = array_fields(ui, &mut fields, &bad);
        self.arrays.editing.remove(&id);
        if t.settled && !t.esc && as_is.mode != fields.mode {
            self.change_array_kind(id, as_is.mode, &fields, ui.input(|i| i.time));
        } else if t.settled && !t.esc && as_is != fields {
            let set = (self.settled_layout(&a, &fields, &shown)).and_then(|layout| {
                self.drawing
                    .editor
                    .edit_array(id, "Array", |a| a.layout = layout)
                    .map_err(|e| e.to_string())
            });
            if let Err(e) = set {
                self.set_status(format!("Array: {e}"), true, ui.input(|i| i.time));
            }
        } else if !t.settled && !t.esc && fields != as_is {
            let typing = Editing {
                frame,
                was: as_is,
                fields,
            };
            self.arrays.editing.insert(id, typing);
        }
        self.tie_rows(ui, id);
        self.dimension_rows(ui, id);
        self.empty_places_row(ui, id);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Set on canvas")
                .on_hover_text("The pointer carries the base point. Or drag the array's handles")
                .clicked()
            {
                let set = match a.layout {
                    ArrayLayout::Linear { .. } => CanvasSet::Spacing,
                    ArrayLayout::Circular { .. } => CanvasSet::Center,
                    ArrayLayout::Path { ref sizing, .. } => match sizing {
                        PathSizing::Spacing { .. } => CanvasSet::Spacing,
                        _ => CanvasSet::Path,
                    },
                };
                self.array_on_canvas(id, set, false);
            }
            if !a.layout.path().is_empty()
                && ui
                    .button("Pick path")
                    .on_hover_text("Click another line or curve for it to go along")
                    .clicked()
            {
                self.pick_array_path(id, a.layout.clone());
            }
            let ed = &mut self.drawing.editor;
            if !ed.arrays_by_source().contains(&id)
                && ui
                    .button("Pick source")
                    .on_hover_text("Pick what the array copies, to edit it")
                    .clicked()
            {
                ed.selection = a.source.iter().copied().collect();
                ed.selected_instances = a.blocks.iter().copied().collect();
            }
            if ui
                .button("Detach")
                .on_hover_text("Plain copies that no longer follow the source")
                .clicked()
            {
                ed.detach_arrays(&[id]);
            }
        });
    }

    /// Make array `id`, whose fields are `typed` and showed a `was`, the kind they now say: what
    /// it was when it last was one, else what its places come to as one.
    fn change_array_kind(&mut self, id: ArrayId, was: ArrayMode, typed: &ArrayFields, now: f64) {
        let mode = typed.mode;
        // (What was typed just before goes into the kind it is of, as on leaving a field. What
        // doesn't work out is dropped.)
        let mut fields = typed.clone();
        fields.mode = was;
        if let Some(a) = self.drawing.editor.doc.array(id).cloned() {
            let shown = self.fields_of(&a);
            if fields != shown.0
                && let Ok(layout) = self.array_layout(&fields, Some(&shown), a.layout.path())
            {
                let ed = &mut self.drawing.editor;
                let _ = ed.edit_array(id, "Array", |a| a.layout = layout);
            }
        }
        let Some(a) = self.drawing.editor.doc.array(id).cloned() else {
            return;
        };
        let last = self.drawing.editor.array_as(id, mode.kind());
        let layout = match &last {
            Some(last) => Ok(last.layout.clone()),
            None => {
                let shown = self.fields_of(&a);
                let mut fields = shown.0.clone();
                fields.choose(mode);
                self.array_layout(&fields, Some(&shown), &[])
            }
        };
        let set = layout.and_then(|layout| {
            // (Along which path is still to be picked.)
            if matches!(&layout, ArrayLayout::Path { path, .. } if path.is_empty()) {
                self.pick_array_path(id, layout);
                return Ok(false);
            }
            let ed = &mut self.drawing.editor;
            match last {
                Some(last) => ed.restore_array(id, last),
                None => ed.edit_array(id, "Array", |a| a.layout = layout),
            }
            .map_err(|e| e.to_string())
        });
        if let Err(e) = set {
            self.set_status(format!("Array: {e}"), true, now);
        }
    }

    /// Set out on the canvas an array already made: from its settings, or a press on one of
    /// its handles (`dragged`).
    fn array_on_canvas(&mut self, id: ArrayId, set: CanvasSet, dragged: bool) {
        self.set_tool(ToolKind::Array);
        self.drawing.editor.array_to_canvas(id, set, dragged);
    }

    /// Pick the path array `id` goes along, sized as `layout` says.
    fn pick_array_path(&mut self, id: ArrayId, layout: ArrayLayout) {
        self.array_on_canvas(id, CanvasSet::Path, false);
        if let Some(on) = &mut self.drawing.editor.array_on_canvas {
            on.array.layout = layout;
        }
    }

    /// Array the picks along a path, which is picked next (Modify → Path array).
    pub(crate) fn start_path_array(&mut self, now: f64) {
        self.arrays.fields.choose(ArrayMode::Path);
        self.arrays.last_good = None;
        self.arrays.fields.reverse = false;
        self.arrays.reveal = true;
        let picks = self.array_picks();
        self.new_array_on_canvas(picks, now);
    }

    /// A press at `p` on a handle of the array picked: it is dragged. False when none is
    /// there.
    pub(crate) fn drag_array_handle(&mut self, p: &drift_edit::editor::Pointer) -> bool {
        if self.tool.kind() != ToolKind::Select || self.tool.is_busy() {
            return false;
        }
        let Some((id, set)) = self.drawing.editor.array_handle_at(p.raw, p.tolerance) else {
            return false;
        };
        self.array_on_canvas(id, set, true);
        true
    }

    /// The handles of the array picked: a ring at the first copy's base point, a square at
    /// the last's, a cross at a center.
    pub(crate) fn paint_array_handles(
        &self,
        painter: &egui::Painter,
        map: &crate::overlay::ScreenMap,
        colors: &crate::overlay::OverlayColors,
    ) {
        if self.tool.kind() != ToolKind::Select {
            return;
        }
        self.paint_empty_places(painter, map, colors);
        let Some((_, handles)) = self.drawing.editor.array_handles() else {
            return;
        };
        let lit = self
            .drawing
            .view
            .pointer
            .and_then(|p| self.drawing.editor.array_handle_at(p.raw, p.tolerance))
            .map(|(_, set)| set);
        // (A handle at an empty place is still dragged from its mark.)
        let marks = self.drawing.editor.marked_places().map(|(_, p)| p);
        let marked = |at: &drift_core::DVec2| {
            let mut places = marks.iter().flatten();
            places.any(|(_, p)| p.distance(*at) <= 1e-9 * at.abs().max_element().max(1.0))
        };
        for (at, set) in handles.into_iter().filter(|(at, _)| !marked(at)) {
            let c = map.to_screen(at);
            let r = if lit == Some(set) { 6.0 } else { 4.5 };
            let stroke = egui::Stroke::new(if lit == Some(set) { 2.0 } else { 1.5 }, colors.window);
            match set {
                CanvasSet::Spacing | CanvasSet::AcrossSpacing => {
                    painter.circle_stroke(c, r, stroke);
                }
                CanvasSet::Length | CanvasSet::AcrossLength => {
                    let square = egui::Rect::from_center_size(c, egui::Vec2::splat(r * 2.0));
                    painter.rect_stroke(square, 0.0, stroke, egui::StrokeKind::Middle);
                }
                CanvasSet::Path => {}
                CanvasSet::Center => {
                    let (x, y) = (egui::vec2(r * 1.5, 0.0), egui::vec2(0.0, r * 1.5));
                    painter.line_segment([c - x, c + x], stroke);
                    painter.line_segment([c - y, c + y], stroke);
                }
            }
        }
    }

    /// A plus where each place left empty is: a click there puts the copy back.
    fn paint_empty_places(
        &self,
        painter: &egui::Painter,
        map: &crate::overlay::ScreenMap,
        colors: &crate::overlay::OverlayColors,
    ) {
        let ed = &self.drawing.editor;
        let Some((_, places)) = ed.marked_places() else {
            return;
        };
        let lit = (self.drawing.view.pointer)
            .and_then(|p| ed.marked_place_at(p.raw, p.tolerance))
            .map(|(_, k)| k);
        for (k, at) in places {
            let c = map.to_screen(at);
            let (r, width) = if lit == Some(k) {
                (8.0, 2.0)
            } else {
                (6.5, 1.25)
            };
            let stroke = egui::Stroke::new(width, colors.window);
            painter.circle_stroke(c, r, stroke);
            let (x, y) = (egui::vec2(r * 0.5, 0.0), egui::vec2(0.0, r * 0.5));
            painter.line_segment([c - x, c + x], stroke);
            painter.line_segment([c - y, c + y], stroke);
        }
    }

    /// The array the tool has just set out, made (one already made was changed by the tool).
    pub(crate) fn take_array_from_canvas(&mut self, now: f64) {
        if !self
            .drawing
            .editor
            .array_on_canvas
            .as_ref()
            .is_some_and(|on| on.done)
        {
            return;
        }
        let Some(on) = self.drawing.editor.array_on_canvas.take() else {
            return;
        };
        let made = self.fields_of(&on.array).0;
        self.arrays.fields.take(made);
        // (The next one goes the way there is more of its path, unless told otherwise.)
        self.arrays.fields.reverse = false;
        self.arrays.base = on.array.base;
        self.make_array(on.array.layout, on.array.ties, now);
    }

    // ----- A new array --------------------------------------------------------------------

    /// The Array section, for the picked curves and block copies (#311), and the texts and
    /// notes picked with them (#327).
    pub(crate) fn array_panel(&mut self, ui: &mut egui::Ui, now: f64) {
        let (ids, instances, riders) = self.array_picks();
        if ids.is_empty() && instances.is_empty() && riders.is_empty() {
            self.arrays.cancel();
            return;
        }
        // The arrays these are the source of.
        for id in self.drawing.editor.arrays_by_source() {
            theme::section(ui, &format!("Array {id} of this"));
            ui.push_id(id.0, |ui| self.array_settings(ui, id));
        }
        self.arrays.drawn = ui.ctx().cumulative_frame_nr();
        let reveal = std::mem::take(&mut self.arrays.reveal);
        if reveal {
            // The id `theme::fold` keeps its open state under.
            let id = ui.make_persistent_id(("fold", "array"));
            ui.data_mut(|d| d.insert_persisted(id, true));
        }
        let dark = ui.visuals().dark_mode;
        let ed = &self.drawing.editor;
        let plain = ed.no_live_array(&ids, &instances, &riders);
        let bad = |text: &str, kind| ed.array_amount(text, kind).err().map(|e| e.to_string());
        let mut apply = false;
        let mut cancel = false;
        let mut changed = false;
        let mut on_canvas = false;
        let shown = theme::fold(ui, "array", "Array", false, |ui| {
            if reveal {
                ui.scroll_to_cursor(Some(egui::Align::Min));
            }
            let a = &mut self.arrays;
            let mode = a.fields.mode;
            let t = array_fields(ui, &mut a.fields, &bad);
            if a.fields.mode != mode {
                a.last_good = None;
            }
            changed = t.changed;
            apply = t.enter;
            cancel = t.esc;
            if let Some(why) = plain {
                let says = format!("An array {why} is plain copies: they don't follow the source");
                ui.label(egui::RichText::new(says).small().weak());
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                on_canvas = ui
                    .button("Set on canvas")
                    .on_hover_text(
                        "From the base point to the pointer is the spacing: click to set it, or \
                         type it. B picks another base point",
                    )
                    .clicked();
                ui.spacing_mut().button_padding.x = 14.0;
                apply |= ui
                    .add(theme::primary_button("Apply", dark))
                    .on_hover_text("Make the array, as one step to undo (Enter)")
                    .clicked();
                if a.active {
                    cancel |= ui
                        .button("Cancel")
                        .on_hover_text("Leave the drawing as it was (Esc)")
                        .clicked();
                } else {
                    ui.label(egui::RichText::new("Change a value to preview").weak());
                }
            });
        });
        if shown.is_none() {
            // Folded: no preview.
            self.arrays.cancel();
            return;
        }
        if changed {
            self.arrays.active = true;
            self.fields_to_canvas(now);
        }
        if cancel {
            self.arrays.cancel();
            return;
        }
        if apply {
            self.apply_array(now);
            return;
        }
        if on_canvas {
            self.new_array_on_canvas((ids, instances, riders), now);
            return;
        }
        if !self.arrays.active || self.tool.kind() == ToolKind::Array {
            self.arrays.preview = None;
            return;
        }
        // The preview: the fields as they are, or as they last worked out.
        let ed = &self.drawing.editor;
        let good = self
            .array_layout(&self.arrays.fields, None, &[])
            .and_then(|layout| {
                let draft = ed.array_draft(&ids, &instances, layout, ArrayBase::default());
                let steps = ed.array_steps(&draft)?;
                Ok((draft.layout, steps))
            });
        if let Ok(good) = good {
            self.arrays.last_good = Some(good);
        }
        let Some((_, steps)) = self.arrays.last_good.clone() else {
            self.arrays.preview = None;
            return;
        };
        let key = PreviewKey {
            steps,
            ids,
            instances,
            texts: riders.texts.iter().map(|(id, _, _)| *id).collect(),
            notes: riders.notes.iter().map(|(id, _, _)| *id).collect(),
            revision: self.drawing.editor.doc.revision(),
        };
        let frame = ui.ctx().cumulative_frame_nr();
        match &mut self.arrays.preview {
            Some(p) if p.key == key => p.frame = frame,
            slot => {
                let items = self.drawing.editor.array_preview(
                    &key.ids,
                    &key.instances,
                    &riders,
                    &key.steps,
                    &Default::default(),
                );
                *slot = Some(Preview {
                    frame,
                    key,
                    items: Rc::new(items),
                });
            }
        }
    }

    /// What is typed or chosen while a new array is set out on the canvas goes into it: the
    /// pointer sets the rest.
    fn fields_to_canvas(&mut self, now: f64) {
        let on = self.drawing.editor.array_on_canvas.as_ref();
        let Some(on) = on.filter(|on| on.id.is_none() && !on.done) else {
            return;
        };
        let path = on.array.layout.path().to_vec();
        let mut layout = match self.array_layout(&self.arrays.fields, None, &path) {
            Ok(l) => l,
            Err(e) => {
                self.set_status(format!("Array: {e}"), true, now);
                return;
            }
        };
        let along = |l: &ArrayLayout| matches!(l, ArrayLayout::Path { .. });
        if let (ArrayLayout::Path { reverse, .. }, ArrayLayout::Path { reverse: is, .. }) =
            (&mut layout, &on.array.layout)
        {
            *reverse = *is;
        }
        let set = match &layout {
            _ if along(&layout) => CanvasSet::Path,
            ArrayLayout::Circular { .. } => CanvasSet::Center,
            _ if matches!(on.set, CanvasSet::Path | CanvasSet::Center) => first_set(&layout),
            _ => on.set,
        };
        let other_way = self.arrays.fields.reverse;
        if let Some(on) = &mut self.drawing.editor.array_on_canvas {
            (on.array.layout, on.set, on.other_way) = (layout, set, other_way);
        }
    }

    /// Set out a new array of the picks on the canvas, from the fields as they are.
    fn new_array_on_canvas(&mut self, (ids, instances, riders): Picks, now: f64) {
        let layout = match self.array_layout(&self.arrays.fields, None, &[]) {
            Ok(l) => l,
            Err(e) => {
                self.set_status(format!("Array: {e}"), true, now);
                return;
            }
        };
        let set = first_set(&layout);
        let array: Array =
            self.drawing
                .editor
                .array_draft(&ids, &instances, layout, self.arrays.base);
        self.set_tool(ToolKind::Array);
        self.drawing.editor.array_on_canvas = Some(OnCanvas {
            array,
            id: None,
            riders,
            set,
            other_way: self.arrays.fields.reverse,
            dragged: false,
            done: false,
        });
    }
}
