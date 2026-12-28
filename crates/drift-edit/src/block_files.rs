//! Blocks as files (#775): a block saved to a drawing of its own, the blocks a file holds,
//! and a file's block put in a drawing.
//!
//! A block's file is an ordinary drawing: the block and one copy of it, with its base point
//! at the origin. So it opens, is edited and is saved like any other, and keeps everything
//! the block does (relations, dimensions, variables, types and limits). Any other drawing
//! can be a block too: all it shows, as one block, with its base point at the origin.

use std::collections::{BTreeSet, HashMap};

use drift_core::blocks::AS_DRAWN;
use drift_core::{
    Appearance, Block, BlockId, BlockItem, DVec2, Document, EntityId, Fill, FillKind, Instance,
    LayerId, Shape, Units, params,
};
use drift_draft::pattern::Pattern;
use drift_io::dxf::DxfImport;
use drift_io::model::{self, Mesh, Side};

use crate::editor::Editor;
use crate::library::{self, Category};

/// Numbers this close (mm, or radians) are the same in a block written to a file and read
/// back: a file writes angles as degrees.
const SAME: f64 = 1e-6;

/// A block read from a file, to put in a drawing.
#[derive(Clone, Debug)]
pub struct FileBlock {
    pub block: Block,
    /// The set a copy shows first: the one its copy in the file shows, or its first type.
    pub set: u32,
    /// The hatch patterns its fills use that aren't Drift's own.
    patterns: Vec<Pattern>,
    /// Its curves' ids are those Drift has kept for them, not only their places in the file.
    lasting_ids: bool,
}

/// What a file holds, as blocks.
#[derive(Clone, Debug)]
pub struct BlockFile {
    /// The blocks to choose from. The first is what the file is as one block: its only
    /// block, or the whole drawing.
    pub blocks: Vec<FileBlock>,
    /// The first of `blocks` is the whole drawing, made a block now.
    pub whole: bool,
    /// What a block made from the whole drawing leaves out, in words ("2 texts").
    pub left_out: Vec<String>,
    /// The files the drawing's own blocks follow: a drawing that follows this one in turn
    /// can't be followed by it.
    pub links: Vec<drift_core::BlockLink>,
    /// What else to know of how it was read, in words (a 3D model's size, and the unit it
    /// was taken to be in).
    pub notes: Vec<String>,
}

/// The fills of a block, as drawn and in each of its sets.
fn all_fills(block: &mut Block) -> impl Iterator<Item = &mut Fill> {
    block
        .fills
        .iter_mut()
        .chain(block.sets.values_mut().flat_map(|s| s.fills.iter_mut()))
}

/// Those of a drawing's imported patterns (`pat`, as text) that `block`'s fills use.
fn patterns_used(block: &Block, pat: &str) -> Vec<Pattern> {
    if pat.is_empty() {
        return Vec::new();
    }
    let used: BTreeSet<String> = all_fills(&mut block.clone())
        .filter_map(|f| match &f.kind {
            FillKind::Hatch(h) => Some(h.pattern.to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    let mut patterns = drift_draft::parse_pat(pat).unwrap_or_default();
    patterns.retain(|p| used.contains(&p.name.to_ascii_lowercase()));
    patterns
}

/// `block` without the values copies gave it of their own, but for `set` (which a copy going
/// with it shows).
fn without_own_values(block: &Block, set: u32) -> Block {
    let mut block = block.clone();
    // (A file of its own follows no other.)
    block.link = None;
    block.clear_layers();
    block.sets.retain(|id, s| s.is_type() || *id == set);
    block
}

/// The drawing a block's file holds: `block`, and a copy of it showing `set` with its base
/// point at the origin.
fn drawing_of(block: &Block, set: u32, units: Units, patterns: &[Pattern]) -> Document {
    let mut doc = Document::new();
    doc.set_units(units);
    if !patterns.is_empty() {
        doc.set_custom_patterns(drift_draft::to_pat(patterns));
    }
    let id = doc.add_block(without_own_values(block, set));
    let copy = Instance {
        set: if block.sets.contains_key(&set) {
            set
        } else {
            AS_DRAWN
        },
        ..Instance::new(id, DVec2::ZERO)
    };
    if let Ok(made) = doc.add_instance(copy) {
        let _ = doc.set_instance(made, copy);
    }
    doc
}

/// The drawing to save `block` of `doc` to a file as, its copy there showing `set`.
pub fn block_drawing(doc: &Document, block: BlockId, set: u32) -> Option<Document> {
    let b = doc.block(block)?;
    let patterns = patterns_used(b, doc.custom_patterns());
    let mut file = drawing_of(b, set, doc.units(), &patterns);
    file.set_rules(doc.rules());
    // (Annotation sizes and line types at the scale they were drawn for.)
    file.set_draft_style(doc.draft_style());
    Some(file)
}

/// `name` as a file's name (without its extension): what file systems refuse is written
/// another way (36" as 36in).
pub fn file_name(name: &str) -> String {
    const MOST: usize = 120;
    let mut out = String::new();
    for c in name.trim().chars().take(MOST) {
        match c {
            '"' => out.push_str("in"),
            '<' | '>' | ':' | '/' | '\\' | '|' | '?' | '*' => out.push('_'),
            c if c.is_control() => out.push('_'),
            c => out.push(c),
        }
    }
    let out = out.trim_end_matches(['.', ' ']).to_owned();
    // (Names Windows keeps for devices, with or without an extension.)
    let stem = out.split('.').next().unwrap_or_default().to_uppercase();
    let numbered = |of: &str| {
        stem.strip_prefix(of)
            .is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()))
    };
    if out.is_empty() {
        "Block".into()
    } else if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || numbered("COM")
        || numbered("LPT")
    {
        format!("_{out}")
    } else {
        out
    }
}

/// Whether the drawing is nothing but one block, shown as it is with its base point at the
/// origin: a block's own file. The set its copy shows.
fn only_a_block(doc: &Document) -> Option<(BlockId, u32)> {
    let mut blocks = doc.blocks();
    let (id, _) = blocks.next()?;
    let mut copies = doc.instances();
    let (_, copy) = copies.next()?;
    let alone = blocks.next().is_none()
        && copies.next().is_none()
        && copy.at.length() <= SAME
        && copy.angle == 0.0
        && copy.scale == 1.0
        && !copy.mirror
        && doc.iter().next().is_none()
        && doc.texts().next().is_none()
        && doc.annotations().next().is_none()
        && doc.underlays().next().is_none();
    alone.then_some((id, copy.set))
}

fn count(n: usize, one: &str) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {one}s")),
    }
}

