//! Linked files (XREF): blocks that follow the file they were read from.
//!
//! Link a file… places a drawing, or a block of one, as a block that keeps the file's place.
//! While the drawing is open Drift looks at each linked file every couple of seconds, off
//! the interface's thread (a network folder may take its time): one that was saved again is
//! read, and its block drawn again from it in place, every copy where it was, as one undo
//! step. A newer version that would lose something of the drawing's (a dimension on a curve
//! that is gone, a type copies are of) waits to be asked for in Linked files…, which lists
//! each linked block with its file and how they stand, and updates, relinks, opens and
//! unlinks them.
//!
//! The drawing holds each block's curves as last read, so it opens the same without the
//! files. A file is looked for where it was from the drawing's own folder first, so a project
//! moved or copied whole keeps to its own files, then by its full path.

// (In the browser no file is followed: what looks at them and updates from them is here all
// the same, unused, so that the two builds differ only in what starts it.)
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use drift_core::{BlockId, BlockLink, Document};
use drift_edit::block_files::BlockFile;

use crate::*;

/// How often linked files are looked at, in seconds.
#[cfg(not(target_arch = "wasm32"))]
const EVERY_S: f64 = 2.0;

/// The largest file read to follow, in bytes: beyond it a link says so and waits.
const LARGEST: u64 = 512 * 1024 * 1024;

/// The file a block being inserted is to follow.
#[derive(Clone, Debug)]
pub(crate) struct LinkFrom {
    pub path: PathBuf,
    /// A sum of what was read of it, with the files it follows in turn ([`summed`]).
    pub sum: u64,
    /// The files it follows in turn.
    deps: Vec<Dep>,
}

/// A file that a linked file follows in turn (through any number of drawings), and when it
/// was last changed (none: it wasn't found). A change to one is a change to what the linked
/// file draws.
type Dep = (PathBuf, Option<u64>);

/// How many drawings deep a link is followed through others.
const DEEPEST: usize = 6;

fn is_drift(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(drift_io::EXTENSION))
}

/// Whether a drawing's file may hold blocks that follow files. (Told from its text, to
/// leave a drawing without any unread.)
fn may_hold_links(path: &Path, contents: &[u8]) -> bool {
    const MARK: &[u8] = b"\"link\":";
    is_drift(path) && contents.windows(MARK.len()).any(|w| w == MARK)
}

/// The files the drawing at `path`, which holds `contents`, follows: each where it is found
/// (or would first be looked for) and what it holds.
fn followed(path: &Path, contents: &[u8]) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    if !may_hold_links(path, contents) {
        return Vec::new();
    }
    let Ok((doc, _)) = drift_io::load(&String::from_utf8_lossy(contents)) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    for link in doc.blocks().filter_map(|(_, b)| b.link.as_ref()) {
        let places = candidates(link, Some(path), None);
        let at = places.iter().find(|p| p.exists()).or(places.first());
        let Some(at) = at.filter(|at| out.iter().all(|(p, _)| p != *at)) else {
            continue;
        };
        let small = std::fs::metadata(at).is_ok_and(|m| m.len() <= LARGEST);
        let read = small.then(|| std::fs::read(at).ok()).flatten();
        out.push((at.clone(), read));
    }
    out
}

/// A sum of a linked file's `contents` together with the files it follows in turn, which
/// are added to `deps`: what the file draws is the same for as long as this is.
fn summed(path: &Path, contents: &[u8], depth: usize, deps: &mut Vec<Dep>) -> u64 {
    let mut sum = BlockLink::sum_of(contents);
    if depth == 0 {
        return sum;
    }
    for (at, read) in followed(path, contents) {
        // (Met already: once is enough, and a ring of drawings ends here.)
        if deps.iter().any(|(p, _)| *p == at) {
            continue;
        }
        deps.push((at.clone(), drift_platform::version::file_time(&at)));
        let inner = read.map_or(0, |c| summed(&at, &c, depth - 1, deps));
        sum = (sum ^ inner).wrapping_mul(0x0000_0100_0000_01b3);
    }
    sum
}

/// The blocks of the linked file at `path`, which holds `contents`: as Insert block from
/// file… reads them, but with each block of it that follows a file in turn drawn from that
/// file as it now is (where that loses nothing of the drawing between). So a change three
/// drawings down shows at the top without each drawing between being opened and saved.
fn read_following(
    path: &Path,
    contents: &[u8],
    units: drift_core::Units,
    depth: usize,
    chain: &mut Vec<PathBuf>,
) -> Result<BlockFile, String> {
    let name = drift_platform::file_name(path);
    if !is_drift(path) {
        return super::block_files_ui::read_blocks(&name, contents, units)
            .map(BlockFile::as_linked);
    }
    let text = String::from_utf8_lossy(contents);
    let (doc, _) = super::import_ui::reading(|| drift_io::load(&text).map_err(|e| e.to_string()))?;
    let mut ed = drift_edit::editor::Editor::new(doc);
    let units = ed.doc.units();
    let follows = depth > 0 && may_hold_links(path, contents);
    for block in ed.linked_blocks().into_iter().filter(|_| follows) {
        let places = candidates(&block.link, Some(path), None);
        let Some(at) = places.into_iter().find(|p| p.exists()) else {
            continue;
        };
        if chain.contains(&at) || at == path {
            continue;
        }
        let Ok(inner) = std::fs::read(&at) else {
            continue;
        };
        chain.push(at.clone());
        let file = read_following(&at, &inner, units, depth - 1, chain);
        chain.pop();
        let Ok(file) = file else {
            continue;
        };
        let (id, link) = (block.id, block.link.clone());
        let plan = super::import_ui::reading(|| ed.plan_link_update(id, &file, link));
        if let Some(plan) = plan.ok().filter(|p| p.lost.is_empty()) {
            let _ = ed.update_linked_block(&plan);
        }
    }
    let stem = name
        .rsplit_once('.')
        .map_or(name.as_str(), |(stem, _)| stem);
    let mut file = super::import_ui::reading(|| BlockFile::of_drawing(&ed.doc, stem))?;
    super::import_ui::reading(|| {
        add_annotations(&mut file, &ed);
        Ok(())
    })?;
    Ok(file.as_linked())
}

/// The layer a linked drawing's dimensions and notes are on, in the block made of it.
pub(crate) const ANNOTATIONS: &str = "Dimensions and notes";

