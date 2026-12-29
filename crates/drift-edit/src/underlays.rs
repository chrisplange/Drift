//! Underlays in the editor: drawing them, snapping to them, importing PDF and DXF files as
//! underlays, calibrating their scale and turning them into geometry.

use drift_core::{
    Bounds, DVec2, EntityId, LineKind, LineType, Shape, SketchItem, Underlay, UnderlayId,
    underlays::MM_PER_POINT,
};
use drift_geom::{RefIndex, Snap, SnapKind, SnapOptions};

use crate::editor::Editor;

/// A snap index per underlay, rebuilt only when that underlay moves or changes.
#[derive(Default)]
pub struct UnderlayCache {
    entries: Vec<Cached>,
}

struct Cached {
    id: UnderlayId,
    /// The curves' and text's identity and the placement they were indexed with.
    key: (usize, usize, [f64; 4]),
    index: RefIndex,
    /// Its text's outlines, to draw (never snapped to).
    glyphs: RefIndex,
    /// Every curve's and glyph's item in one colour, in the order the indexes give them:
    /// what is drawn while all of it is in view (made once, not each frame).
    whole: std::cell::RefCell<Option<WholeItems>>,
}

/// An underlay's items, all of them, in a colour.
struct WholeItems {
    color: [u8; 3],
    curves: std::rc::Rc<Vec<SketchItem>>,
    glyphs: std::rc::Rc<Vec<SketchItem>>,
}

fn key_of(u: &Underlay) -> (usize, usize, [f64; 4]) {
    (
        std::sync::Arc::as_ptr(&u.prims) as usize,
        std::sync::Arc::as_ptr(&u.glyphs) as usize,
        [u.at.x, u.at.y, u.scale, u.angle],
    )
}

/// What an import made.
#[derive(Clone, Debug, PartialEq)]
pub struct UnderlayReport {
    pub id: UnderlayId,
    pub curves: usize,
    /// For a PDF: which page, of how many.
    pub page: Option<(u32, u32)>,
    pub skipped: String,
    /// What was taken for granted, in words for the user.
    pub assumed: Vec<String>,
}

/// Neutral grey underlays, by theme.
pub fn default_color(dark: bool) -> [u8; 3] {
    if dark {
        [0xa0, 0xa6, 0xb0]
    } else {
        [0x60, 0x66, 0x70]
    }
}

/// The canvas background, to fade underlays towards: a copy of `drift_render::Palette`'s
/// (this crate can't read it), kept equal to it by a test in drift-app's `theme`.
pub fn background(dark: bool) -> [u8; 3] {
    if dark {
        [0x18, 0x18, 0x1a]
    } else {
        [0xfb, 0xfb, 0xfa]
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| (f64::from(a[i]) * t + f64::from(b[i]) * (1.0 - t)).round() as u8)
}

/// Said when a pinned picture is asked to move, turn, scale or go.
pub const PINNED: &str = "The picture is pinned: unpin it first (Unpin, UP, or in the Inspector)";

/// What an import brought in: its curves and points, its text, and the underlay its
/// pictures came in on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    pub entities: Vec<EntityId>,
    pub texts: Vec<drift_core::TextId>,
    pub underlays: Vec<UnderlayId>,
}

/// An underlay of the pictures imported artwork has (in paper mm), drawn at 1 : `scale`
/// with the paper's lower-left corner at `at`: they stay where they are on the page, under
/// the drawing that came in with them. `None` when there are none.
pub fn picture_underlay(
    name: &str,
    images: &[drift_core::UnderlayImage],
    scale: f64,
    at: DVec2,
) -> Option<Underlay> {
    if images.is_empty() {
        return None;
    }
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let mut u = Underlay::new(format!("{stem} pictures"), name, Vec::new());
    u.images = std::sync::Arc::new(images.to_vec());
    u.scale = scale;
    u.at = at;
    // Pictures show as they are (an underlay's curves are faded).
    u.opacity = 1.0;
    u.snap = false;
    Some(u)
}

/// Give an import's pictures their place in the drawing's stack: on the lowest layer its
/// fills came in on, over those fills and under its lines (where a drawing program shows
/// them over a filled background). Without fills they stay beneath the drawing. `before`
/// are the fills the drawing had before the import.
pub fn place_pictures(
    doc: &mut drift_core::Document,
    id: UnderlayId,
    before: &std::collections::BTreeSet<drift_core::FillId>,
) {
    let ranks = doc.layer_ranks();
    let new: Vec<(drift_core::LayerId, i32)> = doc
        .fills()
        .filter(|(f, _)| !before.contains(f))
        .map(|(_, f)| (f.layer, f.order))
        .collect();
    let Some(layer) = new
        .iter()
        .map(|(l, _)| *l)
        .min_by_key(|l| ranks.get(l).copied().unwrap_or(usize::MAX))
    else {
        return;
    };
    let order = new
        .iter()
        .filter(|(l, _)| *l == layer)
        .map(|(_, o)| *o)
        .max()
        .unwrap_or(0);
    if let Some(mut u) = doc.underlay(id).cloned() {
        u.layer = Some(layer);
        u.order = order;
        doc.set_underlay(id, u);
    }
}

/// An underlay as read from a file, at the origin.
struct Drawn {
    underlay: Underlay,
    curves: usize,
    page: Option<(u32, u32)>,
    skipped: String,
}

/// A file's name without its extension.
fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

fn svg_underlay(name: &str, art: &drift_io::vector::Artwork, scale: f64) -> Result<Drawn, String> {
    let prims = drift_io::vector::outlines(art);
    let glyphs = drift_io::vector::text_outlines(art);
    if prims.is_empty() && glyphs.is_empty() && art.images.is_empty() {
        return Err(format!("{name} has no drawing to trace over"));
    }
    let mut u = Underlay::new(stem(name), name, prims);
    u.glyphs = std::sync::Arc::new(glyphs);
    // (The pictures it holds, where the file draws them: #755.)
    u.images = std::sync::Arc::new(art.images.clone());
    u.scale = scale;
    let skipped: Vec<String> = art
        .skipped
        .iter()
        .map(|(what, n)| format!("{n} {what}"))
        .collect();
    Ok(Drawn {
        curves: u.curve_count(),
        underlay: u,
        page: None,
        skipped: skipped.join(", "),
    })
}

fn pdf_underlay(
    name: &str,
    bytes: &[u8],
    page: u32,
    scale: f64,
    images: bool,
) -> Result<Drawn, String> {
    let mut read = drift_io::pdf_import::read_page(bytes, page)?;
    if !images {
        read.images.clear();
    }
    if read.prims.is_empty() && read.images.is_empty() && read.glyphs.is_empty() {
        return Err(format!(
            "page {page} of {name} has nothing Drift can show (no drawing, text or pictures)"
        ));
    }
    let title = if read.pages > 1 {
        page_title(name, page)
    } else {
        stem(name).to_owned()
    };
    let mut u = Underlay::new(title, format!("{name}{PAGE}{page}"), read.prims);
    u.images = std::sync::Arc::new(read.images);
    u.glyphs = std::sync::Arc::new(read.glyphs);
    u.scale = MM_PER_POINT * scale;
    // A scan, with no drawing over it, shows as it is.
    if u.prims.is_empty() && u.glyphs.is_empty() {
        u.opacity = 1.0;
    }
    let mut skipped = Vec::new();
    if read.skipped_text > 0 {
        skipped.push(format!(
            "{} text run(s) in a font Drift can't draw",
            read.skipped_text
        ));
    }
    if read.skipped_images > 0 {
        skipped.push(format!(
            "{} image(s) Drift can't read (JPEG 2000, JBIG2 or fax)",
            read.skipped_images
        ));
    }
    Ok(Drawn {
        curves: u.curve_count(),
        underlay: u,
        page: Some((page, read.pages)),
        skipped: skipped.join(", "),
    })
}

fn cad_underlay(
    name: &str,
    import: &drift_io::dxf::DxfImport,
    scale: f64,
) -> Result<Drawn, String> {
    let prims = drift_io::dxf::underlay_prims(import);
    let glyphs = drift_io::dxf::underlay_glyphs(import);
    if prims.is_empty() && glyphs.is_empty() {
        return Err(format!("{name} has no lines, arcs, circles or text"));
    }
    let mut u = Underlay::new(stem(name), name, prims);
    u.glyphs = std::sync::Arc::new(glyphs);
    u.scale = scale;
    let skipped: Vec<String> = import
        .skipped
        .iter()
        .map(|(k, n)| format!("{n} {k}"))
        .collect();
    Ok(Drawn {
        curves: u.curve_count(),
        underlay: u,
        page: None,
        skipped: skipped.join(", "),
    })
}

/// What an underlay's source says between a PDF's name and its page.
const PAGE: &str = ", page ";

/// What the source of what Convert to geometry leaves of an underlay ends with.
const LEFT: &str = " (without its curves)";

/// What an underlay of one page of a PDF of many is called.
fn page_title(name: &str, page: u32) -> String {
    format!("{} p{page}", stem(name))
}

/// The kinds of file an underlay is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileKind {
    Pdf,
    /// An Illustrator file in its PostScript form (the PDF kind is a PDF).
    Ai,
    Svg,
    Dxf,
    Dwg,
}

impl FileKind {
    /// By a file's name (in small letters).
    fn of(lower: &str) -> Option<Self> {
        Some(match lower.rsplit_once('.')?.1 {
            "pdf" | "ai" => FileKind::Pdf,
            "svg" => FileKind::Svg,
            "dxf" => FileKind::Dxf,
            "dwg" => FileKind::Dwg,
            _ => return None,
        })
    }

    /// Drawn at full size, not on a page.
    fn is_cad(self) -> bool {
        matches!(self, FileKind::Dxf | FileKind::Dwg)
    }

    /// What its underlays count in.
    fn mm_per_unit(self) -> f64 {
        match self {
            FileKind::Pdf => MM_PER_POINT,
            _ => 1.0,
        }
    }
}

/// Where an underlay came from, by its source.
struct Origin {
    kind: FileKind,
    page: Option<u32>,
    /// What the import called it.
    title: String,
}

impl Origin {
    /// None for one that isn't the drawing of a file: an import's pictures, a 3D model's
    /// views.
    fn of(u: &Underlay) -> Option<Self> {
        if let Some((name, page)) = u.source.rsplit_once(PAGE)
            && let Ok(page) = page.parse()
        {
            // (Numbered only when there were more pages than one, which isn't kept.)
            let numbered = page_title(name, page);
            return Some(Self {
                kind: FileKind::Pdf,
                page: Some(page),
                title: if u.name == numbered {
                    numbered
                } else {
                    stem(name).to_owned()
                },
            });
        }
        if u.prims.is_empty() && u.glyphs.is_empty() {
            return None;
        }
        // (A PDF's says its page.)
        let lower = u.source.to_ascii_lowercase();
        let kind = if lower.ends_with(".ai") {
            // (An Illustrator file with no page is the PostScript kind.)
            FileKind::Ai
        } else {
            FileKind::of(&lower).filter(|k| *k != FileKind::Pdf)?
        };
        Some(Self {
            kind,
            page: None,
            title: stem(&u.source).to_owned(),
        })
    }
}

