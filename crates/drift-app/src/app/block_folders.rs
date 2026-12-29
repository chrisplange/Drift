//! Library folders (#775): folders of `.drift`, `.dwg` and `.dxf` drawings the Blocks tab
//! lists as blocks to place, beside the built-in library. They are read on a thread of
//! their own, a file at a time, and a file again only once it has changed; what is kept of
//! each is its thumbnails and names. Clicking one reads the file afresh.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::SystemTime;

use drift_core::BlockItem;
use drift_edit::block_files::BlockFile;

use super::block_files_ui::{holds_blocks, read_blocks};
use super::blocks_ui::{Tile, picked_type, thumbnail, tile_list, type_items, type_menu};
use super::import_ui::{CAD, is_one_of};
use crate::app::document::FolderFor;
use crate::*;

/// The library folders, one path per line.
const KEY_FOLDERS: &str = "drift.block_folders";
/// Whether the Blocks tab shows the built-in library ("1" or "0").
const KEY_BUILT_IN: &str = "drift.built_in_blocks";

/// How far down a library folder's own folders are read.
const DEEPEST: usize = 8;
/// The most files listed of one folder: more than this is somebody's whole disk.
const MOST_FILES: usize = 2000;
/// Files larger than this aren't read for the list (Insert block from file… takes them).
const LARGEST: u64 = 40 * 1024 * 1024;
/// What tells that a file has changed.
type Stamp = (u64, Option<SystemTime>);

/// A file found in a library folder.
#[derive(Clone, Debug, PartialEq)]
struct Found {
    path: PathBuf,
    /// Its name, without the extension.
    name: String,
    /// The folders it is in, below the library folder ("Doors / Sliding", "" for none).
    category: String,
    stamp: Stamp,
}

/// What a library folder has.
#[derive(Clone, Debug, Default)]
struct Listing {
    files: Vec<Found>,
    /// Why it (or part of it) couldn't be listed.
    problem: Option<String>,
}

/// What a file is shown as.
struct Shown {
    /// The block a click places.
    block: String,
    looks: Vec<Look>,
    /// It has more than one thing to place.
    several: bool,
}

/// A thumbnail: a block's type, or the block when it has none.
struct Look {
    ty: Option<String>,
    items: Vec<BlockItem>,
}

/// What the reading thread sends.
enum News {
    Listed(Vec<(PathBuf, Listing)>),
    Read(PathBuf, Stamp, Result<Arc<Shown>, String>),
}

pub(crate) struct BlockFolders {
    pub folders: Vec<PathBuf>,
    /// The Blocks tab shows Drift's built-in library too.
    pub built_in: bool,
    listings: HashMap<PathBuf, Listing>,
    read: HashMap<PathBuf, (Stamp, Result<Arc<Shown>, String>)>,
    reading: Option<Receiver<News>>,
    /// The folders are to be read again when next shown.
    stale: bool,
    /// All that the Blocks tab shows, if one is picked: a folder, or a category of it.
    only: Option<FolderPick>,
}

/// A library folder to show in the Blocks tab, or one of its categories (`""`: its files in
/// no folder inside it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderPick {
    folder: PathBuf,
    category: Option<String>,
}

impl FolderPick {
    /// How the panel's picker names it.
    pub(crate) fn label(&self) -> String {
        let title = title(&self.folder);
        match self.category.as_deref() {
            None => title,
            Some("") => format!("{title} / Not in a folder"),
            Some(c) => format!("{title} / {c}"),
        }
    }
}

/// What a library folder is called: its own name.
fn title(folder: &Path) -> String {
    let title = drift_platform::file_name(folder);
    if title.is_empty() {
        folder.to_string_lossy().into_owned()
    } else {
        title
    }
}

impl Default for BlockFolders {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            built_in: true,
            listings: HashMap::new(),
            read: HashMap::new(),
            reading: None,
            stale: true,
            only: None,
        }
    }
}