/// Add a drawing's dimensions, notes, marks and centre lines to the block made of the whole
/// of it, as the lines and text they are drawn with there, at the drawing's own scale. They
/// are on a layer of their own ([`ANNOTATIONS`]), to show or hide where the drawing is
/// linked. (Arrowheads and dots are their outlines; a patch behind text is left out.)
#[cfg(target_arch = "wasm32")]
fn add_annotations(_file: &mut BlockFile, _ed: &drift_edit::editor::Editor) {}

/// Add a drawing's dimensions, notes, marks and centre lines to the block made of the whole
/// of it, as the lines and text they are drawn with there, at the drawing's own scale. They
/// are on a layer of their own ([`ANNOTATIONS`]), to show or hide where the drawing is
/// linked. (Arrowheads and dots are their outlines; a patch behind text is left out.)
#[cfg(not(target_arch = "wasm32"))]
fn add_annotations(file: &mut BlockFile, ed: &drift_edit::editor::Editor) {
    use drift_core::{BlockItem, LineKind, LineWeight, Shape, SketchText, TextAlign, TextFont};
    use drift_draft::page::{Align, Prim};
    if !file.whole {
        return;
    }
    let Some(ctx) = super::document::WAKE.get() else {
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::background());
    let items = crate::output::annotation_items(ed, &painter);
    let Some(whole) = file.blocks.first_mut() else {
        return;
    };
    let font = match &ed.doc.fonts().drawing {
        Some(family) => TextFont::System(family.clone()),
        None => TextFont::Sans,
    };
    let (mut curves, mut texts): (Vec<BlockItem>, Vec<SketchText>) = (Vec::new(), Vec::new());
    for it in items {
        // (Black is the paper's ink: on the copy's layer it takes that layer's colour.)
        let color = Some(it.pen.color).filter(|c| *c != drift_draft::page::Pen::BLACK);
        let appearance = drift_core::Appearance {
            color,
            weight: Some(LineWeight::nearest_cad(it.pen.width)),
            line_type: Some(it.pen.line_type),
        };
        let mut curve = |shape: Shape| {
            curves.push(BlockItem {
                shape,
                style: LineKind::Solid,
                appearance,
                under: false,
                hidden: false,
            });
        };
        let mut run = |points: &[DVec2], closed: bool| {
            for w in points.windows(2) {
                curve(Shape::Line { a: w[0], b: w[1] });
            }
            if let (true, [first, .., last]) = (closed, points) {
                curve(Shape::Line {
                    a: *last,
                    b: *first,
                });
            }
        };
        match it.prim {
            Prim::Line(a, b) => run(&[a, b], false),
            Prim::Polyline { points, closed } => run(&points, closed),
            Prim::Circle { center, radius } => curve(Shape::Circle { center, radius }),
            Prim::Arc {
                center,
                radius,
                start,
                sweep,
            } => curve(Shape::Arc {
                center,
                radius,
                start,
                sweep,
            }),
            Prim::Fill {
                rings, mask: false, ..
            } => {
                for ring in rings {
                    run(&ring, true);
                }
            }
            Prim::Text {
                at,
                height,
                angle,
                align,
                text,
                style,
                font: own,
            } => texts.push(SketchText {
                angle: angle.to_degrees(),
                font: own.unwrap_or_else(|| font.clone()),
                bold: style.bold,
                italic: style.italic,
                align: match align {
                    Align::Left => TextAlign::Left,
                    Align::Center => TextAlign::Center,
                    Align::Right => TextAlign::Right,
                },
                appearance: drift_core::Appearance {
                    color,
                    ..Default::default()
                },
                ..SketchText::new(text, at, height)
            }),
            _ => {}
        }
    }
    curves.retain(|c| match c.shape {
        Shape::Line { a, b } => a.is_finite() && b.is_finite() && a != b,
        _ => true,
    });
    texts.retain(|t| SketchText::valid_height(t.height) && t.at.is_finite());
    if curves.is_empty() && texts.is_empty() {
        return;
    }
    let block = &mut whole.block;
    // Its layers, with one more for these; a drawing of one layer has that one and this.
    let listed = block.item_layers.len() == block.items.len()
        && block.fill_layers.len() == block.fills.len()
        && block.text_layers.len() == block.texts.len()
        && !block.layers.is_empty();
    if !listed {
        block.layers = vec![drift_core::BlockLayer {
            name: "Drawing".into(),
            shown: true,
        }];
        block.item_layers = vec![0; block.items.len()];
        block.fill_layers = vec![0; block.fills.len()];
        block.text_layers = vec![0; block.texts.len()];
    }
    let Ok(layer) = u16::try_from(block.layers.len()) else {
        return;
    };
    let mut name = ANNOTATIONS.to_owned();
    while block.layers.iter().any(|l| l.name == name) {
        name.push('\'');
    }
    block
        .layers
        .push(drift_core::BlockLayer { name, shown: true });
    block
        .item_layers
        .extend(std::iter::repeat_n(layer, curves.len()));
    block
        .text_layers
        .extend(std::iter::repeat_n(layer, texts.len()));
    block.items.extend(curves);
    block.texts.extend(texts);
}

/// What is known of one linked block's file since the drawing was opened here.
#[derive(Clone, Debug, Default)]
struct Seen {
    /// It has been looked for.
    looked: bool,
    /// Where it was found (none: it wasn't).
    found: Option<PathBuf>,
    /// When it was last changed, as it was last read.
    time: Option<u64>,
    /// The sum of what it holds, with the files it follows in turn.
    sum: Option<u64>,
    /// The files it follows in turn, as they were when it was last read.
    deps: Vec<Dep>,
    /// A version read and not yet dealt with: its contents.
    unread: Option<Rc<Vec<u8>>>,
    /// The version (by its sum) that draws the block just as the drawing has it, though the
    /// block says another (`.1`): nothing to update.
    same_as: Option<(u64, Option<u64>)>,
    /// The version an update was last tried with by itself: it isn't tried again, so undoing
    /// an update stays undone, and one that needs asking for isn't asked about every time.
    tried: Option<u64>,
    /// Why the block isn't as its file is, in words.
    problem: Option<String>,
    /// That the file can't be found has been said.
    said_missing: bool,
}