/// Whether [`Editor::replace_underlay`] takes a CAD drawing (`true`) or a page (`false`) in
/// the place of `u`. `None`: neither, for it isn't one file's drawing.
pub fn replaceable_by_cad(u: &Underlay) -> Option<bool> {
    Origin::of(u).map(|o| o.kind.is_cad())
}

impl Editor {
    /// Re-index underlays that were added, moved or changed since the last call.
    pub fn update_underlays(&mut self) {
        let doc = &self.doc;
        let cache = &mut self.underlay_cache;
        cache
            .entries
            .retain(|c| doc.underlay(c.id).is_some_and(|u| key_of(u) == c.key));
        for (id, u) in doc.underlays() {
            if !cache.entries.iter().any(|c| c.id == id) {
                cache.entries.push(Cached {
                    id,
                    key: key_of(u),
                    index: RefIndex::new(u.shapes()),
                    glyphs: RefIndex::new(u.glyph_shapes()),
                    whole: Default::default(),
                });
            }
        }
        cache.entries.sort_by_key(|c| c.id);
    }

    fn cached(&self, id: UnderlayId) -> Option<&RefIndex> {
        self.cached_entry(id).map(|c| &c.index)
    }

    fn cached_entry(&self, id: UnderlayId) -> Option<&Cached> {
        let u = self.doc.underlay(id)?;
        self.underlay_cache
            .entries
            .iter()
            .find(|c| c.id == id && c.key == key_of(u))
    }

    /// The pictures of visible underlays, each with its underlay.
    pub fn underlay_pictures(&self) -> Vec<(UnderlayId, drift_core::CanvasImage)> {
        let mut out = Vec::new();
        for (id, u) in self.doc.underlays().filter(|(_, u)| u.visible) {
            for image in u.images.iter() {
                let region = match u.crop {
                    Some(_) => {
                        let shown = image.shown(u.crop);
                        if shown.is_empty() {
                            continue;
                        }
                        Some(shown.into_iter().map(|p| u.to_world(p)).collect())
                    }
                    None => None,
                };
                out.push((
                    id,
                    drift_core::CanvasImage {
                        pixels: image.rgba.clone(),
                        width: image.width,
                        height: image.height,
                        corners: image.corners().map(|p| u.to_world(p)),
                        opacity: u.opacity as f32,
                        region,
                    },
                ));
            }
        }
        out
    }

    /// The visible underlays' items in view, in runs to draw one after another. An underlay
    /// wholly in view gives its items as kept (big ones have hundreds of thousands).
    pub fn underlay_items(&self, view: Bounds, dark: bool) -> Vec<std::rc::Rc<Vec<SketchItem>>> {
        let mut runs = Vec::new();
        for (id, u) in self.doc.underlays() {
            if !u.visible {
                continue;
            }
            let Some(cached) = self.cached_entry(id) else {
                continue;
            };
            let base = u.color.map_or_else(|| default_color(dark), |c| c.0);
            let color = mix(base, background(dark), u.opacity);
            let item =
                |s: &Shape| SketchItem::new(*s).with_look(Some(color), 0, LineType::Continuous);
            // Mostly in view (fitted, or panned a little): all of it, as kept. The canvas
            // leaves out what is off screen, and the tree gives the items in the same order
            // whatever the box, so it draws what a query of the view would.
            let mostly_in_view = |index: &RefIndex| {
                index.bounds().is_none_or(|b| {
                    let size = b.max - b.min;
                    let seen = (view.max.min(b.max) - view.min.max(b.min)).max(DVec2::ZERO);
                    seen.x * seen.y >= 0.5 * size.x * size.y
                        && seen.x >= 0.5 * size.x
                        && seen.y >= 0.5 * size.y
                })
            };
            if mostly_in_view(&cached.index) && mostly_in_view(&cached.glyphs) {
                let mut whole = cached.whole.borrow_mut();
                if whole.as_ref().is_none_or(|w| w.color != color) {
                    let all = |index: &RefIndex| {
                        let every = index.bounds().unwrap_or(view);
                        std::rc::Rc::new(index.query(every).map(item).collect())
                    };
                    *whole = Some(WholeItems {
                        color,
                        curves: all(&cached.index),
                        glyphs: all(&cached.glyphs),
                    });
                }
                if let Some(w) = &*whole {
                    runs.push(w.curves.clone());
                    runs.push(w.glyphs.clone());
                }
                continue;
            }
            runs.push(std::rc::Rc::new(
                cached
                    .index
                    .query(view)
                    .chain(cached.glyphs.query(view))
                    .map(item)
                    .collect(),
            ));
        }
        runs
    }

    /// The best snap onto a visible underlay with snapping on, of the snap kinds turned on.
    pub fn underlay_snap(&self, p: DVec2, tolerance: f64) -> Option<Snap> {
        let kinds = self.prefs.snap_kinds;
        let mut best: Option<(Snap, f64)> = None;
        for (id, u) in self.doc.underlays() {
            if !(u.visible && u.snap) {
                continue;
            }
            if let Some(s) = self.cached(id).and_then(|i| i.snap_to(p, tolerance, kinds)) {
                let d = s.at.distance(p);
                if best
                    .as_ref()
                    .is_none_or(|(b, bd)| (s.kind.priority(), d) < (b.kind.priority(), *bd))
                {
                    best = Some((s, d));
                }
            }
        }
        best.map(|(s, _)| s)
    }

    /// Snap to the sketch, to copies of blocks and to underlays: the sketch wins ties, and a
    /// grid snap only applies when nothing else is closer. A snap along a curve goes in grid
    /// steps while grid snapping is on ([`drift_geom::on_curve_to_grid`]).
    pub fn snap(
        &self,
        p: DVec2,
        options: SnapOptions,
        exclude: impl Fn(EntityId) -> bool,
    ) -> Option<Snap> {
        self.snap_excluding(p, options, exclude, |_| false)
    }

    /// [`snap`](Self::snap), passing over the copies of blocks `exclude_copy` names too
    /// (those moving with the selection).
    pub fn snap_excluding(
        &self,
        p: DVec2,
        options: SnapOptions,
        exclude: impl Fn(EntityId) -> bool,
        exclude_copy: impl Fn(drift_core::InstanceId) -> bool,
    ) -> Option<Snap> {
        let snap = self.snap_off_grid_too(p, options, exclude, exclude_copy)?;
        let grid = options
            .grid
            .filter(|g| *g > 0.0 && self.prefs.snap_kinds.has(SnapKind::Grid));
        match grid {
            Some(g) if snap.kind == SnapKind::OnCurve => Some(
                self.curve_snapped(snap)
                    .map_or(snap, |s| drift_geom::on_curve_to_grid(snap, &s, p, g)),
            ),
            _ => Some(snap),
        }
    }

    /// The curve an on-curve snap is on: the sketch's, or a block copy's or underlay's.
    pub(crate) fn curve_snapped(&self, snap: Snap) -> Option<Shape> {
        if let Some(id) = snap.entity {
            return self.index.shape(id).copied();
        }
        let same = drift_core::tolerance::same(snap.at.abs().max_element());
        let here = Bounds::from_center_half_size(snap.at, DVec2::splat(same));
        let on = |s: &Shape| {
            !matches!(s, Shape::Point(_))
                && drift_geom::nearest_point(s, snap.at).distance(snap.at) <= same
        };
        let copies = self.doc.instances().filter(|(id, c)| {
            self.instance_visible(c) && self.instance_bounds(*id).intersects(&here)
        });
        for (id, _) in copies {
            if let Some(item) = self
                .doc
                .instance_shown(id)
                .into_iter()
                .find(|i| on(&i.shape))
            {
                return Some(item.shape);
            }
        }
        self.doc
            .underlays()
            .filter(|(_, u)| u.visible && u.snap)
            .filter_map(|(id, _)| self.cached(id))
            .find_map(|i| i.query(here).find(|s| on(s)).copied())
    }

    /// The curves of the underlays snapped to that reach into `here`.
    pub(crate) fn underlay_shapes_near(&self, here: Bounds) -> Vec<Shape> {
        self.doc
            .underlays()
            .filter(|(_, u)| u.visible && u.snap)
            .filter_map(|(id, _)| self.cached(id))
            .flat_map(|i| i.query(here).copied().collect::<Vec<_>>())
            .collect()
    }

    /// [`snap_excluding`](Self::snap_excluding), but anywhere along a curve.
    fn snap_off_grid_too(
        &self,
        p: DVec2,
        options: SnapOptions,
        exclude: impl Fn(EntityId) -> bool,
        exclude_copy: impl Fn(drift_core::InstanceId) -> bool,
    ) -> Option<Snap> {
        let scope = self.snap_scope();
        let sketch = self.sketch_snap_in(p, options, exclude, scope.as_ref());
        let snap = self.with_origin_and_underlays(p, options, sketch);
        if scope.is_some() {
            return snap;
        }
        let Some(block) = self.block_snap(p, options.tolerance, exclude_copy) else {
            return snap;
        };
        match snap {
            Some(s) if s.kind != SnapKind::Grid => {
                let (ds, db) = (s.at.distance(p), block.at.distance(p));
                if (block.kind.priority(), db) < (s.kind.priority(), ds) {
                    Some(block)
                } else {
                    Some(s)
                }
            }
            _ => Some(block),
        }
    }

    /// Whether the pointer may snap to an entity: its layer is snappable (for a point, the
    /// layer of a curve it belongs to, if any is).
    pub fn snappable(&self, id: EntityId) -> bool {
        let on = |e: EntityId| self.doc.layer_of(e).snappable;
        match self.doc.get(id) {
            Some(e) if e.kind.is_point() => {
                // (Asked of every point near the pointer on every move: looking through the
                // whole drawing for the curves on each took a third of a frame on a big one,
                // #253. A curve the index has on it that says yes is enough; one that says no
                // tells nothing of those it leaves out, on hidden layers. Nor is there
                // anything to look for with no layer kept from snapping.)
                if self.index.is_current(&self.doc) && self.index.users_of(id).any(on)
                    || self.doc.layers().all(|(_, l)| l.snappable)
                {
                    return true;
                }
                let mut users = self.doc.users_of(id).peekable();
                if users.peek().is_none() {
                    on(id)
                } else {
                    users.any(on)
                }
            }
            _ => on(id),
        }
    }

    /// Snap to the sketch alone (no origin, underlays or copies of blocks), as
    /// [`snap`](Self::snap) does: of the snap kinds turned on, on snappable layers. For what
    /// is made on a sheet through a view, which shows the drawing as it will be once a block
    /// edited in place is finished: everything but that edit's temporary geometry. Those
    /// entities aren't drawn there (the copy is, and copies aren't snapped to), and finishing
    /// the edit deletes them, which would take with it whatever was attached to them.
    pub fn sketch_snap(
        &self,
        p: DVec2,
        options: SnapOptions,
        exclude: impl Fn(EntityId) -> bool,
    ) -> Option<Snap> {
        let editing = self.snap_scope();
        self.sketch_snap_in(
            p,
            options,
            |id| exclude(id) || editing.as_ref().is_some_and(|s| s.contains(&id)),
            None,
        )
    }