/// The files of blocks in `folder` and the folders below it, by category and name.
fn list(folder: &Path) -> Listing {
    let mut out = Listing::default();
    let mut below = vec![(folder.to_owned(), String::new(), 0)];
    while let Some((dir, category, depth)) = below.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                let what = if depth == 0 {
                    "This folder"
                } else {
                    category.as_str()
                };
                out.problem = Some(format!("{what} can't be read: {e}"));
                continue;
            }
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().into_owned();
            // (A link to a folder isn't followed: it may lead back up.)
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if file_name.starts_with('.') {
                continue;
            }
            if kind.is_dir() {
                if depth < DEEPEST {
                    let category = if category.is_empty() {
                        file_name
                    } else {
                        format!("{category} / {file_name}")
                    };
                    below.push((entry.path(), category, depth + 1));
                }
                continue;
            }
            if !holds_blocks(&file_name) {
                continue;
            }
            let path = entry.path();
            // (Of what a link leads to.)
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            if out.files.len() == MOST_FILES {
                out.problem = Some(format!("Only {MOST_FILES} of its files are shown"));
                below.clear();
                break;
            }
            out.files.push(Found {
                name: path
                    .file_stem()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
                path,
                category: category.clone(),
                stamp: (meta.len(), meta.modified().ok()),
            });
        }
    }
    out.files.sort_by_cached_key(|f| {
        (
            f.category.to_lowercase(),
            f.name.to_lowercase(),
            f.path.clone(),
        )
    });
    out
}

fn shown(file: &BlockFile) -> Result<Shown, String> {
    let first = file.blocks.first().ok_or("it has no blocks")?;
    let types = first.block.types();
    let look = |ty: Option<&str>, set: u32| Look {
        ty: ty.map(str::to_owned),
        items: thumbnail(first.block.drawn(set).0),
    };
    // What the file shows, then its types (one of which that may be).
    let shows_a_type = types.iter().any(|(id, _)| *id == first.set);
    let looks = (!shows_a_type)
        .then(|| look(None, first.set))
        .into_iter()
        .chain(types.iter().map(|(id, t)| look(Some(&t.name), *id)))
        .collect();
    Ok(Shown {
        block: first.block.name.clone(),
        looks,
        several: file.blocks.len() > 1,
    })
}

/// A library file's blocks, read now.
fn read_file(path: &Path, units: drift_core::Units) -> Result<BlockFile, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    read_blocks(&drift_platform::file_name(path), &bytes, units)
}

/// The reading thread: list `folders`, then read each file not in `known` as it is now.
fn read_all(
    folders: &[PathBuf],
    known: &HashMap<PathBuf, Stamp>,
    units: drift_core::Units,
    news: &Sender<News>,
    wake: &dyn Fn(),
) {
    let listed: Vec<(PathBuf, Listing)> = folders.iter().map(|f| (f.clone(), list(f))).collect();
    let mut to_read: Vec<(PathBuf, Stamp)> = Vec::new();
    for found in listed.iter().flat_map(|(_, l)| &l.files) {
        if known.get(&found.path) != Some(&found.stamp)
            && !to_read.iter().any(|(p, _)| *p == found.path)
        {
            to_read.push((found.path.clone(), found.stamp));
        }
    }
    if news.send(News::Listed(listed)).is_err() {
        return;
    }
    wake();
    for (path, stamp) in to_read {
        let read = if stamp.0 > LARGEST {
            Err("it is too large to show here: use Insert block from file…".into())
        } else {
            read_file(&path, units)
                .and_then(|f| shown(&f))
                .map(Arc::new)
        };
        // (Nobody is listening: the folders changed, and another thread is reading them.)
        if news.send(News::Read(path, stamp, read)).is_err() {
            return;
        }
        wake();
    }
}

impl BlockFolders {
    pub(crate) fn load(&mut self, storage: &dyn eframe::Storage) {
        if let Some(folders) = storage.get_string(KEY_FOLDERS) {
            self.folders = folders
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(PathBuf::from)
                .collect();
        }
        if let Some(on) = storage.get_string(KEY_BUILT_IN) {
            self.built_in = on != "0";
        }
        self.stale = true;
    }

    pub(crate) fn save(&self, storage: &mut dyn eframe::Storage) {
        let folders: Vec<_> = self.folders.iter().map(|p| p.to_string_lossy()).collect();
        storage.set_string(KEY_FOLDERS, folders.join("\n"));
        storage.set_string(KEY_BUILT_IN, if self.built_in { "1" } else { "0" }.into());
    }

    /// One more library folder.
    pub(crate) fn add(&mut self, folder: PathBuf) {
        if !self.folders.contains(&folder) {
            self.folders.push(folder);
            self.rescan();
        }
    }