/// How a linked block and its file stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkState {
    /// Not looked at yet.
    Unknown,
    UpToDate,
    /// The file holds another version than the block.
    Changed,
    /// The file isn't where it was.
    Missing,
    /// Files aren't followed here (the browser).
    NotFollowed,
}

impl LinkState {
    pub(crate) fn label(self) -> &'static str {
        match self {
            LinkState::Unknown => "Checking\u{2026}",
            LinkState::UpToDate => "Up to date",
            LinkState::Changed => "Changed",
            LinkState::Missing => "Not found",
            LinkState::NotFollowed => "Not followed here",
        }
    }
}

/// A linked file to look at: where it may be, and what was last seen of it.
#[derive(Clone, Debug)]
struct Ask {
    block: BlockId,
    candidates: Vec<PathBuf>,
    found: Option<PathBuf>,
    time: Option<u64>,
    sum: Option<u64>,
    deps: Vec<Dep>,
}

/// A file as read: its sum, its contents if that is another sum than was last seen, and the
/// files it follows in turn.
type Contents = (u64, Option<Vec<u8>>, Vec<Dep>);

/// What looking at a linked file found.
#[derive(Debug)]
struct News {
    block: BlockId,
    /// Where it is (none: nowhere it was looked for).
    found: Option<PathBuf>,
    time: Option<u64>,
    /// Read, as it was changed since last seen. An error if it couldn't be read.
    read: Option<Result<Contents, String>>,
}

/// Look at each file asked about. (Off the interface's thread: a disk may take its time.)
fn look(asks: Vec<Ask>) -> Vec<News> {
    use drift_platform::version::file_time;
    asks.into_iter()
        .map(|ask| {
            let at = ask
                .candidates
                .iter()
                .find_map(|p| Some((p.clone(), file_time(p)?)));
            let Some((path, time)) = at else {
                return News {
                    block: ask.block,
                    found: None,
                    time: None,
                    read: None,
                };
            };
            let unchanged = ask.found.as_deref() == Some(path.as_path())
                && ask.deps.iter().all(|(p, was)| file_time(p) == *was)
                && ask.time == Some(time)
                && ask.sum.is_some();
            let read = (!unchanged).then(|| {
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                if size > LARGEST {
                    return Err("it is too big to follow".to_owned());
                }
                let contents = std::fs::read(&path).map_err(|e| e.to_string())?;
                let mut deps = Vec::new();
                let sum = summed(&path, &contents, DEEPEST, &mut deps);
                Ok((sum, (ask.sum != Some(sum)).then_some(contents), deps))
            });
            News {
                block: ask.block,
                found: Some(path),
                time: Some(time),
                read,
            }
        })
        .collect()
}

/// Where `link`'s file may be, likeliest first: where it was last found, where it is from
/// the drawing's folder, and its full path.
fn candidates(link: &BlockLink, drawing: Option<&Path>, found: Option<&Path>) -> Vec<PathBuf> {
    let from_drawing = drawing
        .and_then(Path::parent)
        .and_then(|dir| drift_platform::relative::from_folder(dir, &link.relative));
    let full = (!link.path.trim().is_empty()).then(|| PathBuf::from(&link.path));
    let mut out: Vec<PathBuf> = Vec::new();
    for p in [found.map(Path::to_owned), from_drawing, full]
        .into_iter()
        .flatten()
    {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// The link a block has once it holds the version `sum` of the file found at `found`, for a
/// drawing saved at `drawing`.
fn link_at(old: &BlockLink, found: &Path, drawing: Option<&Path>, sum: Option<u64>) -> BlockLink {
    let relative = match drawing.and_then(Path::parent) {
        Some(dir) => drift_platform::relative::relative_to(found, dir).unwrap_or_default(),
        // (A drawing never saved has no folder to say it from: as it was said.)
        None => old.relative.clone(),
    };
    BlockLink {
        path: found.to_string_lossy().into_owned(),
        relative,
        block: old.block.clone(),
        sum,
    }
}

/// The file an imported drawing names as an external reference, looked for as the drawing
/// names it (in full, or from the drawing's own folder) and then by its name beside the
/// drawing. Only a drawing Drift links: `.drift`, DWG or DXF.
#[cfg(not(target_arch = "wasm32"))]
fn xref_file(named: &str, drawing: &Path) -> Option<PathBuf> {
    let named = named.trim().replace('\\', "/");
    if named.is_empty() {
        return None;
    }
    let folder = drawing.parent()?;
    let name = named.rsplit('/').next().unwrap_or(&named);
    let places = [
        Some(PathBuf::from(&named)).filter(|p| p.is_absolute()),
        drift_platform::relative::from_folder(folder, &named),
        Some(folder.join(name)),
    ];
    places.into_iter().flatten().find(|p| {
        let known = p.extension().is_some_and(|e| {
            ["drift", "dwg", "dxf"]
                .iter()
                .any(|k| e.eq_ignore_ascii_case(k))
        });
        known && p.is_file()
    })
}

/// The linked files of one drawing, as seen since it was opened here.
#[derive(Default)]
pub(crate) struct Links {
    seen: HashMap<BlockId, Seen>,
    /// When they were last looked at (the app's own clock).
    #[cfg(not(target_arch = "wasm32"))]
    looked_at: Option<f64>,
    /// A look under way.
    #[cfg(not(target_arch = "wasm32"))]
    looking: Option<std::sync::mpsc::Receiver<Vec<News>>>,
    /// Look again at once (the window came to the front: a file may have been saved).
    #[cfg(not(target_arch = "wasm32"))]
    due: bool,
}

impl Links {
    /// How block `id`, which follows `link`, and its file stand.
    pub(crate) fn state(&self, id: BlockId, link: &BlockLink) -> LinkState {
        if cfg!(target_arch = "wasm32") {
            return LinkState::NotFollowed;
        }
        let Some(seen) = self.seen.get(&id).filter(|s| s.looked) else {
            return LinkState::Unknown;
        };
        match (&seen.found, seen.sum) {
            (None, _) => LinkState::Missing,
            (Some(_), Some(sum))
                if link.sum == Some(sum) || seen.same_as == Some((sum, link.sum)) =>
            {
                LinkState::UpToDate
            }
            (Some(_), None) if seen.problem.is_none() => LinkState::Unknown,
            _ => LinkState::Changed,
        }
    }

    /// Why block `id` isn't as its file is, where something is to be said.
    pub(crate) fn problem(&self, id: BlockId) -> Option<&str> {
        self.seen.get(&id)?.problem.as_deref()
    }

    /// Where block `id`'s file was found.
    pub(crate) fn found(&self, id: BlockId) -> Option<&Path> {
        self.seen.get(&id)?.found.as_deref()
    }

    /// Look at the files again as soon as may be.
    pub(crate) fn look_soon(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.due = true;
        }
    }

    /// Wait for a look under way to finish (tests).
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn busy(&self) -> bool {
        self.looking.is_some()
    }
}

/// How an update of a linked block was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// By the file having changed: only what loses nothing, and changes what is drawn.
    Itself,
    /// By the user: what would be lost is asked about first.
    Asked,
    /// By the user, having been told what is lost.
    Anyway,
}