    fn sketch_snap_in(
        &self,
        p: DVec2,
        options: SnapOptions,
        exclude: impl Fn(EntityId) -> bool,
        scope: Option<&crate::editor::EditScope>,
    ) -> Option<Snap> {
        // (Walls' hidden centrelines aren't snapped to. In a block being edited, only its own
        // geometry is: a join to anything else, other copies included, would be lost when
        // the edit is written back.)
        let hidden = self.hidden_centrelines();
        self.index.snap_to(p, options, self.prefs.snap_kinds, |id| {
            exclude(id)
                || hidden.contains(&id)
                || !self.snappable(id)
                || scope.is_some_and(|s| !s.contains(&id))
        })
    }

    /// `sketch` (the sketch's snap) against the origin and the underlays.
    fn with_origin_and_underlays(
        &self,
        p: DVec2,
        options: SnapOptions,
        sketch: Option<Snap>,
    ) -> Option<Snap> {
        let kinds = self.prefs.snap_kinds;
        // The origin is always there to snap to. A point of the sketch at it comes first (it
        // can be joined to); anything else there gives way.
        let sketch = match sketch {
            Some(s) if s.kind.is_point() => Some(s),
            _ if kinds.has(SnapKind::Origin) && p.length() <= options.tolerance => Some(Snap {
                at: DVec2::ZERO,
                kind: SnapKind::Origin,
                entity: None,
            }),
            other => other,
        };
        let Some(reference) = self.underlay_snap(p, options.tolerance) else {
            return sketch;
        };
        match sketch {
            Some(s) if s.kind != SnapKind::Grid => {
                let (ds, dr) = (s.at.distance(p), reference.at.distance(p));
                if (reference.kind.priority(), dr) < (s.kind.priority(), ds) {
                    Some(reference)
                } else {
                    Some(s)
                }
            }
            _ => Some(reference),
        }
    }

    /// Add an underlay as one undo step, and pick it.
    pub fn add_underlay(&mut self, underlay: Underlay) -> UnderlayId {
        self.doc.begin();
        let id = self.doc.add_underlay(underlay);
        self.commit("Add underlay");
        self.selected_underlay = Some(id);
        id
    }

    /// Place a picture (a PNG or JPEG file, as read) `width` wide with its lower-left corner
    /// at `at`, as one undo step, and pick it. It goes on the current layer, over that
    /// layer's fills and pictures and under its curves, and shows as it is (not faded, and
    /// nothing snaps to it).
    pub fn place_picture(
        &mut self,
        name: &str,
        picture: drift_io::picture::Picture,
        at: DVec2,
        width: f64,
    ) -> Result<UnderlayId, String> {
        if !(width > 0.0 && width.is_finite() && at.is_finite()) {
            return Err("The picture's width must be more than zero".into());
        }
        let layer = self.doc.current_layer();
        let top = self
            .doc
            .fills()
            .filter(|(_, f)| f.layer == layer)
            .map(|(_, f)| f.order)
            .chain(
                self.doc
                    .underlays()
                    .filter(|(_, u)| u.layer == Some(layer))
                    .map(|(_, u)| u.order),
            )
            .max();
        let mut u = Underlay::new(stem(name), name, Vec::new());
        u.images = std::sync::Arc::new(vec![picture.image(width)]);
        u.at = at;
        u.opacity = 1.0;
        u.snap = false;
        u.layer = Some(layer);
        u.order = top.map_or(0, |o| o.saturating_add(1));
        self.doc.begin();
        let id = self.doc.add_underlay(u);
        self.commit("Place picture");
        self.selected_underlay = Some(id);
        Ok(id)
    }

    /// Whether an underlay is a picture placed on the drawing: it has pictures and is on a
    /// layer (one beneath the drawing is a reference, picked in the Layers panel only).
    pub fn is_placed_picture(&self, id: UnderlayId) -> bool {
        self.doc
            .underlay(id)
            .is_some_and(|u| u.layer.is_some() && !u.images.is_empty())
    }

    /// Pin a placed picture where it is, or unpin it (as Revit pins things): pinned, it is
    /// still picked by a click, but nothing moves, turns, scales, crops or deletes it, and a
    /// drag over it starts a selection box. One undo step.
    pub fn pin_picture(&mut self, id: UnderlayId, pinned: bool) {
        let label = if pinned {
            "Pin picture"
        } else {
            "Unpin picture"
        };
        self.update_underlay(id, label, |u| u.locked = pinned);
    }

    /// Whether a picture is pinned.
    pub fn picture_pinned(&self, id: UnderlayId) -> bool {
        self.doc.underlay(id).is_some_and(|u| u.locked)
    }

    /// The placed picture at `p`, for a click to pick: the topmost one that shows there
    /// (by its layer's place, then its order in the layer), pinned or not, on a layer that
    /// shows and isn't locked.
    pub fn picture_at(&self, p: DVec2) -> Option<UnderlayId> {
        let ranks = self.doc.layer_ranks();
        self.doc
            .underlays()
            .filter(|(_, u)| u.visible && !u.images.is_empty())
            .filter_map(|(id, u)| {
                let layer = u.layer?;
                let on = self.doc.layer(layer)?;
                if !on.visible || on.locked {
                    return None;
                }
                let local = u.to_local(p);
                let hit = u.images.iter().any(|image| {
                    let shown = image.shown(u.crop);
                    shown.len() >= 3 && {
                        // Inside a convex outline: on one side of every edge.
                        let sides = (0..shown.len()).map(|k| {
                            let (a, b) = (shown[k], shown[(k + 1) % shown.len()]);
                            (b - a).perp_dot(local - a)
                        });
                        let (mut left, mut right) = (false, false);
                        for s in sides {
                            left |= s > 0.0;
                            right |= s < 0.0;
                        }
                        !(left && right)
                    }
                });
                hit.then(|| ((ranks.get(&layer).copied().unwrap_or(0), u.order, id), id))
            })
            .max_by_key(|(key, _)| *key)
            .map(|(_, id)| id)
    }

    /// The outline of the picked picture (what shows of each of its pictures), drawn as
    /// picked: nothing for an underlay that isn't a placed picture.
    pub fn picked_picture_outline(&self) -> Vec<SketchItem> {
        let Some(u) = self
            .selected_underlay
            .filter(|id| self.is_placed_picture(*id))
            .and_then(|id| self.doc.underlay(id))
            .filter(|u| u.visible)
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for image in u.images.iter() {
            let shown: Vec<DVec2> = image
                .shown(u.crop)
                .into_iter()
                .map(|p| u.to_world(p))
                .collect();
            for k in 0..shown.len() {
                let line = Shape::Line {
                    a: shown[k],
                    b: shown[(k + 1) % shown.len()],
                };
                out.push(SketchItem::new(line).with_emphasis(drift_core::Emphasis::Selected));
            }
        }
        out
    }

    /// Cut an underlay's pictures to the rectangle with opposite corners `a` and `b` (in
    /// the sketch; the rectangle lies along the underlay, turned as it is), or show all of
    /// them again with `None`. One undo step.
    pub fn crop_underlay(
        &mut self,
        id: UnderlayId,
        corners: Option<(DVec2, DVec2)>,
    ) -> Result<(), String> {
        let u = self.doc.underlay(id).ok_or("That underlay is gone")?;
        if u.locked {
            return Err("The underlay is locked".into());
        }
        let crop = match corners {
            Some((a, b)) => {
                let (a, b) = (u.to_local(a), u.to_local(b));
                let crop = [a.min(b), a.max(b)];
                if !(crop[1].x > crop[0].x && crop[1].y > crop[0].y) {
                    return Err("Pick two different corners".into());
                }
                if u.images.iter().all(|i| i.shown(Some(crop)).is_empty()) {
                    return Err("The crop would leave nothing of the picture".into());
                }
                Some(crop)
            }
            None => None,
        };
        let label = if crop.is_some() {
            "Crop picture"
        } else {
            "Remove crop"
        };
        self.update_underlay(id, label, |u| u.crop = crop);
        Ok(())
    }

    /// Import an SVG drawing (as read) as an underlay drawn at 1 : `scale`, the lower-left
    /// corner of its paper at the origin.
    pub fn import_svg_underlay(
        &mut self,
        name: &str,
        art: &drift_io::vector::Artwork,
        scale: f64,
    ) -> Result<UnderlayReport, String> {
        Ok(self.add_drawn(svg_underlay(name, art, scale)?))
    }

    /// Import page `page` of a PDF as an underlay drawn at 1 : `scale` (1 for paper size), its
    /// lower-left corner at the origin, with its pictures or without them.
    pub fn import_pdf_underlay(
        &mut self,
        name: &str,
        bytes: &[u8],
        page: u32,
        scale: f64,
        images: bool,
    ) -> Result<UnderlayReport, String> {
        Ok(self.add_drawn(pdf_underlay(name, bytes, page, scale, images)?))
    }

    /// A DXF or DWG drawing's curves (as read, in mm) as an underlay drawn at 1 : `scale`.
    pub fn import_cad_underlay(
        &mut self,
        name: &str,
        import: &drift_io::dxf::DxfImport,
        scale: f64,
    ) -> Result<UnderlayReport, String> {
        Ok(self.add_drawn(cad_underlay(name, import, scale)?))
    }

    /// Part of a DXF or DWG drawing (`import`: a block of it, or a view of the 3D model it
    /// holds), called `part`, as an underlay drawn at 1 : `scale`. It says which part it is,
    /// and so isn't taken for the file's whole drawing: a newer version of the file, which
    /// is all of it, can't replace it.
    pub fn import_cad_part_underlay(
        &mut self,
        name: &str,
        part: &str,
        import: &drift_io::dxf::DxfImport,
        scale: f64,
    ) -> Result<UnderlayReport, String> {
        let mut drawn = cad_underlay(name, import, scale)?;
        drawn.underlay.name = part.to_owned();
        drawn.underlay.source = format!("{name} ({part})");
        Ok(self.add_drawn(drawn))
    }

    fn add_drawn(&mut self, drawn: Drawn) -> UnderlayReport {
        let id = self.add_underlay(drawn.underlay);
        UnderlayReport {
            id,
            curves: drawn.curves,
            page: drawn.page,
            skipped: drawn.skipped,
            assumed: Vec::new(),
        }
    }