    /// What the Blocks tab's picker offers: each folder, and its categories if it has more
    /// than one.
    pub(crate) fn picks(&self) -> Vec<FolderPick> {
        let mut picks = Vec::new();
        for folder in &self.folders {
            let pick = |category| FolderPick {
                folder: folder.clone(),
                category,
            };
            picks.push(pick(None));
            let categories = self.categories(folder);
            if categories.len() > 1 {
                picks.extend(categories.iter().map(|c| pick(Some((*c).to_owned()))));
            }
        }
        picks
    }

    /// The categories of a folder's files.
    fn categories(&self, folder: &Path) -> BTreeSet<&str> {
        let files = self.listings.get(folder).map(|l| &l.files[..]);
        let files = files.unwrap_or_default().iter();
        files.map(|f| f.category.as_str()).collect()
    }

    /// The folder or category of one that is all the Blocks tab shows, if one is picked and
    /// is still there.
    pub(crate) fn only(&self) -> Option<&FolderPick> {
        self.only.as_ref().filter(|p| {
            self.folders.contains(&p.folder)
                && (p.category.as_deref()).is_none_or(|c| self.categories(&p.folder).contains(c))
        })
    }

    pub(crate) fn show_only(&mut self, pick: Option<FolderPick>) {
        self.only = pick;
    }

    /// Look at the folders again: files may have come, gone or changed.
    pub(crate) fn rescan(&mut self) {
        self.stale = true;
    }