/// What a drawing shows as one block named `name`, with its base point at the origin, and
/// what that leaves out. Copies, walls and offsets go in as the curves they draw.
fn whole_drawing(doc: &Document, name: &str) -> Result<(FileBlock, Vec<String>), String> {
    let mut doc = doc.clone();
    let layers: Vec<(LayerId, drift_core::Layer)> =
        doc.layers().map(|(id, l)| (id, l.clone())).collect();
    // (A locked layer is seen, so it goes in; a hidden one doesn't.)
    for (id, l) in &layers {
        if l.locked {
            let layer = drift_core::Layer {
                locked: false,
                ..l.clone()
            };
            doc.set_layer(*id, layer);
        }
    }
    let hidden: BTreeSet<LayerId> = layers
        .iter()
        .filter(|(_, l)| !l.visible)
        .map(|(id, _)| *id)
        .collect();
    let on_hidden = doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point() && hidden.contains(&e.layer))
        .count()
        + doc
            .instances()
            .filter(|(_, i)| hidden.contains(&i.layer))
            .count();
    let texts_hidden = doc
        .texts()
        .filter(|(_, t)| hidden.contains(&t.layer))
        .count();
    let left_out: Vec<String> = [
        count(doc.annotations().count(), "note"),
        count(doc.underlays().count(), "underlay"),
        count(on_hidden + texts_hidden, "object").map(|n| format!("{n} on hidden layers")),
    ]
    .into_iter()
    .flatten()
    .collect();

    let mut ed = Editor::new(doc);
    let walls: Vec<_> = ed
        .doc
        .walls()
        .filter(|(_, w)| !hidden.contains(&w.layer))
        .map(|(id, _)| id)
        .collect();
    if !walls.is_empty() {
        ed.explode_walls(&walls);
    }
    let offsets: Vec<_> = ed.doc.offsets().map(|(id, _)| id).collect();
    if !offsets.is_empty() {
        ed.detach_offsets(&offsets);
    }
    let arrays: Vec<_> = ed.doc.arrays().map(|(id, _)| id).collect();
    if !arrays.is_empty() {
        ed.detach_arrays(&arrays);
    }
    ed.select_all();
    if !ed.selected_instances.is_empty() {
        ed.selection.clear();
        ed.explode_selected();
    }
    // Its texts go in as the block's own, those of its copies with them (exploded, a
    // copy's text is the drawing's). Each keeps the colour its layer gave it: a copy is on
    // one layer.
    let text_layers: Vec<LayerId> = ed
        .doc
        .texts()
        .filter(|(_, t)| !hidden.contains(&t.layer))
        .map(|(_, t)| t.layer)
        .collect();
    let texts: Vec<drift_core::SketchText> = ed
        .doc
        .texts()
        .filter(|(_, t)| !hidden.contains(&t.layer))
        .map(|(_, t)| {
            let color = t
                .appearance
                .color
                .or_else(|| ed.doc.layer(t.layer).and_then(|l| l.color));
            let mut t = t.clone();
            t.appearance.color = color;
            t.layer = LayerId::DEFAULT;
            t
        })
        .collect();
    ed.select_all();
    ed.settle_areas();
    // Which layer each curve and fill is on, by where it is: the block is made at the
    // drawing's origin, so each is in the block where it is in the drawing.
    let mut curve_layers: HashMap<Place, LayerId> = HashMap::new();
    for id in &ed.selection {
        if let (Some(e), Some(shape)) = (ed.doc.get(*id), ed.doc.shape(*id)) {
            curve_layers.entry(place_of(&shape)).or_insert(e.layer);
        }
    }
    let fill_layers: Vec<(DVec2, LayerId)> =
        ed.doc.fills().map(|(_, f)| (f.seed, f.layer)).collect();
    let names: Vec<(LayerId, String)> = ed
        .doc
        .layers()
        .map(|(id, l)| (id, l.name.clone()))
        .collect();
    keep_looks(&mut ed);
    // (Under a name no block of the file has: the file may be named as a block in it.)
    let mut unique = String::from("Block");
    while ed.doc.block_named(&unique).is_some() {
        unique.push('\'');
    }
    let mut block = match ed.make_block_at(&unique, Some(DVec2::ZERO)) {
        Ok(_) => {
            let id = ed.doc.block_named(&unique).ok_or("no block was made")?;
            ed.doc.block(id).cloned().ok_or("no block was made")?
        }
        // (A drawing of text alone is a block of text alone.)
        Err(_) if !texts.is_empty() => Block::default(),
        Err(_) => return Err("it shows nothing a block can be made of".to_owned()),
    };
    block.name = name.to_owned();
    block.texts = texts;
    // A block of more than one layer says which each thing was on, so that they can be
    // shown and hidden layer by layer where it is linked (as its plain shape).
    {
        let of_items: Option<Vec<LayerId>> = block
            .items
            .iter()
            .map(|i| curve_layers.get(&place_of(&i.shape)).copied())
            .collect();
        let of_fills: Option<Vec<LayerId>> = block
            .fills
            .iter()
            .map(|f| {
                let at = fill_layers
                    .iter()
                    .find(|(seed, _)| seed.distance(f.seed) <= SAME);
                at.map(|(_, layer)| *layer)
            })
            .collect();
        if let (Some(of_items), Some(of_fills)) = (of_items, of_fills) {
            let used: BTreeSet<LayerId> = of_items
                .iter()
                .chain(&of_fills)
                .chain(&text_layers)
                .copied()
                .collect();
            let listed: Vec<&(LayerId, String)> =
                names.iter().filter(|(id, _)| used.contains(id)).collect();
            let place = |layer: &LayerId| {
                let at = listed.iter().position(|(id, _)| id == layer);
                at.and_then(|k| u16::try_from(k).ok())
            };
            let all = |of: &[LayerId]| of.iter().map(place).collect::<Option<Vec<u16>>>();
            if listed.len() > 1
                && let (Some(items), Some(fills), Some(texts)) =
                    (all(&of_items), all(&of_fills), all(&text_layers))
            {
                block.layers = listed
                    .iter()
                    .map(|(_, name)| drift_core::BlockLayer {
                        name: name.clone(),
                        shown: true,
                    })
                    .collect();
                block.item_layers = items;
                block.fill_layers = fills;
                block.text_layers = texts;
            }
        }
    }
    let patterns = patterns_used(&block, ed.doc.custom_patterns());
    let made = FileBlock {
        block,
        set: AS_DRAWN,
        patterns,
        lasting_ids: false,
    };
    Ok((made, left_out))
}