    /// Put what the file called `name` holds in `bytes` in the place of underlay `id`'s
    /// drawing (one undo step): the position, scale, turn, color, opacity, layer and switches
    /// stay as they are, and so does the page of a PDF. Refused, with nothing changed, when
    /// the file can't be read, or is of another kind than the underlay: a page drawn at a
    /// scale can't stand in for a CAD drawing at full size. (Locked says where it is, so a
    /// locked underlay takes a new drawing too.)
    pub fn replace_underlay(
        &mut self,
        id: UnderlayId,
        name: &str,
        bytes: &[u8],
    ) -> Result<UnderlayReport, String> {
        let old = self.doc.underlay(id).ok_or("that underlay is gone")?;
        let was = Origin::of(old).ok_or("this underlay isn't one file's drawing")?;
        let lower = name.to_ascii_lowercase();
        let kind = if bytes.starts_with(b"%PDF") {
            FileKind::Pdf
        } else if drift_io::ai::is_postscript(bytes) {
            FileKind::Ai
        } else {
            FileKind::of(&lower)
                .filter(|k| *k != FileKind::Pdf)
                .ok_or("an underlay is a DWG, DXF, SVG, PDF or Illustrator drawing")?
        };
        if kind.is_cad() != was.kind.is_cad() {
            return Err(if kind.is_cad() {
                "it is a CAD drawing at full size, and the underlay is a page drawn at a scale. \
                 Import it as an underlay of its own"
            } else {
                "it is a page drawn at a scale, and the underlay is a CAD drawing at full size. \
                 Import it as an underlay of its own"
            }
            .into());
        }
        let unit = self.doc.units().length.mm_per_unit();
        let mut assumed = Vec::new();
        let mut cad = |import: &drift_io::dxf::DxfImport| {
            if !import.says_unit {
                assumed.push(format!(
                    "it doesn't say its unit: read in {}",
                    self.doc.units().length.symbol()
                ));
            }
            cad_underlay(name, import, 1.0)
        };
        let mut drawn = match kind {
            FileKind::Pdf => {
                let page = was.page.unwrap_or(1);
                let pages = drift_io::pdf_import::page_count(bytes)?;
                if page > pages {
                    return Err(format!(
                        "the underlay is page {page}, and it has {pages} page{}",
                        if pages == 1 { "" } else { "s" }
                    ));
                }
                pdf_underlay(name, bytes, page, 1.0, true)?
            }
            FileKind::Svg => {
                let stem = stem(name);
                let art = drift_io::svg_import::read(&String::from_utf8_lossy(bytes), stem)?;
                svg_underlay(name, &art, 1.0)?
            }
            FileKind::Ai => svg_underlay(name, &drift_io::ai::read(bytes, stem(name))?, 1.0)?,
            FileKind::Dxf => {
                let import = drift_io::dxf::read(&drift_io::dxf::decode(bytes), unit)?;
                cad(&import)?
            }
            FileKind::Dwg => cad(&read_dwg(bytes, unit)?)?,
        };
        // (One without pictures may have been imported so.)
        let pictures = drawn.underlay.images.len();
        if pictures > 0 && old.images.is_empty() && drawn.curves > 0 {
            drawn.underlay.images = old.images.clone();
            assumed.push(format!(
                "without its {pictures} picture{}, as the old one has none",
                if pictures == 1 { "" } else { "s" }
            ));
        }
        let new = drawn.underlay;
        let next = Underlay {
            // (One given a name of its own keeps it.)
            name: if old.name == was.title {
                new.name
            } else {
                old.name.clone()
            },
            source: new.source,
            prims: new.prims,
            images: new.images,
            glyphs: new.glyphs,
            // (Drawn at the same scale, whatever the two files count in.)
            scale: old.scale * (kind.mm_per_unit() / was.kind.mm_per_unit()),
            ..old.clone()
        };
        self.update_underlay(id, "Replace underlay", |u| *u = next);
        Ok(UnderlayReport {
            id,
            curves: drawn.curves,
            page: drawn.page,
            skipped: drawn.skipped,
            assumed,
        })
    }

    /// Change an underlay as one undo step.
    pub fn update_underlay(&mut self, id: UnderlayId, label: &str, f: impl FnOnce(&mut Underlay)) {
        let Some(mut u) = self.doc.underlay(id).cloned() else {
            return;
        };
        f(&mut u);
        if self.doc.underlay(id) == Some(&u) {
            return;
        }
        self.doc.begin();
        self.doc.set_underlay(id, u);
        self.commit(label);
    }

    /// Change an underlay; `continuing` folds the change into the previous undo step (while a
    /// slider is dragged).
    pub fn adjust_underlay(
        &mut self,
        id: UnderlayId,
        continuing: bool,
        f: impl FnOnce(&mut Underlay),
    ) {
        let Some(mut u) = self.doc.underlay(id).cloned() else {
            return;
        };
        f(&mut u);
        self.doc.begin();
        self.doc.set_underlay(id, u);
        let tx = self.doc.commit("Edit underlay");
        if continuing {
            self.history.merge_into_last(tx);
        } else {
            self.history.push(tx);
        }
        self.sync();
    }

    pub fn remove_underlay(&mut self, id: UnderlayId) {
        self.doc.begin();
        self.doc.remove_underlay(id);
        self.commit("Delete underlay");
        if self.selected_underlay == Some(id) {
            self.selected_underlay = None;
        }
    }

    /// Scale an underlay so the sketch distance from `a` to `b` (points on it) becomes
    /// `distance`, keeping `a` in place.
    pub fn calibrate_underlay(
        &mut self,
        id: UnderlayId,
        a: DVec2,
        b: DVec2,
        distance: f64,
    ) -> Result<(), String> {
        let mut u = self
            .doc
            .underlay(id)
            .cloned()
            .ok_or("That underlay is gone")?;
        if u.locked {
            return Err("The underlay is locked".into());
        }
        u.calibrate(a, b, distance)?;
        self.doc.begin();
        self.doc.set_underlay(id, u);
        self.commit("Calibrate underlay");
        Ok(())
    }

    /// Scale what the last import brought in about `a` so the distance from `a` to `b` is
    /// `distance` (one undo step): its curves, text and, through their outlines, its fills.
    /// Returns the factor it was scaled by.
    pub fn calibrate_import(&mut self, a: DVec2, b: DVec2, distance: f64) -> Result<f64, String> {
        let Some(set) = self.last_import.clone() else {
            return Err("Nothing imported to calibrate".into());
        };
        let measured = a.distance(b);
        if measured < 1e-9 {
            return Err("Pick two different points".into());
        }
        if distance.is_nan() || distance <= 0.0 {
            return Err("The distance must be more than zero".into());
        }
        let k = distance / measured;
        let to = |p: DVec2| a + (p - a) * k;
        let entities: Vec<EntityId> = set
            .entities
            .iter()
            .copied()
            .filter(|id| self.doc.get(*id).is_some())
            .collect();
        let points = self.doc.defining_points(entities.iter().copied());
        self.doc.begin();
        for p in &points {
            if let Ok(at) = self.doc.point(*p) {
                let _ = self.doc.set_point(*p, to(at));
            }
        }
        for id in &entities {
            if let Some(drift_core::EntityKind::Circle { radius, .. }) =
                self.doc.get(*id).map(|e| e.kind)
            {
                let _ = self.doc.set_radius(*id, radius * k);
            }
        }
        self.doc.normalize_arcs_using(&points);
        for id in &set.texts {
            if let Some(mut t) = self.doc.text(*id).cloned() {
                t.at = to(t.at);
                t.height *= k;
                t.wrap = t.wrap.map(|w| w * k);
                self.doc.set_text(*id, t);
            }
        }
        // Its pictures, with it.
        for id in &set.underlays {
            if let Some(mut u) = self.doc.underlay(*id).cloned() {
                u.at = to(u.at);
                u.scale *= k;
                self.doc.set_underlay(*id, u);
            }
        }
        // (As the import itself: what it brought on locked layers is scaled with the rest.)
        if !self.commit_import("Calibrate import") {
            let why = self.out.notice.take();
            return Err(why.unwrap_or_else(|| "The import couldn't be scaled".into()));
        }
        Ok(k)
    }

    /// Move an underlay so the point `from` lands on `to`.
    pub fn move_underlay(&mut self, id: UnderlayId, from: DVec2, to: DVec2) -> Result<(), String> {
        let locked = self.doc.underlay(id).ok_or("That underlay is gone")?.locked;
        if locked {
            return Err("The underlay is locked".into());
        }
        self.update_underlay(id, "Move underlay", |u| u.at += to - from);
        Ok(())
    }

    /// Replace an underlay with ordinary geometry on the current layer (picked afterwards).
    /// Polylines become connected lines.
    pub fn convert_underlay(&mut self, id: UnderlayId) -> usize {
        let Some(u) = self.doc.underlay(id).cloned() else {
            return 0;
        };
        if u.prims.is_empty() {
            // (A scan, or what an earlier conversion left.)
            return 0;
        }
        self.doc.begin();
        let mut points: std::collections::HashMap<(i64, i64), EntityId> = Default::default();
        // Points closer than a micrometre are shared, so traced outlines stay connected.
        let mut point = |doc: &mut drift_core::Document, p: DVec2| -> EntityId {
            let key = ((p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64);
            *points.entry(key).or_insert_with(|| doc.add_point(p))
        };
        let mut created = Vec::new();
        for shape in u.shapes() {
            let made = match shape {
                Shape::Point(_) => None,
                Shape::Line { a, b } => {
                    let (pa, pb) = (point(&mut self.doc, a), point(&mut self.doc, b));
                    (pa != pb).then(|| self.doc.add_line(pa, pb).ok()).flatten()
                }
                Shape::Circle { center, radius } => {
                    let c = point(&mut self.doc, center);
                    self.doc.add_circle(c, radius).ok()
                }
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => {
                    let c = point(&mut self.doc, center);
                    let s = point(&mut self.doc, center + DVec2::from_angle(start) * radius);
                    let e = point(
                        &mut self.doc,
                        center + DVec2::from_angle(start + sweep) * radius,
                    );
                    self.doc.add_arc(c, s, e).ok()
                }
                // Underlay curves are never ellipses (they're flattened on import).
                Shape::Ellipse { .. } | Shape::Bezier { .. } => None,
            };
            if let Some(e) = made {
                self.doc.set_style(e, LineKind::Solid);
                created.push(e);
            }
        }
        // Its pictures and text stay, as an underlay of their own.
        if u.images.is_empty() && u.glyphs.is_empty() {
            self.doc.remove_underlay(id);
        } else {
            self.doc.set_underlay(
                id,
                Underlay {
                    prims: std::sync::Arc::new(Vec::new()),
                    // (No longer the file's drawing, for a newer version of it to replace.)
                    source: format!("{}{LEFT}", u.source),
                    ..u
                },
            );
        }
        if !self.commit("Convert underlay") {
            return 0;
        }
        self.selected_underlay = None;
        self.selection = created.iter().copied().collect();
        created.len()
    }

    /// The underlay to act on: the picked one, else the only one.
    pub fn active_underlay(&self) -> Option<UnderlayId> {
        self.selected_underlay
            .filter(|id| self.doc.underlay(*id).is_some())
            .or_else(|| {
                let mut all = self.doc.underlays();
                match (all.next(), all.next()) {
                    (Some((id, _)), None) => Some(id),
                    _ => None,
                }
            })
    }
}

/// Read a DWG drawing, like a DXF one (see `drift_io::dwg_import`).
pub fn read_dwg(bytes: &[u8], mm_per_unit: f64) -> Result<drift_io::dxf::DxfImport, String> {
    read_dwg_at(bytes, mm_per_unit, 1.0)
}

/// Read a DWG drawing drawn at 1 : `drawn_at`.
#[cfg(feature = "dwg")]
pub fn read_dwg_at(
    bytes: &[u8],
    mm_per_unit: f64,
    drawn_at: f64,
) -> Result<drift_io::dxf::DxfImport, String> {
    drift_io::dwg_import::read_at(bytes, mm_per_unit, drawn_at)
}

/// [`read_dwg`], and the DXF text the file was read as (see
/// `drift_io::dwg_import::read_with_text`).
#[cfg(feature = "dwg")]
pub(crate) fn read_dwg_with_text(
    bytes: &[u8],
    mm_per_unit: f64,
) -> Result<(drift_io::dxf::DxfImport, String), String> {
    drift_io::dwg_import::read_with_text(bytes, mm_per_unit, 1.0)
}

/// [`read_dwg`], and its text: not in builds without the `dwg` feature.
#[cfg(not(feature = "dwg"))]
pub(crate) fn read_dwg_with_text(
    bytes: &[u8],
    mm_per_unit: f64,
) -> Result<(drift_io::dxf::DxfImport, String), String> {
    read_dwg(bytes, mm_per_unit).map(|import| (import, String::new()))
}

/// Read a DWG drawing: not in builds without the `dwg` feature.
#[cfg(not(feature = "dwg"))]
pub fn read_dwg_at(
    _bytes: &[u8],
    _mm_per_unit: f64,
    _drawn_at: f64,
) -> Result<drift_io::dxf::DxfImport, String> {
    Err("this build of Drift can't read DWG files; save the drawing as DXF".into())
}

#[cfg(test)]
mod tests {
    use drift_core::{Document, EntityKind, RefPrim};
    use drift_geom::SnapOptions;