    /// Take what the reading thread has sent, and start one if the folders are to be read.
    fn tick(&mut self, ctx: &egui::Context, units: drift_core::Units) {
        if std::mem::take(&mut self.stale) {
            self.reading = None;
            if self.folders.is_empty() {
                self.listings.clear();
                self.read.clear();
                return;
            }
            let (news, reading) = channel();
            let folders = self.folders.clone();
            let known = self
                .read
                .iter()
                .map(|(p, (stamp, _))| (p.clone(), *stamp))
                .collect();
            let wake = ctx.clone();
            std::thread::spawn(move || {
                read_all(&folders, &known, units, &news, &|| wake.request_repaint());
            });
            self.reading = Some(reading);
        }
        while let Some(reading) = &self.reading {
            match reading.try_recv() {
                Ok(News::Listed(listed)) => {
                    self.listings = listed.into_iter().collect();
                    let there: std::collections::HashSet<&PathBuf> = self
                        .listings
                        .values()
                        .flat_map(|l| l.files.iter().map(|f| &f.path))
                        .collect();
                    self.read.retain(|p, _| there.contains(p));
                }
                Ok(News::Read(path, stamp, read)) => {
                    if let Err(e) = &read {
                        log::warn!("{} left out: {e}", drift_platform::file_name(&path));
                    }
                    self.read.insert(path, (stamp, read));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.reading = None,
            }
        }
    }

    /// Whether the folders are still being read (tests wait for it).
    #[cfg(test)]
    pub(crate) fn busy(&self) -> bool {
        self.stale || self.reading.is_some()
    }
}

/// What was asked of a tile.
enum Asked {
    Place(Option<String>),
    Choose,
    Open,
}

impl DriftApp {
    /// The Blocks tab's library folders: a section each, its folders as categories.
    pub(crate) fn block_folders_sections(&mut self, ui: &mut egui::Ui, search: &str, now: f64) {
        // (Back from a file manager, perhaps with a file more.)
        if ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        }) {
            self.block_folders.rescan();
        }
        let units = self.drawing.editor.doc.units();
        self.block_folders.tick(ui.ctx(), units);
        let mut asked = None;
        // (A search is of every folder.)
        let only = self.block_folders.only().filter(|_| search.is_empty());
        let only = only.cloned();
        for folder in self.block_folders.folders.clone() {
            if only.as_ref().is_some_and(|p| p.folder != folder) {
                continue;
            }
            let category = only.as_ref().and_then(|p| p.category.as_deref());
            theme::fold(ui, ("block_folder", &folder), &title(&folder), true, |ui| {
                if let Some(a) = self.block_folder(ui, &folder, category, search) {
                    asked = Some(a);
                }
            });
        }
        if let Some((path, what)) = asked {
            self.use_library_file(&path, what, now);
        }
    }

    /// One library folder's files, or those of a `category`.
    fn block_folder(
        &mut self,
        ui: &mut egui::Ui,
        folder: &Path,
        only: Option<&str>,
        search: &str,
    ) -> Option<(PathBuf, Asked)> {
        let state = &mut self.block_folders;
        let Some(listing) = state.listings.get(folder) else {
            theme::hint(ui, "Reading…");
            return None;
        };
        // The files that match, by category.
        let words: Vec<String> = search
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let title = drift_platform::file_name(folder);
        type Row<'a> = (&'a Found, &'a Arc<Shown>, Vec<&'a Look>);
        let mut by_category: BTreeMap<&str, Vec<Row<'_>>> = BTreeMap::new();
        let (mut waiting, mut blocks) = (0, 0);
        let mut bad: Vec<String> = Vec::new();
        for f in &listing.files {
            let shown = match state.read.get(&f.path) {
                None => {
                    waiting += 1;
                    continue;
                }
                Some((_, Err(e))) => {
                    bad.push(format!("{}: {e}", drift_platform::file_name(&f.path)));
                    continue;
                }
                Some((_, Ok(shown))) => shown,
            };
            if search.is_empty() && only.is_some_and(|c| c != f.category) {
                continue;
            }
            // (Its types that match, on one tile.)
            let looks: Vec<&Look> = shown
                .looks
                .iter()
                .filter(|look| {
                    let ty = look.ty.as_deref().unwrap_or_default();
                    let hay = format!("{} {} {ty} {} {title}", f.name, shown.block, f.category)
                        .to_lowercase();
                    words.iter().all(|w| hay.contains(w))
                })
                .collect();
            if !looks.is_empty() {
                by_category
                    .entry(&f.category)
                    .or_default()
                    .push((f, shown, looks));
                blocks += 1;
            }
        }
        let mut refresh = false;
        ui.horizontal(|ui| {
            ui.set_min_height(theme::ROW_HEIGHT);
            let count = format!("{blocks} {}", if blocks == 1 { "block" } else { "blocks" });
            theme::hint(
                ui,
                &if waiting > 0 {
                    format!("{count} · reading {waiting} more…")
                } else if search.is_empty() {
                    count
                } else {
                    format!("{blocks} found")
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                refresh = ui
                    .small_button("Refresh")
                    .on_hover_text("Look for files added to the folder or changed")
                    .clicked();
            });
        });
        if let Some(problem) = &listing.problem {
            theme::hint(ui, problem);
        }
        if !bad.is_empty() {
            let more = bad.len().saturating_sub(12);
            bad.truncate(12);
            if more > 0 {
                bad.push(format!("and {more} more"));
            }
            let n = bad.len() + more - usize::from(more > 0);
            theme::hint(
                ui,
                &format!(
                    "{n} {} left out: hover to see why",
                    if n == 1 { "file is" } else { "files are" }
                ),
            )
            .on_hover_text(bad.join("\n"));
        }
        let mut asked = None;
        let mut remember = None;
        for (category, files) in &by_category {
            if !category.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(*category)
                        .size(theme::size::CAPTION)
                        .family(theme::bold())
                        .color(ui.visuals().weak_text_color()),
                );
            }
            // Each file's types, and the one a click places: the last picked on its tile,
            // else its first.
            let types: Vec<(Vec<&str>, usize)> = files
                .iter()
                .map(|(f, _, looks)| {
                    let types: Vec<&str> = looks
                        .iter()
                        .map(|look| look.ty.as_deref().unwrap_or("No type"))
                        .collect();
                    let current = picked_type(&self.block_picks, &f.path.to_string_lossy(), || {
                        types.iter().copied()
                    });
                    (types, current)
                })
                .collect();
            // (Named as the file: a block's own name may be another.)
            let captions: Vec<String> = files
                .iter()
                .map(|(f, _, looks)| match &looks[..] {
                    [Look { ty: Some(ty), .. }] => format!("{} · {ty}", f.name),
                    _ => f.name.clone(),
                })
                .collect();
            let tiles: Vec<Tile<'_>> = files
                .iter()
                .zip(&captions)
                .zip(&types)
                .map(|(((_, _, looks), caption), (types, current))| Tile {
                    name: caption,
                    items: &looks[*current].items,
                    caption,
                    outlined: false,
                    ty: (types.len() > 1).then(|| types[*current]),
                })
                .collect();
            tile_list(ui, &tiles, self.block_tiles, |i, response, button| {
                let ((f, shown, looks), (types, current)) = (&files[i], &types[i]);
                let mut ask = |what| asked = Some((f.path.clone(), what));
                let place = || Asked::Place(looks[*current].ty.clone());
                let mut picked = type_menu(button.as_ref(), types, *current);
                if response.clicked() {
                    ask(place());
                }
                response.context_menu(|ui| {
                    if ui.button("Place").clicked() {
                        ask(place());
                    }
                    if types.len() > 1 {
                        ui.menu_button("Place type", |ui| {
                            picked = picked.or(type_items(ui, types, *current));
                        });
                    }
                    if shown.several && ui.button("Choose a block in it…").clicked() {
                        ask(Asked::Choose);
                    }
                    if ui.button("Open the drawing").clicked() {
                        ask(Asked::Open);
                    }
                });
                if let Some(i) = picked {
                    ask(Asked::Place(looks[i].ty.clone()));
                    let path = f.path.to_string_lossy().into_owned();
                    remember = Some((path, types[i].to_owned()));
                }
                response.on_hover_text(format!(
                    "{}\nClick to place copies; right-click for more",
                    f.path.display()
                ));
            });
        }
        self.block_picks.extend(remember);
        if refresh {
            state.rescan();
        }
        asked
    }

    /// Do what was asked of a library folder's file, reading it as it is now.
    fn use_library_file(&mut self, path: &Path, what: Asked, now: f64) {
        if matches!(what, Asked::Open) {
            self.open_file(path.to_owned());
            return;
        }
        let name = drift_platform::file_name(path);
        let units = self.drawing.editor.doc.units();
        // (Which part of a CAD drawing is asked in the import dialog, as for any other.)
        let cad = is_one_of(&name, &CAD);
        let done = if cad && matches!(what, Asked::Choose) {
            let bytes = std::fs::read(path).map_err(|e| e.to_string());
            bytes.and_then(|bytes| self.use_block_file(&name, Some(path), &bytes, now))
        } else {
            read_file(path, units).and_then(|file| self.use_read_file(&name, file, what, now))
        };
        if let Err(e) = done {
            self.set_status(format!("Could not use {name}: {e}"), true, now);
            self.block_folders.rescan();
        }
    }

    /// Place a library folder's `file`, or ask which of its blocks to.
    fn use_read_file(
        &mut self,
        name: &str,
        file: BlockFile,
        what: Asked,
        now: f64,
    ) -> Result<(), String> {
        match what {
            Asked::Place(ty) => self.insert_from(&file, 0, ty.as_deref(), None, now),
            _ => {
                self.insert_block = Some(super::block_files_ui::InsertBlock {
                    name: name.to_owned(),
                    file,
                    link: None,
                });
                Ok(())
            }
        }
    }

    /// Preferences → Blocks: the library folders, and the built-in library.
    pub(crate) fn block_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Library folders");
        ui.label(
            egui::RichText::new(
                "The Blocks panel lists every Drift, DWG and DXF drawing in these folders as \
                 a block to place. The folders inside them are its categories.",
            )
            .weak(),
        );
        ui.add_space(4.0);
        let mut remove = None;
        for (i, folder) in self.block_folders.folders.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = ui
                        .button("Remove")
                        .on_hover_text("Stop listing the folder; its files stay");
                    if button.clicked() {
                        remove = Some(i);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let path = folder.to_string_lossy();
                        ui.add(egui::Label::new(path.as_ref()).truncate());
                        if !folder.is_dir() {
                            theme::hint(ui, "Not found");
                        }
                    });
                });
            });
        }
        if self.block_folders.folders.is_empty() {
            theme::hint(ui, "None yet.");
        }
        if let Some(i) = remove {
            self.block_folders.folders.remove(i);
            self.block_folders.rescan();
        }
        ui.add_space(4.0);
        if ui.button("Add folder…").clicked() {
            self.pick_folder(FolderFor::Blocks);
        }
        theme::section(ui, "Built-in library");
        theme::checkbox(
            ui,
            &mut self.block_folders.built_in,
            "Show it in the Blocks panel",
        )
        .on_hover_text("Off: only your library folders and the drawing's own blocks");
        ui.add_space(4.0);
        if ui
            .button("Export library…")
            .on_hover_text(
                "Write its blocks to a folder, a file for each: to change them, or to use the \
                 folder as a library folder",
            )
            .clicked()
        {
            self.pick_folder(FolderFor::Library);
        }
    }
}