/// Where a curve is, to a thousandth of a millimetre, and what kind it is: what tells a
/// block's curve from the others of the drawing it was made of.
type Place = (std::mem::Discriminant<Shape>, [i64; 4]);

fn place_of(shape: &Shape) -> Place {
    let b = shape.bounds();
    let at = |x: f64| (x * 1000.0).round() as i64;
    (
        std::mem::discriminant(shape),
        [at(b.min.x), at(b.min.y), at(b.max.x), at(b.max.y)],
    )
}

/// Curves and fills of several layers keep how their layers draw them: a block's copy is on
/// one layer. (All on one layer, they follow the copy's, as with Make block.)
fn keep_looks(ed: &mut Editor) {
    let curves: Vec<EntityId> = ed
        .selection
        .iter()
        .copied()
        .filter(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
        .collect();
    let on: BTreeSet<LayerId> = curves
        .iter()
        .filter_map(|id| ed.doc.get(*id).map(|e| e.layer))
        .chain(ed.doc.fills().map(|(_, f)| f.layer))
        .collect();
    if on.len() < 2 {
        return;
    }
    ed.doc.begin();
    for id in curves {
        let Some(e) = ed.doc.get(id) else { continue };
        let (own, layer) = (e.appearance, e.layer);
        let Some(l) = ed.doc.layer(layer) else {
            continue;
        };
        let look = Appearance {
            color: own.color.or(l.color),
            weight: own.weight.or(Some(l.weight)),
            line_type: own.line_type.or(Some(l.line_type)),
        };
        let _ = ed.doc.set_appearance(id, look);
    }
    let fills: Vec<_> = ed
        .doc
        .fills()
        .filter(|(_, f)| f.color.is_none())
        .map(|(id, f)| (id, f.clone()))
        .collect();
    for (id, mut f) in fills {
        f.color = ed.doc.layer(f.layer).and_then(|l| l.fill_color.or(l.color));
        ed.doc.set_fill(id, f);
    }
    ed.commit("Keep looks");
}

/// The views of a 3D model that come in as blocks, and what each is called after the
/// model's name ("Chair (plan)").
const MODEL_VIEWS: [(Side, &str); 3] = [
    (Side::Top, "plan"),
    (Side::Front, "front"),
    (Side::Right, "side"),
];

/// Millimetres to a unit of a 3D model's file whose longest side is `longest` of them, and
/// the unit's name where it isn't millimetres: millimetres, unless the model would then be
/// under 3 mm long (under half an inch in an `imperial` drawing), which nothing placed in a
/// drawing is. Then metres, as Blender and SketchUp write them, or inches in an imperial
/// drawing, whichever gives a size between 3 mm and 100 m; the other if only that does.
/// (The same rule the model views dialog asks by; here nothing is asked, so the notes say.)
pub fn model_unit(longest: f64, imperial: bool) -> (f64, Option<&'static str>) {
    const INCH: f64 = 25.4;
    const METRE: f64 = 1000.0;
    let small = if imperial { INCH / 2.0 } else { 3.0 };
    if !(longest > 0.0 && longest < small) {
        return (1.0, None);
    }
    let likely = |mm: f64| (3.0..=100.0 * METRE).contains(&(longest * mm));
    let tries = if imperial {
        [(INCH, "inches"), (METRE, "metres")]
    } else {
        [(METRE, "metres"), (INCH, "inches")]
    };
    match tries.into_iter().find(|(mm, _)| likely(*mm)) {
        Some((mm, name)) => (mm, Some(name)),
        None => (1.0, None),
    }
}

impl BlockFile {
    /// The blocks of a drawing read from a file called `name` (without its extension).
    pub fn of_drawing(doc: &Document, name: &str) -> Result<BlockFile, String> {
        let links: Vec<drift_core::BlockLink> =
            doc.blocks().filter_map(|(_, b)| b.link.clone()).collect();
        let of = |id: BlockId, set: u32| {
            let b = doc.block(id)?;
            Some(FileBlock {
                block: without_own_values(b, set),
                set,
                patterns: patterns_used(b, doc.custom_patterns()),
                lasting_ids: true,
            })
        };
        if let Some((id, set)) = only_a_block(doc) {
            return Ok(BlockFile {
                blocks: of(id, set).into_iter().collect(),
                whole: false,
                left_out: Vec::new(),
                links,
                notes: Vec::new(),
            });
        }
        let held = doc.blocks().filter_map(|(id, b)| {
            let first = b.types().first().map_or(AS_DRAWN, |t| t.0);
            of(id, first)
        });
        match whole_drawing(doc, name) {
            Ok((whole, left_out)) => Ok(BlockFile {
                blocks: std::iter::once(whole).chain(held).collect(),
                whole: true,
                left_out,
                links,
                notes: Vec::new(),
            }),
            Err(e) => {
                let blocks: Vec<FileBlock> = held.collect();
                if blocks.is_empty() {
                    return Err(e);
                }
                Ok(BlockFile {
                    blocks,
                    whole: false,
                    left_out: Vec::new(),
                    links,
                    notes: Vec::new(),
                })
            }
        }
    }

    /// The blocks of a DWG or DXF drawing, as importing it brings them in.
    pub fn of_cad(import: &DxfImport, units: Units, name: &str) -> Result<BlockFile, String> {
        let (ed, skipped) = Self::cad_drawing(import, units)?;
        Self::of_cad_drawing(&ed.doc, &skipped, name)
    }

    /// A DWG or DXF drawing brought into a drawing of its own, in an editor, with what
    /// the import left out: for whoever changes it (mends it, say) before
    /// [`of_cad_drawing`](Self::of_cad_drawing) makes its blocks.
    pub fn cad_drawing(import: &DxfImport, units: Units) -> Result<(Editor, Vec<String>), String> {
        let mut doc = Document::new();
        doc.set_units(units);
        let mut ed = Editor::new(doc);
        ed.doc.begin();
        let report = drift_io::dxf::add_to_document(&mut ed.doc, import);
        if !ed.commit_import("Import") {
            return Err("it could not be drawn".into());
        }
        let skipped = report
            .skipped
            .iter()
            .map(|(what, n)| format!("{n} × {what}"))
            .collect();
        Ok((ed, skipped))
    }

    /// The blocks of a drawing that [`cad_drawing`](Self::cad_drawing) made.
    pub fn of_cad_drawing(
        doc: &Document,
        skipped: &[String],
        name: &str,
    ) -> Result<BlockFile, String> {
        let mut file = Self::of_drawing(doc, name)?;
        for b in &mut file.blocks {
            b.lasting_ids = false;
        }
        file.left_out.extend(skipped.iter().cloned());
        Ok(file)
    }

    /// A 3D model as blocks: its plan (seen from above), its front and its side (from the
    /// right), each drawn from the model as [`drift_io::model::views`] draws a view, without
    /// hidden lines, and tidied by Simplify. A model has no drawing of its own, so these are
    /// made for it; the one wanted is chosen as a block of any file with several is. The
    /// plan's base point is its middle; the front's and the side's, the middle of what they
    /// stand on.
    ///
    /// A model's file says no unit. It is taken to be in millimetres unless that makes it
    /// smaller than anything drawn (see [`model_unit`]); the notes say its size, and the
    /// unit where it isn't millimetres.
    pub fn of_model(file: &str, mesh: &Mesh, units: Units) -> Result<BlockFile, String> {
        Self::of_model_in(file, mesh, None, units)
    }

    /// [`of_model`](Self::of_model) of a model whose file says its unit: `unit_mm`
    /// millimetres to one (none: it says none, as there).
    pub fn of_model_in(
        file: &str,
        mesh: &Mesh,
        unit_mm: Option<f64>,
        units: Units,
    ) -> Result<BlockFile, String> {
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        let (lo, hi) = mesh.bounds();
        let imperial = !units.length.is_metric();
        let (unit_mm, unit_name) = match unit_mm {
            Some(mm) => (mm, None),
            None => model_unit((hi - lo).max_element(), imperial),
        };
        let mut blocks = Vec::new();
        let mut size = None;
        for (side, word) in MODEL_VIEWS {
            let mut options = model::Options::new(file);
            options.unit_mm = unit_mm;
            options.sides = [side].into();
            options.hidden = false;
            let set = model::views(mesh, &options)?;
            let Some(view) = set.views.first().filter(|v| !v.shapes.is_empty()) else {
                continue;
            };
            let middle = view.bounds.center();
            let base = match side {
                Side::Top => middle,
                _ => DVec2::new(middle.x, view.bounds.min.y),
            };
            let mut doc = Document::new();
            doc.set_units(units);
            let mut ed = Editor::new(doc);
            ed.doc.begin();
            model::add_to_document(&mut ed.doc, &set, -base, 1.0);
            if !ed.commit_import("Import") {
                continue;
            }
            // (What a mesh's facets leave in pieces is put together: best effort.)
            let (curves, _) = ed.simplify_curves(None);
            let tidy = drift_geom::simplify::Options::new(Editor::simplify_tolerance(&curves));
            let _ = ed.simplify(None, &tidy);
            if let Ok((block, _)) = whole_drawing(&ed.doc, &format!("{stem} ({word})")) {
                blocks.push(block);
                size = Some(set.size);
            }
        }
        let Some(size) = size else {
            return Err("it shows nothing a block can be made of".into());
        };
        let [w, d, h] = size.to_array().map(|v| units.format_length(v));
        // (Imperial lengths carry their marks.)
        let unit = if imperial {
            String::new()
        } else {
            format!(" {}", units.length.symbol())
        };
        let mut notes = vec![format!("{w} × {d} × {h}{unit} (wide × deep × high)")];
        if let Some(read_as) = unit_name {
            notes.push(format!("read as {read_as}"));
        }
        Ok(BlockFile {
            blocks,
            whole: false,
            left_out: Vec::new(),
            links: Vec::new(),
            notes,
        })
    }

    /// A DWG or DXF drawing's blocks (`flat`: what its curves give, or why they give none),
    /// and after them the plan, front and side of the 3D model it holds, if it holds one
    /// ([`drift_io::model::cad`]): faces and meshes have no drawing of their own, and their
    /// edges seen from above (which is what `flat` has of them) are no plan. A drawing whose
    /// faces are all in one plane holds none: those are flat areas, drawn as 3D faces. The
    /// model is in the drawing's unit, or in `unit_mm` millimetres to one where the drawing
    /// says none, as its curves are. The notes say what of the model was left out; if the
    /// model can't be drawn, the drawing's own blocks still come in, and the notes say why.
    fn with_model(
        flat: Result<BlockFile, String>,
        file: &str,
        model: &model::cad::CadModel,
        unit_mm: f64,
        units: Units,
    ) -> Result<BlockFile, String> {
        let plural =
            |n: usize, one: &'static str, many: &'static str| if n == 1 { one } else { many };
        let mut said: Vec<String> = Vec::new();
        let unread: usize = model.unread.values().sum();
        if unread > 0 {
            let kinds: Vec<&str> = model.unread.keys().map(String::as_str).collect();
            said.push(format!(
                "{unread} 3D {} ({}) can't be read: export {} as a mesh",
                plural(unread, "solid", "solids"),
                kinds.join(", "),
                plural(unread, "it", "them")
            ));
        }
        // (Thin against its own next size, not against its longest: something stray far
        // off makes a model long, not flat.)
        let (lo, hi) = model.mesh.bounds();
        let mut size = (hi - lo).to_array();
        size.sort_by(f64::total_cmp);
        let is_3d =
            !model.mesh.triangles.is_empty() && size[0] > size[1] * drift_core::tolerance::NEAR;
        let views = is_3d.then(|| {
            Self::of_model_in(
                file,
                &model.mesh,
                Some(model.unit_mm.unwrap_or(unit_mm)),
                units,
            )
        });
        let mut made = None;
        match views {
            Some(Ok(mut views)) => {
                if model.hidden > 0 {
                    said.push(format!(
                        "{} 3D {} the drawing doesn't show (off or frozen layers) left out",
                        model.hidden,
                        plural(model.hidden, "object", "objects")
                    ));
                }
                if model.partial {
                    said.push(
                        "the 3D model is too large to read whole: its views show part".into(),
                    );
                }
                views.notes.append(&mut said);
                made = Some(views);
            }
            Some(Err(why)) => said.push(format!("its 3D model can't be drawn: {why}")),
            None => {}
        }
        match (flat, made) {
            (Ok(mut flat), Some(mut views)) => {
                flat.blocks.append(&mut views.blocks);
                flat.notes.append(&mut views.notes);
                Ok(flat)
            }
            (Ok(mut flat), None) => {
                flat.notes.append(&mut said);
                Ok(flat)
            }
            (Err(_), Some(views)) => Ok(views),
            (Err(why), None) if said.is_empty() => Err(why),
            (Err(why), None) => Err(format!("{why} ({})", said.join("; "))),
        }
    }

    /// The blocks of a DWG drawing called `file`, and the views of the 3D model it holds
    /// ([`with_model`](Self::with_model)): the file is decoded once for both.
    #[cfg(feature = "dwg")]
    fn of_dwg(file: &str, bytes: &[u8], units: Units) -> Result<BlockFile, String> {
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        let unit = units.length.mm_per_unit();
        let (import, text) = drift_io::dwg_import::read_with_text(bytes, unit, 1.0)?;
        let flat = Self::of_cad(&import, units, stem);
        Self::with_model(flat, file, &model::cad::model(&text), unit, units)
    }

    /// A DWG drawing: not in builds without the `dwg` feature.
    #[cfg(not(feature = "dwg"))]
    fn of_dwg(file: &str, bytes: &[u8], units: Units) -> Result<BlockFile, String> {
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        let unit = units.length.mm_per_unit();
        Self::of_cad(&crate::underlays::read_dwg(bytes, unit)?, units, stem)
    }

    /// The blocks of the file called `file` (its name with its extension), which holds
    /// `bytes`: a `.drift`, `.dwg` or `.dxf` drawing, or an `.obj` or `.stl` 3D model (see
    /// [`of_model`](Self::of_model)). A DWG or DXF drawing that holds a 3D model has its
    /// plan, front and side after its own blocks. A drawing that doesn't say its unit is in
    /// `units`.
    pub fn read(file: &str, bytes: &[u8], units: Units) -> Result<BlockFile, String> {
        let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
        let unit = units.length.mm_per_unit();
        match ext.to_ascii_lowercase().as_str() {
            drift_io::EXTENSION => {
                let text = String::from_utf8_lossy(bytes);
                let (doc, _) = drift_io::load(&text).map_err(|e| e.to_string())?;
                Self::of_drawing(&doc, stem)
            }
            "dxf" => {
                let text = drift_io::dxf::decode(bytes);
                let flat =
                    drift_io::dxf::read(&text, unit).and_then(|i| Self::of_cad(&i, units, stem));
                Self::with_model(flat, file, &model::cad::model(&text), unit, units)
            }
            "dwg" => Self::of_dwg(file, bytes, units),
            _ if model::is_model(file) => Self::of_model(file, &Mesh::read(file, bytes)?, units),
            _ => Err(
                "a block comes from a .drift, .dwg or .dxf file, or an .obj or .stl model".into(),
            ),
        }
    }

    /// The block called `name`, if the file has it.
    pub fn named(&self, name: &str) -> Option<&FileBlock> {
        self.blocks.iter().find(|b| b.block.name == name)
    }
}

/// Whether the two shapes are the same but for how a file writes numbers.
fn same_shape(a: &Shape, b: &Shape) -> bool {
    let p = |a: DVec2, b: DVec2| a.distance(b) <= SAME;
    let n = |a: f64, b: f64| (a - b).abs() <= SAME;
    match (*a, *b) {
        (Shape::Point(a), Shape::Point(b)) => p(a, b),
        (Shape::Line { a, b }, Shape::Line { a: c, b: d }) => p(a, c) && p(b, d),
        (
            Shape::Circle { center, radius },
            Shape::Circle {
                center: c,
                radius: r,
            },
        ) => p(center, c) && n(radius, r),
        (
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            },
            Shape::Arc {
                center: c,
                radius: r,
                start: s,
                sweep: w,
            },
        ) => p(center, c) && n(radius, r) && same_turn(start, s) && n(sweep, w),
        (
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            },
            Shape::Ellipse {
                center: c,
                major: m,
                minor: k,
                start: s,
                sweep: w,
            },
        ) => p(center, c) && p(major, m) && n(minor, k) && same_turn(start, s) && n(sweep, w),
        (Shape::Bezier { p: a }, Shape::Bezier { p: b }) => {
            a.iter().zip(&b).all(|(a, b)| p(*a, *b))
        }
        _ => false,
    }
}