    use super::*;
    use crate::editor::Pointer;
    use crate::tools::{Input, Modifiers, Tool, ToolKind};

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A pointer snapped the way the canvas snaps (sketch and underlays).
    fn ptr(ed: &Editor, at: DVec2) -> Pointer {
        let mut p = Pointer::new(at, 0.5);
        p.snap = ed.snap(
            at,
            SnapOptions {
                tolerance: 0.5,
                grid: None,
                from: None,
            },
            |_| false,
        );
        p
    }

    fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
        let p = ptr(ed, at);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }

    /// A 100 × 50 rectangle (as a closed polyline) and a diagonal line.
    fn plan() -> Underlay {
        Underlay::new(
            "Plan",
            "plan.pdf, page 1",
            vec![
                RefPrim::Polyline(vec![
                    v(0.0, 0.0),
                    v(100.0, 0.0),
                    v(100.0, 50.0),
                    v(0.0, 50.0),
                    v(0.0, 0.0),
                ]),
                RefPrim::Line(v(0.0, 0.0), v(100.0, 50.0)),
            ],
        )
    }

    /// A snap kind turned off gives way to the next best that is on, on an underlay as on
    /// the sketch; the origin too goes with its kind.
    /// What may be snapped to is told without looking through the drawing (#253), and is what
    /// looking tells: a curve by its layer, a point by the layer of any curve on it, those on
    /// hidden layers included.
    #[test]
    fn what_may_be_snapped_to_is_as_looking_through_the_drawing_tells() {
        let mut ed = Editor::new(drift_core::Document::new());
        let layers: Vec<drift_core::LayerId> =
            (0..4).map(|k| ed.add_layer(&format!("L{k}"))).collect();
        ed.doc.begin();
        let points: Vec<EntityId> = (0..40)
            .map(|k| {
                ed.doc
                    .add_point(DVec2::new(f64::from(k), f64::from(k * k % 7)))
            })
            .collect();
        for k in 0..60usize {
            let (a, b) = (points[k * 7 % 37], points[(k * 11 + 1) % 37]);
            if a != b {
                let line = ed.doc.add_line(a, b).unwrap();
                ed.doc.set_entity_layer(line, layers[k % 4]).unwrap();
            }
        }
        for (k, p) in points.iter().enumerate() {
            ed.doc.set_entity_layer(*p, layers[k % 3]).unwrap();
        }
        ed.commit("Lines");
        // (Every way of the four layers shown or hidden, snapped to or not.)
        for ways in 0..256u32 {
            for (k, id) in layers.iter().enumerate() {
                let mut l = ed.doc.layer(*id).unwrap().clone();
                l.visible = ways >> (2 * k) & 1 == 0;
                l.snappable = ways >> (2 * k + 1) & 1 == 0;
                ed.update_layer(*id, l);
            }
            ed.sync();
            let on = |e: EntityId| ed.doc.layer_of(e).snappable;
            for (id, e) in ed.doc.iter() {
                let users: Vec<EntityId> = ed.doc.users_of(id).collect();
                let looked = if e.kind.is_point() && !users.is_empty() {
                    users.into_iter().any(on)
                } else {
                    on(id)
                };
                assert_eq!(ed.snappable(id), looked, "{id:?}, {ways:08b}");
            }
        }
    }

    #[test]
    fn underlay_and_origin_snaps_keep_to_the_snap_kinds() {
        let mut ed = Editor::default();
        ed.add_underlay(plan());
        ed.update_underlays();
        let options = SnapOptions {
            tolerance: 0.5,
            grid: None,
            from: None,
        };
        let snap = |ed: &Editor, at: DVec2| ed.snap(at, options, |_| false);
        let points_off = drift_geom::SnapKinds::ALL
            .with(SnapKind::Endpoint, false)
            .with(SnapKind::Point, false)
            .with(SnapKind::Origin, false);
        // By the rectangle's corner: the corner, or with points off, the side nearest.
        assert_eq!(
            snap(&ed, v(99.8, 0.3)).map(|s| s.kind),
            Some(SnapKind::Endpoint)
        );
        ed.prefs.snap_kinds = points_off;
        let s = snap(&ed, v(99.8, 0.3)).expect("the underlay's side");
        assert_eq!((s.kind, s.at), (SnapKind::OnCurve, v(100.0, 0.3)));
        // By the origin, with nothing drawn there: the origin only while its kind is on.
        let mut ed = Editor::default();
        let s = snap(&ed, v(0.2, 0.1)).expect("the origin");
        assert_eq!((s.kind, s.at), (SnapKind::Origin, DVec2::ZERO));
        ed.prefs.snap_kinds = points_off;
        assert!(snap(&ed, v(0.2, 0.1)).is_none());
    }

    /// With grid snapping on, a snap along a curve (the sketch's or an underlay's) goes in
    /// grid steps; with it off, anywhere.
    #[test]
    fn a_snap_along_a_curve_keeps_to_the_grid() {
        let mut ed = Editor::default();
        ed.add_underlay(plan());
        ed.update_underlays();
        let a = ed.doc.add_point(v(-100.0, -20.0));
        let b = ed.doc.add_point(v(-10.0, -20.0));
        let line = ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
        let snap = |ed: &Editor, at: DVec2, grid| {
            let options = SnapOptions {
                tolerance: 1.0,
                grid,
                from: None,
            };
            ed.snap(at, options, |_| false)
                .map(|s| (s.kind, s.at, s.entity))
        };
        let want = |at, e| Some((SnapKind::OnCurve, at, e));
        let p = v(-63.0, -20.4);
        assert_eq!(snap(&ed, p, Some(10.0)), want(v(-60.0, -20.0), Some(line)));
        assert_eq!(snap(&ed, p, None), want(v(-63.0, -20.0), Some(line)));
        let p = v(100.2, 12.0);
        assert_eq!(snap(&ed, p, Some(10.0)), want(v(100.0, 10.0), None));
        assert_eq!(snap(&ed, p, None), want(v(100.0, 12.0), None));
    }

    #[test]
    fn lines_snap_onto_underlays_and_start_free() {
        let mut ed = Editor::default();
        let id = ed.add_underlay(plan());
        ed.update_underlays();
        let s = ed.snap(
            v(99.8, 0.3),
            SnapOptions {
                tolerance: 0.5,
                grid: None,
                from: None,
            },
            |_| false,
        );
        assert_eq!(
            s.map(|s| (s.kind, s.at, s.entity)),
            Some((SnapKind::Endpoint, v(100.0, 0.0), None))
        );
        // A line drawn from corner to corner lands exactly on them, as new points.
        let mut tool = ToolKind::Line.create();
        click(&mut ed, tool.as_mut(), v(0.2, 0.1));
        click(&mut ed, tool.as_mut(), v(99.9, 49.8));
        tool.handle(Input::Finish, &mut ed);
        let (_, line) = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
            .expect("a line");
        let EntityKind::Line { a, b } = line.kind else {
            panic!("not a line")
        };
        assert_eq!(ed.doc.point(a).unwrap(), v(0.0, 0.0));
        assert_eq!(ed.doc.point(b).unwrap(), v(100.0, 50.0));
        // Hidden or not snappable: no snap.
        ed.update_underlay(id, "Hide", |u| u.snap = false);
        ed.update_underlays();
        assert!(ed.underlay_snap(v(99.8, 0.3), 0.5).is_none());
        // Drawing items are culled to the view.
        let items = ed.underlay_items(
            Bounds::from_center_half_size(v(100.0, 25.0), v(1.0, 1.0)),
            true,
        );
        // The right-hand side, and the diagonal (whose bounds span the view); not the rest.
        assert_eq!(items.iter().map(|r| r.len()).sum::<usize>(), 2);
        // Wholly in view, as kept: the same items, in the same order, as a query gives.
        let whole = Bounds::from_center_half_size(v(50.0, 25.0), v(500.0, 500.0));
        let kept = ed.underlay_items(whole, true);
        let u = ed.doc.underlay(id).unwrap().clone();
        let queried: Vec<Shape> = {
            let c = ed.cached_entry(id).unwrap();
            c.index
                .query(whole)
                .chain(c.glyphs.query(whole))
                .copied()
                .collect()
        };
        let drawn: Vec<Shape> = kept
            .iter()
            .flat_map(|r| r.iter().map(|i| i.shape))
            .collect();
        assert_eq!(drawn, queried);
        assert!(!drawn.is_empty() && u.visible);
    }