/// What an update of a linked block came to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Updated {
    /// The block is as the file has it already.
    Same,
    /// It is drawn again from the file.
    Drawn,
    /// It would lose this: nothing was changed.
    Loses(Vec<String>),
}

/// An update that loses something, waiting to be told to go ahead (in Linked files…).
#[derive(Clone, Debug)]
pub(crate) struct LinkReview {
    /// The drawing, and its block.
    of: u64,
    id: BlockId,
    lost: Vec<String>,
}

/// Files read in one go, by where they are and what they hold: several blocks may follow
/// one file.
type Read = HashMap<(PathBuf, u64), Rc<Result<BlockFile, String>>>;

/// Whether the drawing at `host` is followed by the file at `path`, whose own blocks follow
/// `links`: directly, or through the drawings those are (a few deep).
fn follows(host: &Path, path: &Path, links: &[BlockLink], depth: usize) -> bool {
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    links.iter().any(|link| {
        let Some(at) = candidates(link, Some(path), None)
            .into_iter()
            .find(|p| p.exists())
        else {
            return false;
        };
        if same(&at, host) {
            return true;
        }
        let is_drift = at
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(drift_io::EXTENSION));
        if depth == 0 || !is_drift {
            return false;
        }
        let Ok(text) = std::fs::read_to_string(&at) else {
            return false;
        };
        let Ok((doc, _)) = drift_io::load(&text) else {
            return false;
        };
        let inner: Vec<BlockLink> = doc.blocks().filter_map(|(_, b)| b.link.clone()).collect();
        follows(host, &at, &inner, depth - 1)
    })
}

impl DriftApp {
    /// Whether the drawing in front has blocks that follow files.
    pub(crate) fn has_links(&self) -> bool {
        let mut blocks = self.drawing.editor.doc.blocks();
        blocks.any(|(_, b)| b.link.is_some())
    }

    /// The file picked by Link a file…: its block is placed as one that follows it, at once
    /// when it holds one thing to place, else once that is chosen.
    pub(crate) fn use_linked_file(
        &mut self,
        name: &str,
        path: Option<&Path>,
        contents: &[u8],
        now: f64,
    ) -> Result<(), String> {
        let Some(path) = path else {
            return Err(
                "a linked file is followed where it is on disk, which the browser doesn't \
                 say. Insert it as a block instead (File \u{2192} Insert block from file\u{2026})"
                    .into(),
            );
        };
        if super::import_ui::is_one_of(name, &super::import_ui::CAD) {
            self.import_path = Some(path.to_owned());
            let as_ = super::import_ui::ImportAs::Linked;
            return self.begin_block(name, contents.to_vec(), as_, now);
        }
        let (file, from) = self.read_to_link(path, contents)?;
        if file.blocks.len() == 1 {
            self.insert_from(&file, 0, None, Some(&from), now)
        } else {
            self.insert_block = Some(super::block_files_ui::InsertBlock {
                name: name.to_owned(),
                file,
                link: Some(from),
            });
            Ok(())
        }
    }

    /// The file at `path`, which holds `contents`, read for a block of it to follow it.
    pub(crate) fn read_to_link(
        &self,
        path: &Path,
        contents: &[u8],
    ) -> Result<(BlockFile, LinkFrom), String> {
        let units = self.drawing.editor.doc.units();
        let file = read_following(path, contents, units, DEEPEST, &mut Vec::new())?;
        self.may_follow(path, &file)?;
        let mut deps = Vec::new();
        let sum = summed(path, contents, DEEPEST, &mut deps);
        let from = LinkFrom {
            path: path.to_owned(),
            sum,
            deps,
        };
        Ok((file, from))
    }