/// Whether two angles (radians) point the same way.
fn same_turn(a: f64, b: f64) -> bool {
    let d = (a - b).rem_euclid(std::f64::consts::TAU);
    d.min(std::f64::consts::TAU - d) <= SAME
}

fn same_item(a: &BlockItem, b: &BlockItem) -> bool {
    same_shape(&a.shape, &b.shape)
        && (a.style, a.appearance, a.under) == (b.style, b.appearance, b.under)
}

fn same_fill(a: &Fill, b: &Fill) -> bool {
    // (What a block doesn't use of a fill says nothing, see `Block::fills`.)
    let plain = |f: &Fill| {
        let mut f = Fill {
            boundary: Vec::new(),
            seed: DVec2::ZERO,
            layer: LayerId::DEFAULT,
            order: 0,
            last: None,
            ..f.clone()
        };
        let origin = match &mut f.kind {
            FillKind::Hatch(h) => std::mem::take(&mut h.origin),
            _ => DVec2::ZERO,
        };
        (f, origin)
    };
    let ((fa, oa), (fb, ob)) = (plain(a), plain(b));
    a.seed.distance(b.seed) <= SAME && oa.distance(ob) <= SAME && fa == fb
}

/// Whether `has` (a drawing's block) is the block `b` (from a file, in the drawing's units):
/// the same curves, fills, relations and limits, with every type `b` has. (`has` may have
/// more types, and values its copies were given.)
fn same_block(has: &Block, b: &Block) -> bool {
    let drawn = match (&has.sketch, &b.sketch) {
        // (The sketches say it: a block's curves are drawn from its sketch.)
        (Some(x), Some(y)) => x == y,
        (None, None) => {
            has.items.len() == b.items.len()
                && has.items.iter().zip(&b.items).all(|(x, y)| same_item(x, y))
        }
        _ => false,
    };
    drawn
        && has.texts == b.texts
        && has
            .layers
            .iter()
            .map(|l| &l.name)
            .eq(b.layers.iter().map(|l| &l.name))
        && has.limits == b.limits
        && has.fills.len() == b.fills.len()
        && has.fills.iter().zip(&b.fills).all(|(x, y)| same_fill(x, y))
        && b.types().iter().all(|(_, t)| {
            has.type_named(&t.name)
                .is_some_and(|id| has.sets[&id].values == t.values)
        })
}