    #[test]
    fn calibrate_and_move_with_the_tools() {
        let mut ed = Editor::default();
        let id = ed.add_underlay(plan());
        ed.update_underlays();
        // The bottom edge is really 5 m.
        let mut tool = ToolKind::Calibrate.create();
        click(&mut ed, tool.as_mut(), v(0.1, 0.1));
        click(&mut ed, tool.as_mut(), v(100.1, -0.1));
        assert_eq!(tool.fields(), ["Distance"]);
        tool.set_typed([Some(5000.0), None]);
        let p = ptr(&ed, v(100.0, 0.0));
        tool.commit_typed(&p, &mut ed);
        let u = ed.doc.underlay(id).unwrap();
        assert!((u.scale - 50.0).abs() < 1e-9, "{}", u.scale);
        assert_eq!(
            u.to_world(v(0.0, 0.0)),
            v(0.0, 0.0),
            "the first point stays"
        );
        assert!(ed.out.info.as_deref().is_some_and(|n| n.contains("1 : ")));
        // Move its corner onto (1000, 2000).
        ed.update_underlays();
        let mut tool = ToolKind::MoveUnderlay.create();
        click(&mut ed, tool.as_mut(), v(5000.2, 0.1));
        let mut p = ptr(&ed, v(1000.0, 2000.0));
        p.snap = None;
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        let u = ed.doc.underlay(id).unwrap();
        assert!(u.to_world(v(100.0, 0.0)).distance(v(1000.0, 2000.0)) < 1e-9);
        // Undo puts it back where it was calibrated.
        ed.undo();
        let u = ed.doc.underlay(id).unwrap();
        assert!(u.to_world(v(100.0, 0.0)).distance(v(5000.0, 0.0)) < 1e-9);
        // A locked underlay refuses.
        ed.update_underlay(id, "Lock", |u| u.locked = true);
        assert!(
            ed.calibrate_underlay(id, v(0.0, 0.0), v(1.0, 0.0), 2.0)
                .is_err()
        );
    }

    #[test]
    fn convert_to_connected_geometry() {
        let mut ed = Editor::default();
        let id = ed.add_underlay(plan());
        let n = ed.convert_underlay(id);
        assert_eq!(n, 5);
        assert!(ed.doc.underlay(id).is_none());
        let points = ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count();
        assert_eq!(points, 4, "corners are shared");
        assert_eq!(ed.selection.len(), 5);
        ed.undo();
        assert!(ed.doc.underlay(id).is_some() && ed.doc.is_empty());
    }

    #[test]
    fn imports_pdf_pages_and_dxf_files() {
        let mut d = drift_draft::page::Drawing::new(v(297.0, 210.0));
        d.push(
            "0",
            drift_draft::page::Pen::new(0.35),
            drift_draft::page::Prim::Line(v(10.0, 10.0), v(110.0, 10.0)),
        );
        let bytes = drift_io::pdf::write(&[d.clone(), d.clone()], "Plan");
        let mut ed = Editor::default();
        let report = ed
            .import_pdf_underlay("plan.pdf", &bytes, 2, 1.0, true)
            .unwrap();
        assert_eq!(report.page, Some((2, 2)));
        let u = ed.doc.underlay(report.id).unwrap();
        assert_eq!(u.name, "plan p2");
        // At paper size: the 100 mm line is 100 mm.
        let s = u.shapes();
        let Shape::Line { a, b } = s[0] else { panic!() };
        assert!((a.distance(b) - 100.0).abs() < 0.01);
        assert!(
            ed.import_pdf_underlay("plan.pdf", &bytes, 3, 1.0, true)
                .is_err()
        );

        let dxf = drift_io::dxf::write(&d, drift_io::dxf::DxfUnits::MM);
        let import = drift_io::dxf::read(&dxf, 1.0).unwrap();
        let report = ed.import_cad_underlay("plan.dxf", &import, 1.0).unwrap();
        assert_eq!(report.curves, 1);
        assert_eq!(ed.doc.underlays().count(), 2);
    }

    /// The letters' box: lower-left and upper-right corners.
    fn glyph_bounds(u: &Underlay) -> Bounds {
        u.glyph_shapes().iter().map(Shape::bounds).collect()
    }

    #[test]
    fn dxf_and_svg_underlays_show_their_text() {
        // A DXF with a 5 mm label at (20, 30), beside its line.
        let mut d = drift_draft::page::Drawing::new(v(297.0, 210.0));
        let pen = drift_draft::page::Pen::new(0.35);
        d.push(
            "0",
            pen,
            drift_draft::page::Prim::Line(v(10.0, 10.0), v(110.0, 10.0)),
        );
        d.text(
            "0",
            pen,
            v(20.0, 30.0),
            5.0,
            drift_draft::page::Align::Left,
            "KITCHEN",
        );
        let dxf = drift_io::dxf::write(&d, drift_io::dxf::DxfUnits::MM);
        let import = drift_io::dxf::read(&dxf, 1.0).unwrap();
        let mut ed = Editor::default();
        let report = ed.import_cad_underlay("plan.dxf", &import, 1.0).unwrap();
        // Its letters are drawn, not counted as curves to snap to.
        assert_eq!(report.curves, 1);
        let u = ed.doc.underlay(report.id).unwrap();
        let b = glyph_bounds(u);
        assert!(b.min.distance(v(20.0, 30.0)) < 1.0, "{b:?}");
        assert!((b.max.y - 35.0).abs() < 0.5 && b.max.x > 40.0, "{b:?}");
        // An SVG's text, in paper mm: 10 px type is 10 × 25.4/96 mm, its baseline 20 px up
        // from the bottom of a 100 px page.
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"
            viewBox="0 0 100 100"><path d="M10 50 L60 50" stroke="black"/>
            <text x="10" y="80" font-size="10">HALL</text></svg>"#;
        let art = drift_io::svg_import::read(svg, "plan.svg").unwrap();
        let report = ed.import_svg_underlay("plan.svg", &art, 1.0).unwrap();
        let u = ed.doc.underlay(report.id).unwrap();
        let b = glyph_bounds(u);
        let mm = drift_core::units::MM_PER_INCH / 96.0;
        assert!(b.min.distance(v(10.0, 20.0) * mm) < 0.5, "{b:?}");
        assert!(b.max.x > 30.0 * mm && b.max.y < 30.0 * mm, "{b:?}");
    }

    #[test]
    fn pictures_follow_their_import_and_outlast_converted_curves() {
        let picture = drift_core::UnderlayImage {
            width: 1,
            height: 1,
            rgba: std::sync::Arc::new(vec![10, 20, 30, 255]),
            at: v(0.0, 10.0),
            across: v(20.0, 0.0),
            down: v(0.0, -10.0),
            jpeg: None,
        };
        // As an import at 1:50 places them: paper mm, the paper's corner where it goes.
        let u = picture_underlay(
            "plan.pdf",
            std::slice::from_ref(&picture),
            50.0,
            v(100.0, 0.0),
        )
        .expect("pictures");
        assert_eq!((u.name.as_str(), u.opacity), ("plan pictures", 1.0));
        let mut ed = Editor::default();
        ed.doc.begin();
        let id = ed.doc.add_underlay(u);
        ed.commit("Import");
        let b = ed.doc.underlay(id).unwrap().bounds();
        assert!(b.min.distance(v(100.0, 0.0)) < 1e-9 && b.max.distance(v(1100.0, 500.0)) < 1e-9);
        // Calibrating the import (twice as big, about its corner) takes them along.
        ed.last_import = Some(Imported {
            underlays: vec![id],
            ..Default::default()
        });
        ed.calibrate_import(v(100.0, 0.0), v(1100.0, 0.0), 2000.0)
            .unwrap();
        let b = ed.doc.underlay(id).unwrap().bounds();
        assert!(b.min.distance(v(100.0, 0.0)) < 1e-9 && b.max.distance(v(2100.0, 1000.0)) < 1e-9);
        // Converting an underlay's curves leaves its pictures, as an underlay.
        let mut both = plan();
        both.images = std::sync::Arc::new(vec![picture]);
        let id = ed.add_underlay(both);
        assert_eq!(ed.convert_underlay(id), 5);
        let left = ed.doc.underlay(id).expect("the pictures stay");
        assert!(left.prims.is_empty() && left.images.len() == 1);
        assert!(picture_underlay("plan.pdf", &[], 1.0, DVec2::ZERO).is_none());
    }

    /// A PDF of `pages` pages, the `k`th (from 1) with a line `10 k` mm long, and `more` mm.
    fn pdf(pages: usize, more: f64) -> Vec<u8> {
        use drift_draft::page::{Drawing, Pen};
        let pages: Vec<Drawing> = (1..=pages)
            .map(|k| {
                let mut d = Drawing::new(DVec2::new(200.0, 100.0));
                let to = DVec2::new(10.0 + 10.0 * k as f64 + more, 20.0);
                d.line("Plan", Pen::new(0.25), DVec2::new(10.0, 20.0), to);
                d
            })
            .collect();
        drift_io::pdf::write(&pages, "Plan")
    }

    fn dxf(to: f64) -> Vec<u8> {
        format!(
            "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n{to}\n21\n0\n\
             0\nENDSEC\n0\nEOF\n"
        )
        .into_bytes()
    }

    /// Place, scale, turn and restyle underlay `id`, all of it other than an import leaves it.
    fn set_up(ed: &mut Editor, id: UnderlayId) -> Underlay {
        ed.update_underlay(id, "Set up", |u| {
            u.at = DVec2::new(1234.5, -67.0);
            u.scale *= 50.0;
            u.angle = 30.0;
            u.color = Some(drift_core::Rgb([200, 0, 0]));
            u.opacity = 0.3;
            u.snap = false;
            u.locked = true;
            u.order = 7;
            u.layer = Some(drift_core::LayerId::DEFAULT);
        });
        ed.doc.underlay(id).unwrap().clone()
    }

    fn length(u: &Underlay) -> f64 {
        u.shapes()
            .iter()
            .filter_map(|s| match s {
                Shape::Line { a, b } => Some(a.distance(*b)),
                _ => None,
            })
            .sum()
    }

    /// `now` with what is of the file as `was` has it: what is left must be the same.
    fn but_for_the_file(now: &Underlay, was: &Underlay) -> Underlay {
        Underlay {
            name: was.name.clone(),
            source: was.source.clone(),
            prims: was.prims.clone(),
            images: was.images.clone(),
            glyphs: was.glyphs.clone(),
            ..now.clone()
        }
    }

    #[test]
    fn a_pdf_underlay_takes_a_newer_file_where_it_is() {
        let mut ed = Editor::new(Document::new());
        let id = ed
            .import_pdf_underlay("plan-r1.pdf", &pdf(3, 0.0), 2, 1.0, true)
            .unwrap()
            .id;
        let was = set_up(&mut ed, id);
        assert!((length(&was) - 20.0 * 50.0).abs() < 0.1, "{}", length(&was));
        let steps = ed.history.recorded();
        let report = ed
            .replace_underlay(id, "plan-r2.pdf", &pdf(4, 5.0))
            .unwrap();
        assert_eq!(report.page, Some((2, 4)), "the same page");
        assert_eq!(ed.history.recorded(), steps + 1);
        let now = ed.doc.underlay(id).unwrap().clone();
        assert_eq!(but_for_the_file(&now, &was), was);
        assert!((length(&now) - 25.0 * 50.0).abs() < 0.1, "{}", length(&now));
        // (The line starts where it did on the drawing.)
        let start = |u: &Underlay| u.shapes()[0].bounds().center();
        assert!(start(&now).distance(start(&was)) < 2.5 * 50.0 + 0.1);
        assert_eq!(
            (now.name.as_str(), now.source.as_str()),
            ("plan-r2 p2", "plan-r2.pdf, page 2")
        );
        ed.undo();
        assert_eq!(ed.doc.underlay(id), Some(&was));
        // One with a name of its own keeps it.
        ed.update_underlay(id, "Name", |u| u.name = "Ground floor".into());
        ed.replace_underlay(id, "plan-r2.pdf", &pdf(2, 5.0))
            .unwrap();
        assert_eq!(ed.doc.underlay(id).unwrap().name, "Ground floor");
    }