    /// Link the files an imported DWG or DXF drawing references (its XREFs), each placed
    /// where that drawing places it: those found from the folder of the drawing, at `from`.
    /// The others are named in the import's report. Each file is one undo step.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn link_xrefs(&mut self, xrefs: &[drift_io::dxf::DxfXref], from: &Path) {
        let mut linked: Vec<String> = Vec::new();
        for xref in xrefs.iter().filter(|x| !x.inserts.is_empty()) {
            let Some(at) = xref_file(&xref.path, from) else {
                continue;
            };
            let made = (|| -> Result<(), String> {
                let contents = std::fs::read(&at).map_err(|e| e.to_string())?;
                let (file, source) = self.read_to_link(&at, &contents)?;
                let link = self.link_from(&source, &file, 0);
                let block = file.blocks.first().ok_or("it has nothing to draw")?;
                let ed = &mut self.drawing.editor;
                let (id, set) = ed.link_file_block(block, link)?;
                ed.doc.begin();
                for insert in &xref.inserts {
                    let layer = ed
                        .doc
                        .layers()
                        .find(|(_, l)| l.name.eq_ignore_ascii_case(&insert.layer))
                        .map_or(ed.doc.current_layer(), |(id, _)| id);
                    let copy = drift_core::Instance {
                        angle: insert.angle,
                        scale: insert.scale,
                        mirror: insert.mirror,
                        layer,
                        set,
                        ..drift_core::Instance::new(id, insert.at)
                    };
                    if let Ok(made) = ed.doc.add_instance(copy) {
                        let _ = ed.doc.set_instance(made, copy);
                    }
                }
                ed.commit("Place linked file");
                self.link_made(id, &source);
                Ok(())
            })();
            match made {
                Ok(()) => linked.push(drift_platform::file_name(&at)),
                Err(e) => {
                    self.status_error_next = Some(format!(
                        "{} couldn't be linked: {e}",
                        drift_platform::file_name(&at)
                    ));
                }
            }
        }
        if !linked.is_empty() {
            self.status_next = Some(format!(
                "Linked {} where the drawing places {}: File \u{2192} Linked files\u{2026}",
                linked.join(", "),
                if linked.len() == 1 { "it" } else { "them" }
            ));
        }
    }

    /// Whether the drawing in front may follow the file at `path`: not itself, and not a
    /// drawing that follows it in turn (each would be drawn from the other, without end).
    fn may_follow(&self, path: &Path, file: &BlockFile) -> Result<(), String> {
        let Some(host) = self.drawing.file.path.as_deref() else {
            return Ok(());
        };
        if follows(
            host,
            host,
            &[link_at(&BlockLink::default(), path, None, None)],
            0,
        ) {
            return Err("a drawing can't follow itself".into());
        }
        if follows(host, path, &file.links, 6) {
            return Err(format!(
                "it follows {} in turn, so this drawing can't follow it",
                self.drawing.file.name
            ));
        }
        Ok(())
    }

    /// The link a block inserted from `from` has: its file, said from the drawing's folder
    /// too, and which of the file's blocks.
    pub(crate) fn link_from(&self, from: &LinkFrom, file: &BlockFile, which: usize) -> BlockLink {
        let old = BlockLink {
            block: file.link_name(which),
            ..BlockLink::default()
        };
        let drawing = self.drawing.file.path.as_deref();
        link_at(&old, &from.path, drawing, Some(from.sum))
    }

    /// A block was just linked to the file at `from`: it is as that file is.
    pub(crate) fn link_made(&mut self, id: BlockId, from: &LinkFrom) {
        let seen = self.drawing.links.seen.entry(id).or_default();
        *seen = Seen {
            looked: true,
            found: Some(from.path.clone()),
            time: drift_platform::version::file_time(&from.path),
            sum: Some(from.sum),
            deps: from.deps.clone(),
            ..Seen::default()
        };
    }

    /// What to ask of each linked file of the drawing in front. With `afresh`, as if none
    /// had been seen: each is read whatever its time.
    fn link_asks(&self, only: Option<BlockId>, afresh: bool) -> Vec<Ask> {
        let drawing = self.drawing.file.path.as_deref();
        let links = &self.drawing.links;
        self.drawing
            .editor
            .doc
            .blocks()
            .filter(|(id, _)| only.is_none_or(|o| o == *id))
            .filter_map(|(id, b)| {
                let link = b.link.as_ref()?;
                let seen = links.seen.get(&id);
                let found = seen.and_then(|s| s.found.as_deref());
                Some(Ask {
                    block: id,
                    candidates: candidates(link, drawing, found),
                    found: found.map(Path::to_owned),
                    time: seen.and_then(|s| s.time).filter(|_| !afresh),
                    sum: seen.and_then(|s| s.sum).filter(|_| !afresh),
                    deps: seen.map(|s| s.deps.clone()).unwrap_or_default(),
                })
            })
            .collect()
    }

    /// Take in what a look found.
    fn use_link_news(&mut self, news: Vec<News>) {
        let mut missing: Vec<String> = Vec::new();
        for n in news {
            let doc = &self.drawing.editor.doc;
            let Some(link) = doc.block(n.block).and_then(|b| b.link.as_ref()) else {
                self.drawing.links.seen.remove(&n.block);
                continue;
            };
            let seen = self.drawing.links.seen.entry(n.block).or_default();
            seen.looked = true;
            if n.found.is_none() {
                if !seen.said_missing {
                    seen.said_missing = true;
                    missing.push(link.file_name().to_owned());
                }
                seen.found = None;
                seen.time = None;
                continue;
            }
            seen.said_missing = false;
            let moved = seen.found != n.found;
            seen.found = n.found;
            match n.read {
                None => {}
                Some(Ok((sum, contents, deps))) => {
                    seen.time = n.time;
                    seen.deps = deps;
                    if seen.sum != Some(sum) || moved {
                        seen.problem = None;
                    }
                    seen.sum = Some(sum);
                    if let Some(contents) = contents {
                        seen.unread = Some(Rc::new(contents));
                    }
                }
                Some(Err(e)) => {
                    // (Its time is left as it was: it is read again at the next look.)
                    seen.problem = Some(format!("It couldn't be read: {e}"));
                }
            }
        }
        // (Blocks deleted or unlinked since are no longer watched.)
        let doc = &self.drawing.editor.doc;
        let linked = |id: &BlockId| doc.block(*id).is_some_and(|b| b.link.is_some());
        self.drawing.links.seen.retain(|id, _| linked(id));
        missing.sort();
        missing.dedup();
        match missing.as_slice() {
            [] => {}
            [one] => {
                self.status_error_next = Some(format!(
                    "The linked file {one} can't be found: its block stays as it was last \
                     read. Relink it in File \u{2192} Linked files\u{2026}"
                ));
            }
            many => {
                self.status_error_next = Some(format!(
                    "{} linked files can't be found: their blocks stay as last read. Relink \
                     them in File \u{2192} Linked files\u{2026}",
                    many.len()
                ));
            }
        }
    }

    /// Whether the drawing can be changed from a file right now: not in the middle of
    /// something of the user's.
    pub(super) fn may_follow_now(&self) -> bool {
        let ed = &self.drawing.editor;
        !self.tool.is_busy()
            && !ed.doc.in_transaction()
            && ed.block_edit.is_none()
            && !self.modal_open()
            && self.replace_block.is_none()
    }

    /// Draw each block whose file was read in another version again from it, where that
    /// loses nothing. Those that would lose something wait to be asked for.
    fn follow_links(&mut self) {
        let waiting: Vec<(BlockId, u64, Rc<Vec<u8>>)> = self
            .drawing
            .links
            .seen
            .iter()
            .filter_map(|(id, s)| Some((*id, s.sum?, s.unread.clone()?)))
            .collect();
        if waiting.is_empty() || !self.may_follow_now() {
            return;
        }
        let mut read = Read::new();
        let (mut drawn, mut held): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for (id, sum, contents) in waiting {
            let doc = &self.drawing.editor.doc;
            let Some((name, link)) = doc
                .block(id)
                .and_then(|b| Some((b.name.clone(), b.link.clone()?)))
            else {
                continue;
            };
            let seen = self.drawing.links.seen.entry(id).or_default();
            seen.unread = None;
            if link.sum == Some(sum) || seen.tried == Some(sum) {
                continue;
            }
            seen.tried = Some(sum);
            let file = link.file_name().to_owned();
            match self.update_link(id, sum, &contents, &mut read, How::Itself) {
                Ok(Updated::Drawn) => drawn.push(format!("\u{201c}{name}\u{201d} ({file})")),
                Ok(Updated::Same) => {}
                Ok(Updated::Loses(lost)) => {
                    self.link_problem(
                        id,
                        format!("{file} has changed. Updating loses: {}", lost.join("; ")),
                    );
                    held.push(file);
                }
                Err(e) => {
                    self.link_problem(id, format!("{file} has changed, but can't be used: {e}"));
                    held.push(file);
                }
            }
        }
        held.sort();
        held.dedup();
        if !held.is_empty() {
            self.status_error_next = Some(format!(
                "{} changed and {} to be looked at: File \u{2192} Linked files\u{2026}",
                held.join(", "),
                if held.len() == 1 { "needs" } else { "need" },
            ));
        } else if !drawn.is_empty() {
            self.status_next = Some(match drawn.as_slice() {
                [one] => format!("{one} was saved again: its copies here are updated"),
                many => format!("{} linked blocks are updated from their files", many.len()),
            });
        }
    }

    fn link_problem(&mut self, id: BlockId, problem: String) {
        self.drawing.links.seen.entry(id).or_default().problem = Some(problem);
    }

    /// Draw block `id` again from its file, found holding `contents` (whose sum is `sum`).
    fn update_link(
        &mut self,
        id: BlockId,
        sum: u64,
        contents: &[u8],
        read: &mut Read,
        how: How,
    ) -> Result<Updated, String> {
        let doc = &self.drawing.editor.doc;
        let old = doc.block(id).and_then(|b| b.link.clone());
        let old = old.ok_or("that block follows no file")?;
        let found = self.drawing.links.found(id).map(Path::to_owned);
        let found = found.ok_or("its file can't be found")?;
        let units = doc.units();
        let file = read
            .entry((found.clone(), sum))
            .or_insert_with(|| {
                Rc::new(read_following(
                    &found,
                    contents,
                    units,
                    DEEPEST,
                    &mut Vec::new(),
                ))
            })
            .clone();
        let file = file.as_ref().as_ref().map_err(Clone::clone)?;
        self.may_follow(&found, file)?;
        let link = link_at(&old, &found, self.drawing.file.path.as_deref(), Some(sum));
        let ed = &mut self.drawing.editor;
        let plan = super::import_ui::reading(|| ed.plan_link_update(id, file, link.clone()))?;
        let seen = self.drawing.links.seen.entry(id).or_default();
        if !plan.redraws(&ed.doc) {
            seen.same_as = Some((sum, old.sum));
            seen.problem = None;
            // (Asked for, the block says where its file now is; by itself that isn't worth
            // a change to the drawing.)
            let moved = (&old.path, &old.relative) != (&link.path, &link.relative);
            if how != How::Itself && moved {
                ed.set_block_link(id, Some(link));
            }
            return Ok(Updated::Same);
        }
        if !plan.lost.is_empty() && how != How::Anyway {
            return Ok(Updated::Loses(plan.lost));
        }
        ed.update_linked_block(&plan)?;
        seen.problem = None;
        seen.same_as = None;
        Ok(Updated::Drawn)
    }

    /// Look at the linked files of the drawing in front now, on this thread, and follow
    /// them: all of them, or only block `only`'s, read whatever its time says.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn look_at_links_now(&mut self, only: Option<BlockId>) {
        let news = look(self.link_asks(only, only.is_some()));
        self.use_link_news(news);
        self.follow_links();
    }

    /// Once a frame: take in what a look found, follow what changed, and start the next
    /// look when it is due. Returns how long until then, while there are files to follow.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn links_tick(&mut self, now: f64) -> Option<f64> {
        if let Some(looking) = &self.drawing.links.looking {
            match looking.try_recv() {
                Ok(news) => {
                    self.drawing.links.looking = None;
                    self.use_link_news(news);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.drawing.links.looking = None;
                }
            }
        }
        self.follow_links();
        if !self.has_links() {
            return None;
        }
        let links = &mut self.drawing.links;
        let since = links.looked_at.map_or(f64::INFINITY, |t| now - t);
        if links.looking.is_some() {
            return Some(EVERY_S);
        }
        if !links.due && since < EVERY_S {
            return Some(EVERY_S - since);
        }
        links.due = false;
        links.looked_at = Some(now);
        let asks = self.link_asks(None, false);
        let (send, receive) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("linked files".into())
            .spawn(move || {
                let _ = send.send(look(asks));
                if let Some(ctx) = super::document::WAKE.get() {
                    ctx.request_repaint();
                }
            });
        if spawned.is_ok() {
            self.drawing.links.looking = Some(receive);
        }
        Some(EVERY_S)
    }

    /// Once a frame, shown or not: keep the drawing in front to its linked files.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn follow_linked_files(&mut self, ctx: &egui::Context) {
        // (Tests look when they mean to, with their own clock: a look started by the frame
        // would finish whenever its thread did.)
        if cfg!(test) {
            return;
        }
        // (Back from another program, perhaps the one a linked file was saved in.)
        if ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        }) {
            self.drawing.links.look_soon();
        }
        if let Some(wait) = self.links_tick(super::blender_link::clock()) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.05)));
        }
    }

    /// Update in Linked files…: read block `id`'s file now and draw the block again from
    /// it. What that would lose is asked about first, unless `anyway`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn update_link_now(&mut self, id: BlockId, anyway: bool, now: f64) {
        self.link_review = None;
        if !self.may_follow_now() {
            self.set_status("Finish what is under way first".into(), true, now);
            return;
        }
        let news = look(self.link_asks(Some(id), true));
        self.use_link_news(news);
        let doc = &self.drawing.editor.doc;
        let Some(block) = doc.block(id) else {
            return;
        };
        let (name, file) = (
            block.name.clone(),
            block.link.as_ref().map_or("", |l| l.file_name()).to_owned(),
        );
        let seen = self.drawing.links.seen.entry(id).or_default();
        let (Some(sum), Some(contents)) = (seen.sum, seen.unread.take()) else {
            let said = match (&seen.found, &seen.problem) {
                (None, _) => format!("{file} can't be found: relink it"),
                (_, Some(problem)) => problem.clone(),
                _ => format!("{file} couldn't be read"),
            };
            self.set_status(said, true, now);
            return;
        };
        seen.tried = Some(sum);
        let how = if anyway { How::Anyway } else { How::Asked };
        match self.update_link(id, sum, &contents, &mut Read::new(), how) {
            Ok(Updated::Drawn) => {
                let said = format!("\u{201c}{name}\u{201d} is now as in {file}");
                self.set_status(said, false, now);
            }
            Ok(Updated::Same) => {
                let said = format!("\u{201c}{name}\u{201d} is already as in {file}");
                self.set_status(said, false, now);
            }
            Ok(Updated::Loses(lost)) => {
                self.link_problem(id, format!("Updating loses: {}", lost.join("; ")));
                self.link_review = Some(LinkReview {
                    of: self.drawing.id,
                    id,
                    lost,
                });
            }
            Err(e) => {
                self.link_problem(id, format!("{file} can't be used: {e}"));
                self.set_status(format!("Could not update from {file}: {e}"), true, now);
            }
        }
    }

    /// Relink…: the file picked for block `id` to follow from now on.
    pub(crate) fn relink(
        &mut self,
        id: BlockId,
        path: Option<&Path>,
        now: f64,
    ) -> Result<(), String> {
        let path = path.ok_or("the browser doesn't say where a file is")?;
        let doc = &self.drawing.editor.doc;
        if doc.block(id).is_none_or(|b| b.link.is_none()) {
            return Err("that block follows no file any more".into());
        }
        let seen = self.drawing.links.seen.entry(id).or_default();
        *seen = Seen {
            looked: true,
            found: Some(path.to_owned()),
            ..Seen::default()
        };
        #[cfg(not(target_arch = "wasm32"))]
        self.update_link_now(id, false, now);
        #[cfg(target_arch = "wasm32")]
        let _ = now;
        Ok(())
    }

    /// Unlink: block `id` follows no file from now on, and is a block like any other.
    pub(crate) fn unlink(&mut self, id: BlockId, now: f64) {
        let doc = &self.drawing.editor.doc;
        let Some(block) = doc.block(id) else {
            return;
        };
        let (name, file) = (
            block.name.clone(),
            block.link.as_ref().map_or("", |l| l.file_name()).to_owned(),
        );
        if self.drawing.editor.set_block_link(id, None) {
            self.drawing.links.seen.remove(&id);
            let said = format!(
                "\u{201c}{name}\u{201d} no longer follows {file}: it is a block of this \
                 drawing, to change here"
            );
            self.set_status(said, false, now);
        }
    }

    /// The drawing as its file should hold it: each link naming its file where it was last
    /// found, and from the folder the drawing is saved in.
    pub(crate) fn with_link_paths<'a>(
        &self,
        doc: std::borrow::Cow<'a, Document>,
    ) -> std::borrow::Cow<'a, Document> {
        let drawing = self.drawing.file.path.as_deref();
        let changed: Vec<(BlockId, drift_core::Block)> = doc
            .blocks()
            .filter_map(|(id, b)| {
                let link = b.link.as_ref()?;
                let found = self.drawing.links.found(id).map(Path::to_owned);
                let found = found.unwrap_or_else(|| PathBuf::from(&link.path));
                if !found.is_absolute() {
                    return None;
                }
                let now = link_at(link, &found, drawing, link.sum);
                (now != *link).then(|| {
                    let mut b = b.clone();
                    b.link = Some(now);
                    (id, b)
                })
            })
            .collect();
        if changed.is_empty() {
            return doc;
        }
        let mut doc = doc.into_owned();
        doc.begin();
        for (id, block) in changed {
            doc.set_block(id, block);
        }
        let _ = doc.commit("Links");
        std::borrow::Cow::Owned(doc)
    }

    /// Whether the drawing in front, just saved in another folder than `was`, should be
    /// written once more: its links were said from the old folder.
    pub(crate) fn links_said_from(&self, was: Option<&Path>) -> bool {
        let now = self.drawing.file.path.as_deref();
        let folder = |p: Option<&Path>| p.and_then(Path::parent).map(Path::to_owned);
        folder(was) != folder(now) && now.is_some() && self.has_links() && {
            let doc = &self.drawing.editor.doc;
            let said = self.with_link_paths(std::borrow::Cow::Borrowed(doc));
            let old = BlockLink::default();
            // (Against what the file just written says: the links as they were said from
            // the old folder.)
            doc.blocks().any(|(id, b)| {
                let Some(link) = &b.link else {
                    return false;
                };
                let found = self.drawing.links.found(id).map(Path::to_owned);
                let found = found.unwrap_or_else(|| PathBuf::from(&link.path));
                let before = link_at(link, &found, was, link.sum);
                said.block(id).and_then(|b| b.link.as_ref()).unwrap_or(&old) != &before
            })
        }
    }

    /// File → Linked files…: each block that follows a file, how the two stand, and what
    /// can be done about it.
    pub(crate) fn linked_files_window(&mut self, ctx: &egui::Context) {
        if !self.show_linked_files {
            return;
        }
        let now = ctx.input(|i| i.time);
        let dark = ctx.global_style().visuals.dark_mode;
        let linked = self.drawing.editor.linked_blocks();
        let review = self.link_review.clone().filter(|r| r.of == self.drawing.id);
        enum Act {
            Update(BlockId, bool),
            UpdateAll,
            Relink(BlockId),
            Open(PathBuf),
            Unlink(BlockId),
            Select(BlockId),
            Layer(BlockId, String, bool),
            NotNow,
            Link,
        }
        let (mut close, mut act) = (false, None);
        theme::dialog(ctx, "Linked files")
            .id(egui::Id::new("linked_files"))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                close = theme::dialog_title(ui, "Linked files", true);
                if linked.is_empty() {
                    theme::hint(
                        ui,
                        "No block of this drawing follows a file. Link a file\u{2026} places a \
                         drawing, or a block of one, that keeps to its file: when the file \
                         is saved again, its copies here change with it.",
                    );
                }
                let room = (ctx.content_rect().height() - 220.0).clamp(140.0, 480.0);
                theme::scroll(
                    ui,
                    egui::ScrollArea::vertical()
                        .max_height(room)
                        .auto_shrink([false, true]),
                    |ui| {
                        for (k, b) in linked.iter().enumerate() {
                            if k > 0 {
                                ui.separator();
                            }
                            let state = self.drawing.links.state(b.id, &b.link);
                            let found = self.drawing.links.found(b.id).map(Path::to_owned);
                            let place = found
                                .as_deref()
                                .map(|p| p.to_string_lossy().into_owned())
                                .unwrap_or_else(|| b.link.path.clone());
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&b.name).strong());
                                let color = match state {
                                    LinkState::UpToDate => theme::ok_color(dark),
                                    LinkState::Changed => theme::amber(dark),
                                    LinkState::Missing => theme::error_color(dark),
                                    _ => ui.visuals().weak_text_color(),
                                };
                                theme::pill(ui, state.label(), color);
                                let copies = match b.copies {
                                    0 => "no copies".to_owned(),
                                    1 => "1 copy".to_owned(),
                                    n => format!("{n} copies"),
                                };
                                ui.weak(copies);
                            });
                            let of = if b.link.block.is_empty() {
                                String::new()
                            } else {
                                format!("\u{201c}{}\u{201d} of ", b.link.block)
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("{of}{place}"))
                                        .size(theme::size::CAPTION)
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&place);
                            // The layers of the drawing it was made of, each to show or not.
                            let doc = &self.drawing.editor.doc;
                            let layers = doc
                                .block(b.id)
                                .filter(|block| block.has_layers())
                                .map(|block| block.layers.clone())
                                .unwrap_or_default();
                            if !layers.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.weak("Layers");
                                    for layer in &layers {
                                        let mut shown = layer.shown;
                                        let tick = ui
                                            .checkbox(&mut shown, layer.name.as_str())
                                            .on_hover_text(
                                                "Show what the file has on this layer in the \
                                                 block's copies, or leave it out",
                                            );
                                        if tick.changed() {
                                            act = Some(Act::Layer(b.id, layer.name.clone(), shown));
                                        }
                                    }
                                });
                            }
                            let asked = review.as_ref().filter(|r| r.id == b.id);
                            if let Some(r) = asked {
                                ui.label("Updating loses:");
                                for lost in &r.lost {
                                    ui.label(format!("\u{2022} {lost}"));
                                }
                            } else if let Some(problem) = self.drawing.links.problem(b.id) {
                                theme::hint(ui, problem);
                            } else if state == LinkState::Missing {
                                theme::hint(
                                    ui,
                                    "The block stays as it was last read. Relink it to where \
                                     the file is now.",
                                );
                            }
                            ui.horizontal(|ui| {
                                if asked.is_some() {
                                    if ui.button("Update anyway").clicked() {
                                        act = Some(Act::Update(b.id, true));
                                    }
                                    if ui.button("Not now").clicked() {
                                        act = Some(Act::NotNow);
                                    }
                                    return;
                                }
                                let can = found.is_some() && cfg!(not(target_arch = "wasm32"));
                                let update = ui
                                    .add_enabled(can, egui::Button::new("Update"))
                                    .on_hover_text(
                                        "Read the file now and draw the block again from it",
                                    );
                                if update.clicked() {
                                    act = Some(Act::Update(b.id, false));
                                }
                                let relink = ui
                                    .add_enabled(
                                        cfg!(not(target_arch = "wasm32")),
                                        egui::Button::new("Relink\u{2026}"),
                                    )
                                    .on_hover_text(
                                        "Follow another file, or this one where it is now",
                                    );
                                if relink.clicked() {
                                    act = Some(Act::Relink(b.id));
                                }
                                let open = ui
                                    .add_enabled(can, egui::Button::new("Open"))
                                    .on_hover_text("Open the file in a tab, to change it");
                                if let (true, Some(p)) = (open.clicked(), &found) {
                                    act = Some(Act::Open(p.clone()));
                                }
                                let pick = ui
                                    .add_enabled(b.copies > 0, egui::Button::new("Pick copies"))
                                    .on_hover_text("Pick its copies in the drawing");
                                if pick.clicked() {
                                    act = Some(Act::Select(b.id));
                                }
                                let unlink = ui.button("Unlink").on_hover_text(
                                    "Keep the block as it is and stop following the file \
                                     (as binding an XREF does)",
                                );
                                if unlink.clicked() {
                                    act = Some(Act::Unlink(b.id));
                                }
                            });
                        }
                    },
                );
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    let desktop = cfg!(not(target_arch = "wasm32"));
                    if ui
                        .add_enabled(desktop, egui::Button::new("Link a file\u{2026}"))
                        .clicked()
                    {
                        act = Some(Act::Link);
                    }
                    if !linked.is_empty()
                        && ui
                            .add_enabled(desktop, egui::Button::new("Update all"))
                            .clicked()
                    {
                        act = Some(Act::UpdateAll);
                    }
                });
            });
        match act {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Act::Update(id, anyway)) => self.update_link_now(id, anyway, now),
            #[cfg(not(target_arch = "wasm32"))]
            Some(Act::UpdateAll) => {
                for b in &linked {
                    self.update_link_now(b.id, false, now);
                    if self.link_review.is_some() {
                        break;
                    }
                }
            }
            #[cfg(target_arch = "wasm32")]
            Some(Act::Update(..) | Act::UpdateAll) => {}
            Some(Act::Relink(id)) => {
                let of = self.drawing.id;
                self.pick_file(super::document::Picking::Relink { of, id });
            }
            Some(Act::Open(path)) => self.files.open_path(&path),
            Some(Act::Unlink(id)) => {
                self.link_review = None;
                self.unlink(id, now);
            }
            Some(Act::Select(id)) => self.drawing.editor.select_copies(id),
            Some(Act::Layer(id, name, shown)) => {
                self.drawing.editor.show_block_layer(id, &name, shown);
            }
            Some(Act::NotNow) => self.link_review = None,
            Some(Act::Link) => self.pick_file(super::document::Picking::Linked),
            None => {}
        }
        if close {
            self.show_linked_files = false;
            self.link_review = None;
        }
    }
}