/// `block` with its sketch in `units`, so a plain number typed for a copy's value is read in
/// the drawing's. As it is when that would change what a value written in it says.
fn in_units(block: &Block, units: Units) -> Block {
    let Some(sketch) = &block.sketch else {
        return block.clone();
    };
    let mut there = sketch.sketch_copy();
    there.set_units(units);
    let values = |doc: &Document| -> Vec<Option<f64>> {
        let eval = params::evaluate(doc);
        let own = doc
            .variables()
            .map(|(id, _)| eval.value(doc, id).and_then(Result::ok));
        let sets = block.sets.values().flat_map(|s| &s.values).map(|(v, e)| {
            let kind = doc.variable(*v)?.kind;
            params::evaluate_text(doc, &eval, e, kind)
                .ok()
                .map(|r| r.value)
        });
        own.chain(sets).collect()
    };
    if values(sketch) != values(&there) {
        return block.clone();
    }
    Block {
        sketch: Some(there.into()),
        ..block.clone()
    }
}

impl Editor {
    /// Put a file's block in the drawing (one undo step): the block it is now, and the set
    /// of it to place copies with. A block the drawing already has, the same under the same
    /// name, is that one, and nothing changes; another block of its name leaves it
    /// `Name (2)`, as importing a drawing does.
    pub fn insert_file_block(&mut self, file: &FileBlock) -> Result<(BlockId, u32), String> {
        self.insert_block_as(file, None)
    }