    #[test]
    fn a_dxf_underlay_takes_a_newer_file_where_it_is() {
        let mut ed = Editor::new(Document::new());
        let read = drift_io::dxf::read(std::str::from_utf8(&dxf(100.0)).unwrap(), 1.0).unwrap();
        let id = ed.import_cad_underlay("site.dxf", &read, 1.0).unwrap().id;
        let was = set_up(&mut ed, id);
        ed.replace_underlay(id, "site-2.DXF", &dxf(140.0)).unwrap();
        let now = ed.doc.underlay(id).unwrap().clone();
        assert_eq!(but_for_the_file(&now, &was), was);
        assert!((length(&now) - 140.0 * 50.0).abs() < 1e-6);
        assert_eq!(
            (now.name.as_str(), now.source.as_str()),
            ("site-2", "site-2.DXF")
        );
        ed.undo();
        assert_eq!(ed.doc.underlay(id), Some(&was));
    }

    /// A page counts in points and an SVG in millimetres: drawn at 1 : 50, it stays so.
    #[test]
    fn a_page_of_another_kind_keeps_its_scale() {
        let mut ed = Editor::new(Document::new());
        let id = ed
            .import_pdf_underlay("plan.pdf", &pdf(1, 0.0), 1, 50.0, true)
            .unwrap()
            .id;
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm"
            viewBox="0 0 100 50"><line x1="10" y1="10" x2="30" y2="10" stroke="black"/></svg>"#;
        ed.replace_underlay(id, "plan.svg", svg).unwrap();
        let u = ed.doc.underlay(id).unwrap();
        assert!((u.scale - 50.0).abs() < 1e-9, "{}", u.scale);
        assert!((length(u) - 1000.0).abs() < 1e-3, "{}", length(u));
    }

    #[test]
    fn what_cannot_take_an_underlays_place_changes_nothing() {
        let mut ed = Editor::new(Document::new());
        let id = ed
            .import_pdf_underlay("plan.pdf", &pdf(3, 0.0), 3, 1.0, true)
            .unwrap()
            .id;
        set_up(&mut ed, id);
        let was = ed.doc.clone();
        let (revision, steps) = (ed.doc.revision(), ed.history.recorded());
        for (name, bytes, why) in [
            ("short.pdf", pdf(2, 0.0), "page 3"),
            ("broken.pdf", b"%PDF-1.4 and no more".to_vec(), ""),
            ("site.dxf", dxf(10.0), "full size"),
            ("site.dwg", b"AC1032".to_vec(), "full size"),
            (
                "empty.svg",
                b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
                "",
            ),
            ("photo.png", Vec::new(), ""),
        ] {
            let e = ed.replace_underlay(id, name, &bytes).unwrap_err();
            assert!(e.contains(why), "{name}: {e}");
            assert_eq!(ed.doc.revision(), revision, "{name}");
        }
        assert_eq!(ed.history.recorded(), steps);
        assert_eq!(ed.doc.underlay(id), was.underlay(id));
        // An import's pictures aren't a file's drawing to put another in the place of.
        let mut u = Underlay::new("plan pictures", "plan.svg", Vec::new());
        assert_eq!(replaceable_by_cad(&u), None);
        u.source = "house.ifc".into();
        u.prims = std::sync::Arc::new(vec![RefPrim::Line(DVec2::ZERO, DVec2::X)]);
        assert_eq!(replaceable_by_cad(&u), None);
        u.source = "house.dwg".into();
        assert_eq!(replaceable_by_cad(&u), Some(true));
        assert_eq!(
            replaceable_by_cad(ed.doc.underlay(id).unwrap()),
            Some(false)
        );
    }

    /// What is left once an underlay's curves are geometry isn't the file's drawing any more.
    #[test]
    fn what_convert_leaves_is_not_replaced() {
        let mut ed = Editor::new(Document::new());
        let id = ed
            .import_pdf_underlay("plan.pdf", &pdf(1, 0.0), 1, 1.0, true)
            .unwrap()
            .id;
        ed.update_underlay(id, "Text", |u| {
            let line = RefPrim::Polyline(vec![DVec2::ZERO, DVec2::X]);
            u.glyphs = std::sync::Arc::new(vec![line]);
        });
        let mut u = ed.doc.underlay(id).unwrap().clone();
        assert_eq!(replaceable_by_cad(&u), Some(false));
        ed.convert_underlay(id);
        assert_eq!(replaceable_by_cad(ed.doc.underlay(id).unwrap()), None);
        // A scan, with nothing but its picture, still is one.
        u.prims = Default::default();
        u.glyphs = Default::default();
        assert_eq!(replaceable_by_cad(&u), Some(false));
        // Converting it, or what is left again, makes nothing and changes nothing.
        let scan = ed.add_underlay(u);
        let (steps, was) = (ed.history.recorded(), ed.doc.clone());
        for id in [scan, id] {
            assert_eq!(ed.convert_underlay(id), 0);
            assert_eq!(ed.doc.underlay(id), was.underlay(id));
        }
        assert_eq!(ed.history.recorded(), steps);
    }

    #[test]
    fn a_unit_the_file_does_not_say_is_said() {
        let mut ed = Editor::new(Document::new());
        let read = drift_io::dxf::read(std::str::from_utf8(&dxf(100.0)).unwrap(), 1.0).unwrap();
        assert!(!read.says_unit);
        let id = ed.import_cad_underlay("site.dxf", &read, 1.0).unwrap().id;
        let report = ed.replace_underlay(id, "site.dxf", &dxf(100.0)).unwrap();
        assert_eq!(report.assumed, ["it doesn't say its unit: read in mm"]);
        let says = String::from_utf8(dxf(100.0)).unwrap().replacen(
            "0\nSECTION\n2\nENTITIES",
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES",
            1,
        );
        let report = ed
            .replace_underlay(id, "site.dxf", says.as_bytes())
            .unwrap();
        assert!(report.assumed.is_empty(), "{:?}", report.assumed);
    }