    /// [`insert_file_block`](Self::insert_file_block), or with a `link` the block that
    /// follows that file: always a block of its own, never one the drawing already had.
    pub(crate) fn insert_block_as(
        &mut self,
        file: &FileBlock,
        link: Option<drift_core::BlockLink>,
    ) -> Result<(BlockId, u32), String> {
        let mut block = in_units(&file.block, self.doc.units());
        let patterns = self.bring_patterns(&mut block, &file.patterns);
        let base = block.name.trim().to_owned();
        let base = if base.is_empty() {
            "Block".to_owned()
        } else {
            base
        };
        let mut name = base.clone();
        let mut n = 2;
        while let Some(id) = self.doc.block_named(&name) {
            let open = self.block_edit.is_some_and(|e| e.block == id);
            // (A block that follows a file is that file's, and no other the same.)
            if let Some(has) = self.doc.block(id).filter(|_| !open)
                && link.is_none()
                && has.link.is_none()
                && same_block(has, &block)
            {
                // The type its copy showed (or whose values that copy changed).
                let set = block
                    .type_of(file.set)
                    .and_then(|t| has.type_named(&block.sets[&t].name))
                    .unwrap_or(AS_DRAWN);
                return Ok((id, set));
            }
            name = format!("{base} ({n})");
            n += 1;
        }
        block.name = name;
        let label = if link.is_some() {
            "Link file"
        } else {
            "Insert block from file"
        };
        block.link = link;
        let set = if block.sets.contains_key(&file.set) {
            file.set
        } else {
            AS_DRAWN
        };
        self.doc.begin();
        if let Some(patterns) = patterns {
            self.doc.set_custom_patterns(patterns);
        }
        let id = self.doc.add_block(block);
        if !self.commit(label) {
            return Err(self
                .out
                .notice
                .take()
                .unwrap_or("the block could not be added".into()));
        }
        Ok((id, set))
    }