    /// A 2 × 2 PNG: red, green; blue, half-clear grey.
    const FOUR: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 90, 90, 90, 128,
    ];
    const TINY_JPEG: &[u8] = include_bytes!("../../drift-io/tests/fixtures/tiny.jpg");

    fn reopened(ed: &Editor) -> Document {
        let text = drift_io::save(&ed.doc, &drift_io::Metadata::default());
        drift_io::load(&text).unwrap().0
    }

    /// #755: a PNG placed at its true size, moved, scaled, turned and cropped, each one undo
    /// step, and the same after saving and opening.
    #[test]
    fn a_png_is_placed_transformed_cropped_and_round_trips() {
        let mut ed = Editor::new(Document::new());
        // 25.4 dots an inch: a millimetre a pixel.
        let file = drift_io::picture::png_file(2, 2, &FOUR, Some(25.4));
        let picture = drift_io::picture::read_picture(&file).unwrap();
        let width = picture.true_width().unwrap();
        assert!((width - 2.0).abs() < 1e-9);
        let id = ed
            .place_picture("chair.png", picture, v(10.0, 20.0), width)
            .unwrap();
        let u = ed.doc.underlay(id).unwrap().clone();
        assert_eq!((u.name.as_str(), u.source.as_str()), ("chair", "chair.png"));
        assert_eq!(u.layer, Some(ed.doc.current_layer()));
        assert_eq!((u.opacity, u.snap), (1.0, false));
        assert_eq!(ed.selected_underlay, Some(id));
        let b = u.bounds();
        assert!(b.min.distance(v(10.0, 20.0)) < 1e-9 && b.max.distance(v(12.0, 22.0)) < 1e-9);
        // It draws: one picture, its top-left pixel's corner at the top left.
        let drawn = ed.underlay_pictures();
        assert_eq!(drawn.len(), 1);
        assert!(drawn[0].1.corners[0].distance(v(10.0, 22.0)) < 1e-9);
        assert!(drawn[0].1.region.is_none());

        // Moved, scaled to ten times and turned a quarter about its corner.
        ed.move_underlay(id, v(10.0, 20.0), v(100.0, 50.0)).unwrap();
        ed.update_underlay(id, "Scale picture", |u| u.scale = 10.0);
        ed.update_underlay(id, "Turn picture", |u| u.angle = 90.0);
        let u = ed.doc.underlay(id).unwrap().clone();
        let b = u.bounds();
        assert!(b.min.distance(v(80.0, 50.0)) < 1e-9, "{b:?}");
        assert!(b.max.distance(v(100.0, 70.0)) < 1e-9, "{b:?}");

        // Cropped to its lower-left pixel (as it lay before turning): half each way.
        let (a, c) = (u.to_world(v(0.0, 0.0)), u.to_world(v(1.0, 1.0)));
        ed.crop_underlay(id, Some((a, c))).unwrap();
        let u = ed.doc.underlay(id).unwrap().clone();
        assert_eq!(u.crop, Some([v(0.0, 0.0), v(1.0, 1.0)]));
        let b = u.bounds();
        assert!(b.min.distance(v(90.0, 50.0)) < 1e-9, "{b:?}");
        assert!(b.max.distance(v(100.0, 60.0)) < 1e-9, "{b:?}");
        let drawn = ed.underlay_pictures();
        let region = drawn[0].1.region.as_ref().unwrap();
        assert_eq!(region.len(), 4);
        // (The whole picture is still what the pixels map onto.)
        assert!(drawn[0].1.corners[0].distance(u.to_world(v(0.0, 2.0))) < 1e-9);
        // A crop that misses the picture is refused, and changes nothing.
        let off = ed.crop_underlay(id, Some((v(500.0, 500.0), v(600.0, 600.0))));
        assert!(off.is_err());
        assert_eq!(ed.doc.underlay(id), Some(&u));

        // Saved and opened: the same picture, pixel for pixel, where it was.
        let doc = reopened(&ed);
        let back = doc.underlay(id).unwrap();
        assert_eq!(back, &u);
        assert_eq!(*back.images[0].rgba, FOUR);

        // Each change was one undo step: crop, turn, scale, move, place.
        assert!(ed.undo());
        assert_eq!(ed.doc.underlay(id).unwrap().crop, None);
        ed.crop_underlay(id, Some((a, c))).unwrap();
        ed.crop_underlay(id, None).unwrap();
        assert_eq!(ed.doc.underlay(id).unwrap().crop, None);
        for _ in 0..5 {
            assert!(ed.undo());
        }
        assert!(ed.undo());
        assert!(ed.doc.underlay(id).is_none());
    }

    /// #755: a JPEG is placed by a width, and saved as the file it came as.
    #[test]
    fn a_jpeg_is_placed_and_kept_as_its_file() {
        let mut ed = Editor::new(Document::new());
        let picture = drift_io::picture::read_picture(TINY_JPEG).unwrap();
        let pixels = picture.rgba.clone();
        let id = ed
            .place_picture("photo.JPG", picture, v(0.0, 0.0), 500.0)
            .unwrap();
        let u = ed.doc.underlay(id).unwrap().clone();
        assert_eq!(u.name, "photo");
        // 2 × 1 pixels, 500 wide: 250 high.
        let b = u.bounds();
        assert!(b.max.distance(v(500.0, 250.0)) < 1e-9, "{b:?}");
        ed.update_underlay(id, "Turn picture", |u| u.angle = 30.0);
        ed.crop_underlay(
            id,
            Some((
                v(0.0, 0.0),
                ed.doc.underlay(id).unwrap().to_world(v(250.0, 250.0)),
            )),
        )
        .unwrap();
        let u = ed.doc.underlay(id).unwrap().clone();
        let text = drift_io::save(&ed.doc, &drift_io::Metadata::default());
        // The file itself is in the drawing, not a PNG of its pixels.
        assert!(
            text.contains("\"jpegs\"") && !text.contains("\"png\""),
            "{text}"
        );
        let doc = drift_io::load(&text).unwrap().0;
        let back = doc.underlay(id).unwrap();
        assert_eq!(back, &u);
        assert_eq!(*back.images[0].rgba, pixels);
        assert_eq!(
            back.images[0].jpeg.as_deref().map(Vec::as_slice),
            Some(TINY_JPEG)
        );
        // Saved again, it is the same text.
        assert_eq!(drift_io::save(&doc, &drift_io::Metadata::default()), text);
    }

    /// A placed picture goes over its layer's fills and earlier pictures.
    #[test]
    fn a_placed_picture_goes_on_top_of_its_layers_pictures() {
        let mut ed = Editor::new(Document::new());
        let file = drift_io::picture::png_file(2, 2, &FOUR, None);
        let read = || drift_io::picture::read_picture(&file).unwrap();
        let a = ed
            .place_picture("a.png", read(), v(0.0, 0.0), 10.0)
            .unwrap();
        let b = ed
            .place_picture("b.png", read(), v(5.0, 0.0), 10.0)
            .unwrap();
        let order = |id| ed.doc.underlay(id).unwrap().order;
        assert!(order(b) > order(a));
        assert!(ed.place_picture("c.png", read(), v(0.0, 0.0), 0.0).is_err());
        assert!(
            ed.place_picture("c.png", read(), v(0.0, 0.0), f64::NAN)
                .is_err()
        );
    }

    /// Two pictures 10 square, the second over the first from (5, 0).
    fn two_pictures() -> (Editor, UnderlayId, UnderlayId) {
        let mut ed = Editor::new(Document::new());
        let file = drift_io::picture::png_file(2, 2, &FOUR, None);
        let read = || drift_io::picture::read_picture(&file).unwrap();
        let a = ed
            .place_picture("a.png", read(), v(0.0, 0.0), 10.0)
            .unwrap();
        let b = ed
            .place_picture("b.png", read(), v(5.0, 0.0), 10.0)
            .unwrap();
        ed.selected_underlay = None;
        (ed, a, b)
    }

    /// #755: a click on a picture picks the topmost one there; a click on nothing lets it
    /// go; a locked one, one on a locked layer or one cropped away there isn't picked.
    #[test]
    fn a_click_picks_the_picture_on_top() {
        let (mut ed, a, b) = two_pictures();
        let mut tool = ToolKind::Select.create();
        click(&mut ed, tool.as_mut(), v(2.0, 5.0));
        assert_eq!(ed.selected_underlay, Some(a));
        assert_eq!(ed.picked_picture_outline().len(), 4);
        click(&mut ed, tool.as_mut(), v(7.0, 5.0));
        assert_eq!(
            ed.selected_underlay,
            Some(b),
            "the one on top where they overlap"
        );
        click(&mut ed, tool.as_mut(), v(50.0, 50.0));
        assert_eq!(ed.selected_underlay, None);
        assert!(ed.picked_picture_outline().is_empty());
        // Cropped to its right half, the top one isn't there at x = 7.
        ed.crop_underlay(b, Some((v(10.0, 0.0), v(15.0, 10.0))))
            .unwrap();
        click(&mut ed, tool.as_mut(), v(7.0, 5.0));
        assert_eq!(ed.selected_underlay, Some(a));
        // Pinned, a picture is still picked by a click (to unpin it); on a locked layer it
        // is passed over.
        ed.pin_picture(a, true);
        click(&mut ed, tool.as_mut(), v(2.0, 5.0));
        assert_eq!(ed.selected_underlay, Some(a));
        assert!(ed.picture_pinned(a));
        ed.pin_picture(a, false);
        let layer = ed.doc.current_layer();
        let mut locked = ed.doc.layer(layer).unwrap().clone();
        locked.locked = true;
        ed.doc.begin();
        ed.doc.set_layer(layer, locked.clone());
        ed.commit("lock layer");
        ed.selected_underlay = None;
        click(&mut ed, tool.as_mut(), v(2.0, 5.0));
        assert_eq!(ed.selected_underlay, None);
        locked.locked = false;
        ed.doc.begin();
        ed.doc.set_layer(layer, locked);
        ed.commit("unlock layer");
        // A curve picked afterwards lets the picture go, and a curve over a picture is
        // what a click there takes.
        ed.doc.begin();
        let (p, q) = (ed.doc.add_point(v(0.0, 5.0)), ed.doc.add_point(v(4.0, 5.0)));
        let line = ed.doc.add_line(p, q).unwrap();
        ed.commit("line");
        click(&mut ed, tool.as_mut(), v(2.0, 8.0));
        assert_eq!(ed.selected_underlay, Some(a));
        // (Off the line's middle, which is a pick of its own.)
        click(&mut ed, tool.as_mut(), v(1.0, 5.0));
        assert_eq!(ed.selected_underlay, None);
        assert!(ed.selection.contains(&line));
    }

    /// #755: a picked picture is dragged by its body, moved with G, turned with R and
    /// scaled with S about its middle, each one undo step; Esc puts it back.
    #[test]
    fn a_picked_picture_is_dragged_moved_turned_and_scaled() {
        use crate::tools::ToolKey;
        let (mut ed, a, _) = two_pictures();
        let mut tool = ToolKind::Select.create();
        let at = |ed: &Editor| ed.doc.underlay(a).unwrap().clone();
        let drag = |ed: &mut Editor, tool: &mut dyn Tool, from: DVec2, to: DVec2| {
            tool.handle(Input::DragStart(ptr(ed, from), Modifiers::default()), ed);
            tool.handle(Input::Drag(ptr(ed, to)), ed);
            tool.handle(Input::DragEnd(ptr(ed, to), Modifiers::default()), ed);
        };
        // Pinned, a drag over it is a selection box: it stays, picked or not.
        ed.pin_picture(a, true);
        for picked in [false, true] {
            ed.selected_underlay = picked.then_some(a);
            drag(&mut ed, tool.as_mut(), v(2.0, 5.0), v(3.0, 6.0));
            assert_eq!(at(&ed).at, v(0.0, 0.0));
        }
        // Unpinned, a drag from its body picks it and moves it, as a drag moves a curve.
        ed.pin_picture(a, false);
        ed.selected_underlay = None;
        drag(&mut ed, tool.as_mut(), v(2.0, 5.0), v(-18.0, 15.0));
        assert_eq!(ed.selected_underlay, Some(a));
        assert!(at(&ed).at.distance(v(-20.0, 10.0)) < 1e-9);
        assert!(ed.undo());
        assert_eq!(at(&ed).at, v(0.0, 0.0));
        ed.selected_underlay = Some(a);

        // G: it follows the pointer until a click.
        assert!(tool.key(ToolKey::G, Some(&ptr(&ed, v(1.0, 1.0))), &mut ed));
        assert!(tool.is_modal());
        tool.handle(Input::Hover(ptr(&ed, v(-29.0, 1.0))), &mut ed);
        assert!(at(&ed).at.distance(v(-30.0, 0.0)) < 1e-9);
        click(&mut ed, tool.as_mut(), v(-29.0, 1.0));
        assert!(!tool.is_modal());
        assert!(at(&ed).at.distance(v(-30.0, 0.0)) < 1e-9);
        assert_eq!(ed.selected_underlay, Some(a), "still picked");

        // R: about its middle, (-25, 5), by the angle the pointer goes round it.
        assert!(tool.key(ToolKey::R, Some(&ptr(&ed, v(-15.0, 5.0))), &mut ed));
        tool.handle(Input::Hover(ptr(&ed, v(-25.0, 15.0))), &mut ed);
        let u = at(&ed);
        assert!((u.angle - 90.0).abs() < 1e-9, "{}", u.angle);
        assert!(u.bounds().center().distance(v(-25.0, 5.0)) < 1e-9);
        // Esc puts it back.
        assert!(tool.cancel(&mut ed));
        assert_eq!(at(&ed).angle, 0.0);
        // A typed angle, kept with Enter.
        assert!(tool.key(ToolKey::R, Some(&ptr(&ed, v(-15.0, 5.0))), &mut ed));
        assert_eq!(tool.fields(), ["Angle"]);
        tool.set_typed([Some(30.0), None]);
        tool.commit_typed(&ptr(&ed, v(-15.0, 6.0)), &mut ed);
        let u = at(&ed);
        assert!((u.angle - 30.0).abs() < 1e-9);
        assert!(u.bounds().center().distance(v(-25.0, 5.0)) < 1e-9);
        assert!(ed.undo());
        assert_eq!(at(&ed).angle, 0.0);

        // S: twice as far from its middle is twice the size, the middle staying.
        assert!(tool.key(ToolKey::Scale, Some(&ptr(&ed, v(-20.0, 5.0))), &mut ed));
        assert_eq!(tool.fields(), ["Factor"]);
        tool.handle(Input::Hover(ptr(&ed, v(-15.0, 5.0))), &mut ed);
        click(&mut ed, tool.as_mut(), v(-15.0, 5.0));
        let b = at(&ed).bounds();
        assert!(b.min.distance(v(-35.0, -5.0)) < 1e-9, "{b:?}");
        assert!(b.max.distance(v(-15.0, 15.0)) < 1e-9, "{b:?}");
        assert!(ed.undo());
        let b = at(&ed).bounds();
        assert!(b.max.distance(v(-20.0, 10.0)) < 1e-9, "{b:?}");

        // Pinned, it says so and stays.
        ed.pin_picture(a, true);
        ed.selected_underlay = Some(a);
        assert!(tool.key(ToolKey::G, Some(&ptr(&ed, v(-25.0, 5.0))), &mut ed));
        assert!(!tool.is_modal());
        assert!(ed.out.notice.take().is_some());
    }
}