    /// The drawing's imported patterns with those `block` brings (`None`: it brings no new
    /// one). One the drawing has under that name, but different, gets another name in
    /// `block`.
    fn bring_patterns(&self, block: &mut Block, patterns: &[Pattern]) -> Option<String> {
        let mut all = drift_draft::parse_pat(self.doc.custom_patterns()).unwrap_or_default();
        let mut brought = false;
        for p in patterns {
            let mut name = p.name.clone();
            let mut n = 2;
            let has = loop {
                match all.iter().find(|q| q.name.eq_ignore_ascii_case(&name)) {
                    None => break false,
                    Some(q) if q.lines == p.lines && q.tile == p.tile && q.model == p.model => {
                        break true;
                    }
                    Some(_) => {
                        name = format!("{} ({n})", p.name);
                        n += 1;
                    }
                }
            };
            if name != p.name {
                for f in all_fills(block) {
                    if let FillKind::Hatch(h) = &mut f.kind
                        && h.pattern.eq_ignore_ascii_case(&p.name)
                    {
                        h.pattern.clone_from(&name);
                    }
                }
            }
            if !has {
                all.push(Pattern { name, ..p.clone() });
                brought = true;
            }
        }
        brought.then(|| drift_draft::to_pat(&all))
    }
}

/// A block of the built-in library as a file.
#[derive(Clone, Debug)]
pub struct LibraryFile {
    /// The folders it goes in, outermost first: its category and, for a family drawn as a
    /// block for each size, the family.
    pub folders: Vec<String>,
    /// Its name, without an extension.
    pub name: String,
    /// The drawing it holds.
    pub drawing: Document,
}

/// The built-in library as files, one for each block, for a drawing in `units`: a parametric
/// family is one block, with its sizes as types.
pub fn library_files(units: Units) -> Vec<LibraryFile> {
    let mut seen = BTreeSet::new();
    library::all()
        .iter()
        .filter(|e| seen.insert(e.block.name.as_str()))
        .map(|e| {
            let block = library::par::localized(&e.block, units);
            let first = block.types().first().map_or(AS_DRAWN, |t| t.0);
            let mut folders = vec![file_name(Category::label(e.category))];
            if !block.is_parametric() {
                folders.push(file_name(e.family));
            }
            LibraryFile {
                folders,
                name: file_name(&block.name),
                drawing: drawing_of(&block, first, units, &[]),
            }
        })
        .collect()
}

mod links;
mod replace;
pub use links::LinkedBlock;
pub use replace::{BlockReplacement, Placing, PlacingChoice};

#[cfg(test)]
mod tests;
