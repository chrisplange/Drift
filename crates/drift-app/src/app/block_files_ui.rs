//! Blocks to and from files (#775): Save block as…, Insert block from file…, Replace block
//! from file… (#872), and the built-in library written to a folder. What is in the files is `drift_edit::block_files`.

use drift_core::BlockId;
use drift_edit::block_files::{self, BlockFile, BlockReplacement, Placing};

use super::blocks_ui::{Tile, tile_rows};
use super::import_ui::{CAD, ImportAs, MODELS, SKETCH, is_one_of, joined};
use crate::output::CadFormat;
use crate::*;

/// What Insert block from file… takes.
/// (A 3D model, OBJ or STL, comes in as its plan, front and side to choose from.)
pub(crate) const BLOCK_FILE: FileType = FileType {
    name: "Drift, DWG or DXF drawing, or 3D model",
    extensions: &joined::<5>(&[&SKETCH, &CAD, &MODELS]),
};

/// The folder Export block library… makes in the one picked.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const LIBRARY_FOLDER: &str = "Drift library";

/// Whether a file called `name` can come in as a block: those of a library folder that are
/// shown.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn holds_blocks(name: &str) -> bool {
    is_one_of(name, BLOCK_FILE.extensions)
}

/// What a block is saved as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BlockFormat {
    /// A Drift drawing: everything the block has.
    #[default]
    Drift,
    /// A CAD drawing: its shape.
    Cad(CadFormat),
}

impl BlockFormat {
    pub(crate) const ALL: [BlockFormat; 4] = [
        BlockFormat::Drift,
        BlockFormat::Cad(CadFormat::Dwg),
        BlockFormat::Cad(CadFormat::Dxf),
        BlockFormat::Cad(CadFormat::DxfR12),
    ];

    /// Whether this build writes it.
    fn offered(self) -> bool {
        cfg!(feature = "dwg")
            || matches!(
                self,
                BlockFormat::Drift | BlockFormat::Cad(CadFormat::DxfR12)
            )
    }

    fn label(self) -> &'static str {
        match self {
            BlockFormat::Drift => "Drift drawing",
            BlockFormat::Cad(f) => f.label(),
        }
    }

    fn file_type(self) -> FileType {
        match self {
            BlockFormat::Drift => DRIFT_FILE,
            BlockFormat::Cad(CadFormat::Dwg) => crate::app::sheets_ui::DWG_FILE,
            BlockFormat::Cad(_) => crate::app::sheets_ui::DXF_FILE,
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            BlockFormat::Drift => drift_io::EXTENSION,
            BlockFormat::Cad(f) => f.extension(),
        }
    }
}

/// A block about to be saved to a file, its copy there showing `set`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SaveBlock {
    pub block: BlockId,
    pub set: u32,
}

/// The parts of a file as tiles to choose from, no higher than `room`: the one clicked. The
/// room for a scroll bar is kept whether there is one or not, so nothing moves for it.
pub(crate) fn part_tiles(ui: &mut egui::Ui, tiles: &[Tile<'_>], room: f32) -> Option<usize> {
    const BAR: f32 = 12.0;
    let mut chosen = None;
    let width = ui.available_width() - BAR;
    egui::ScrollArea::vertical()
        .id_salt("part_tiles")
        .max_height(room)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_max_width(width);
            tile_rows(ui, tiles, 88.0, |i, response| {
                if response.clicked() {
                    chosen = Some(i);
                }
            });
        });
    chosen
}

/// A sketch, or a 3D model, with more than one thing to place: which is being chosen. (A CAD
/// drawing's is, in the import dialog.)
pub(crate) struct InsertBlock {
    /// The file's name.
    pub name: String,
    pub file: BlockFile,
    /// The file the block placed is to follow (Link a file…).
    pub link: Option<crate::app::linked_files::LinkFrom>,
}

/// `block` of `doc` as a file in `format`, its copy there showing `set`.
pub(crate) fn block_bytes(
    doc: &Document,
    block: BlockId,
    set: u32,
    format: BlockFormat,
    painter: &egui::Painter,
) -> Result<Vec<u8>, String> {
    let file =
        block_files::block_drawing(doc, block, set).ok_or("the drawing has no such block")?;
    match format {
        BlockFormat::Drift => {
            // (Such a file couldn't be opened again.)
            if file.first_non_finite().is_some() {
                return Err("it has a position that isn't a number".into());
            }
            Ok(drift_text(&file).into_bytes())
        }
        BlockFormat::Cad(format) => {
            let mut patterns = drift_edit::fills::PatternLibrary::default();
            patterns.update(file.custom_patterns());
            crate::output::cad_file(&mut Editor::new(file), &patterns, painter, format)
        }
    }
}

/// `doc` as a `.drift` file's text.
fn drift_text(doc: &Document) -> String {
    let meta = Metadata {
        generator: Some(format!("Drift {}", drift_platform::VERSION)),
        ..Metadata::default()
    };
    drift_io::save(doc, &meta)
}

/// A block's copies and symbols on sheets, in words: "3 copies and 1 symbol on a sheet"; one
/// of either alone, "copy".
fn shown_as(copies: usize, symbols: usize) -> String {
    let count = |n: usize, one: &str, more: &str| match n {
        0 => None,
        1 if copies + symbols == 1 => Some(one.to_owned()),
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {more}")),
    };
    let copies = count(copies, "copy", "copies");
    let symbols = count(symbols, "symbol on a sheet", "symbols on sheets");
    let all: Vec<String> = copies.into_iter().chain(symbols).collect();
    all.join(" and ")
}

/// "Its 3 copies stay where they are".
fn in_place(copies: usize, symbols: usize) -> String {
    let shown = shown_as(copies, symbols);
    match copies + symbols {
        0 => "It has no copies".into(),
        1 => format!("Its {shown} stays where it is"),
        _ => format!("Its {shown} stay where they are"),
    }
}

/// What to say of the copies of a block whose new version may be drawn somewhere else.
fn placed_as_is(copies: usize, symbols: usize) -> String {
    let follow = if copies + symbols == 1 {
        "follows"
    } else {
        "follow"
    };
    format!("its {} {follow}", shown_as(copies, symbols))
}

/// Ask where a block's new version goes, with how much of it lies on the old one either way.
fn placing_choice(
    ui: &mut egui::Ui,
    choice: block_files::PlacingChoice,
    placing: &mut Option<Placing>,
) {
    ui.label(
        "The base point may have been moved, and Drift can't tell for sure where the old \
         version lies in the new one. Put it:",
    );
    ui.add_space(4.0);
    let mut chosen = choice.placing;
    for (to, label, n) in [
        (
            Placing::ByBasePoint,
            "At the file's base point",
            choice.by_base_point,
        ),
        (Placing::ByShape, "On the old shape", choice.by_shape),
    ] {
        theme::radio_value(ui, &mut chosen, to, label);
        ui.indent(label, |ui| {
            let of = choice.curves;
            let said = format!("{n} of its {of} curves lie where the old version has one");
            ui.label(egui::RichText::new(said).small().weak());
        });
    }
    if chosen != choice.placing {
        *placing = Some(chosen);
    }
}

/// The blocks of a file called `name`, a bug in reading it being an error like any other.
pub(crate) fn read_blocks(
    name: &str,
    contents: &[u8],
    units: drift_core::Units,
) -> Result<BlockFile, String> {
    crate::app::import_ui::reading(|| BlockFile::read(name, contents, units))
}

/// The Replace block from file… dialog: which of the file's blocks takes the place of the
/// drawing's, and what is lost by it.
pub(crate) struct ReplaceBlock {
    id: BlockId,
    /// The file's name.
    name: String,
    file: BlockFile,
    /// Which of its blocks.
    which: usize,
    /// Where it goes, once chosen.
    placing: Option<Placing>,
    plan: Result<BlockReplacement, String>,
    /// What the plan was worked out on: the drawing, its revision, and whether a block was
    /// open for editing.
    of: (u64, u64, bool),
}

impl DriftApp {
    /// Replace block from file…, for the picked copies' block.
    pub(crate) fn start_replace_picked_block(&mut self, now: f64) {
        let picked = self.drawing.editor.picked_instances();
        let Some((_, first)) = picked.first() else {
            return;
        };
        if picked.iter().any(|(_, i)| i.block != first.block) {
            self.set_status("Pick copies of one block to replace it".into(), true, now);
            return;
        }
        self.start_replace_block(first.block);
    }

    /// Pick a file with a newer version of `id`.
    pub(crate) fn start_replace_block(&mut self, id: BlockId) {
        // (A block that follows a file gets its newer versions from that file.)
        let doc = &self.drawing.editor.doc;
        if let Some(link) = doc.block(id).and_then(|b| b.link.as_ref()) {
            self.status_error_next = Some(format!(
                "This block follows {}: update or relink it in File \u{2192} Linked \
                 files\u{2026}",
                link.file_name()
            ));
            return;
        }
        let of = self.drawing.id;
        self.pick_file(crate::app::document::Picking::BlockVersion { of, id });
    }

    /// A file picked for a newer version of block `id`: it takes the block's place at once
    /// when it holds one block and nothing is lost by it, and asks otherwise.
    pub(crate) fn read_block_version(
        &mut self,
        id: BlockId,
        name: &str,
        contents: &[u8],
        now: f64,
    ) -> Result<(), String> {
        let doc = &self.drawing.editor.doc;
        let file = read_blocks(name, contents, doc.units())?;
        let which = file.version_of(doc.block(id).ok_or("that block is gone")?);
        let mut ask = ReplaceBlock {
            id,
            name: name.to_owned(),
            file,
            which,
            placing: None,
            plan: Err(String::new()),
            of: self.plan_state(),
        };
        ask.plan = self.plan_block_version(&ask);
        if ask.file.blocks.len() == 1 {
            let plan = ask.plan.clone()?;
            if plan.lost.is_empty() && plan.choice.is_none() {
                return self.replace_block_with(&plan, name, now);
            }
        }
        self.replace_block = Some(ask);
        Ok(())
    }

    fn plan_state(&self) -> (u64, u64, bool) {
        let ed = &self.drawing.editor;
        (self.drawing.id, ed.doc.revision(), ed.block_edit.is_some())
    }

    fn plan_block_version(&self, ask: &ReplaceBlock) -> Result<BlockReplacement, String> {
        let block = ask.file.blocks.get(ask.which);
        let block = block.ok_or("it has no such block")?;
        crate::app::import_ui::reading(|| {
            let ed = &self.drawing.editor;
            ed.plan_block_replacement(ask.id, block, ask.placing)
        })
    }

    fn replace_block_with(
        &mut self,
        plan: &BlockReplacement,
        file: &str,
        now: f64,
    ) -> Result<(), String> {
        let changed = self.drawing.editor.replace_block_from_file(plan)?;
        let doc = &self.drawing.editor.doc;
        let name = doc.block(plan.id).map_or("", |b| b.name.as_str());
        let said = if changed {
            format!(
                "\u{201c}{name}\u{201d} is now as in {file}: {}",
                if plan.choice.is_some() {
                    placed_as_is(plan.copies, plan.symbols)
                } else {
                    in_place(plan.copies, plan.symbols)
                }
            )
        } else {
            format!("\u{201c}{name}\u{201d} is already as in {file}")
        };
        self.set_status(said, false, now);
        Ok(())
    }

    /// What replacing a block comes to, before it is done.
    pub(crate) fn replace_block_window(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.replace_block.take() else {
            return;
        };
        let Some(block) = self.drawing.editor.doc.block(ask.id) else {
            // (Undone, or another drawing's.)
            return;
        };
        let title = format!("Replace {}", block.name);
        // (Something else was changed meanwhile.)
        let now = self.plan_state();
        if ask.of.0 != now.0 {
            // (Another drawing is in front: its blocks are others.)
            return;
        }
        if ask.of != now {
            ask.plan = self.plan_block_version(&ask);
            ask.of = now;
        }
        let dark = ctx.global_style().visuals.dark_mode;
        let (mut close, mut go, mut which) = (false, false, ask.which);
        let mut placing = ask.placing;
        theme::dialog(ctx, "Replace block")
            .id(egui::Id::new("replace_block"))
            .show(ctx, |ui| {
                ui.set_width(400.0);
                close = theme::dialog_title(ui, &title, true);
                let file = &ask.file;
                let of = |k: usize| match file.blocks.get(k) {
                    _ if file.whole && k == 0 => "Whole drawing",
                    Some(b) => b.block.name.as_str(),
                    None => "",
                };
                if file.blocks.len() > 1 {
                    ui.label(format!("With, from {}:", ask.name));
                    egui::ComboBox::from_id_salt("replace_block_with")
                        .icon(theme::combo_icon)
                        .width(ui.available_width())
                        .truncate()
                        .selected_text(of(which))
                        .show_ui(ui, |ui| {
                            for k in 0..file.blocks.len() {
                                ui.selectable_value(&mut which, k, of(k));
                            }
                        });
                } else {
                    ui.label(format!("With {}.", ask.name));
                }
                ui.add_space(6.0);
                match &ask.plan {
                    Ok(plan) => {
                        if let Some(choice) = plan.choice {
                            placing_choice(ui, choice, &mut placing);
                        } else {
                            ui.label(format!("{}.", in_place(plan.copies, plan.symbols)));
                        }
                        if plan.lost.is_empty() {
                            ui.label("Nothing is lost.");
                        } else {
                            ui.add_space(4.0);
                            ui.label("This is lost:");
                            for what in &plan.lost {
                                ui.label(format!("• {what}"));
                            }
                        }
                    }
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, format!("It can't: {e}"));
                    }
                }
                if file.whole && which == 0 && !file.left_out.is_empty() {
                    ui.add_space(4.0);
                    theme::hint(
                        ui,
                        &format!("The whole drawing leaves out {}.", file.left_out.join(", ")),
                    );
                }
                theme::dialog_buttons(ui, |ui| {
                    let settled = which == ask.which && placing == ask.placing;
                    ui.add_enabled_ui(ask.plan.is_ok() && settled, |ui| {
                        if ui.add(theme::primary_button("Replace", dark)).clicked() {
                            go = true;
                        }
                    });
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if go && let Ok(plan) = &ask.plan {
            let now = ctx.input(|i| i.time);
            if let Err(e) = self.replace_block_with(plan, &ask.name, now) {
                self.set_status(format!("Could not use {}: {e}", ask.name), true, now);
            }
        } else if !close {
            if which != ask.which || placing != ask.placing {
                // (Where one block goes says nothing of another.)
                ask.placing = placing.filter(|_| which == ask.which);
                ask.which = which;
                ask.plan = self.plan_block_version(&ask);
                ctx.request_repaint();
            }
            self.replace_block = Some(ask);
        }
    }

    /// Save block as…, for the picked copy: its block, showing what that copy does.
    pub(crate) fn start_save_picked_block(&mut self) {
        if let Some(&(_, copy)) = self.drawing.editor.picked_instances().first() {
            self.start_save_block(copy.block, copy.set);
        }
    }

    /// Save block as…: first the dialog choosing the format.
    pub(crate) fn start_save_block(&mut self, block: BlockId, set: u32) {
        self.save_block = Some(SaveBlock { block, set });
    }

    /// The Save block as… dialog: which format, then the file.
    pub(crate) fn save_block_window(&mut self, ctx: &egui::Context) {
        let Some(SaveBlock { block, set }) = self.save_block else {
            return;
        };
        let Some(b) = self.drawing.editor.doc.block(block) else {
            // (Undone, or another drawing's.)
            self.save_block = None;
            return;
        };
        let name = b.name.clone();
        let more = b.is_parametric() || !b.types().is_empty();
        let title = "Save block";
        let dark = ctx.global_style().visuals.dark_mode;
        let (mut close, mut go) = (false, false);
        theme::dialog(ctx, title)
            .id(egui::Id::new("save_block"))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                close = theme::dialog_title(ui, &format!("Save {name}"), true);
                for format in BlockFormat::ALL {
                    if !format.offered() {
                        continue;
                    }
                    theme::radio_value(ui, &mut self.block_format, format, format.label());
                    ui.indent(format.label(), |ui| {
                        ui.label(
                            egui::RichText::new(match format {
                                BlockFormat::Drift => {
                                    "Everything the block has: its fills, relations, \
                                     dimensions, variables, types and limits. It opens as an \
                                     ordinary drawing"
                                }
                                BlockFormat::Cad(f) => f.hint(),
                            })
                            .small()
                            .weak(),
                        );
                    });
                }
                if more && self.block_format != BlockFormat::Drift {
                    ui.add_space(6.0);
                    ui.label(
                        "DWG and DXF keep only the shape shown: not the relations, \
                         dimensions, variables or types.",
                    );
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui.add(theme::primary_button("Save…", dark)).clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if go {
            self.save_block = None;
            let painter = ctx.layer_painter(egui::LayerId::background());
            let format = self.block_format;
            // (Mid block edit, as if it had finished.)
            let doc = self.drawing.editor.doc_as_saved();
            match block_bytes(&doc, block, set, format, &painter) {
                Ok(bytes) => {
                    let name = format!("{}.{}", block_files::file_name(&name), format.extension());
                    // (Tests look at the bytes themselves: no system dialog.)
                    #[cfg(not(test))]
                    self.files.export(&name, format.file_type(), bytes);
                    #[cfg(test)]
                    drop((name, format.file_type(), bytes));
                }
                Err(e) => self.status_error_next = Some(format!("Couldn't save {name}: {e}")),
            }
        } else if close {
            self.save_block = None;
        }
    }

    /// Place the block in a file: at once when there is one thing to place, else once it is
    /// chosen.
    pub(crate) fn use_block_file(
        &mut self,
        name: &str,
        path: Option<&std::path::Path>,
        contents: &[u8],
        now: f64,
    ) -> Result<(), String> {
        if is_one_of(name, &CAD) {
            self.import_path = path.map(std::path::Path::to_owned);
            return self.begin_block(name, contents.to_vec(), ImportAs::Block, now);
        }
        let units = self.drawing.editor.doc.units();
        let file = read_blocks(name, contents, units)?;
        if file.blocks.len() == 1 {
            self.insert_from(&file, 0, None, None, now)
        } else {
            self.insert_block = Some(InsertBlock {
                name: name.to_owned(),
                file,
                link: None,
            });
            Ok(())
        }
    }

    /// Put a file's `which`th block in the drawing and start placing it, as its type `ty` or
    /// as the file shows it. With `link`, as a block that follows that file.
    pub(crate) fn insert_from(
        &mut self,
        file: &BlockFile,
        which: usize,
        ty: Option<&str>,
        link: Option<&crate::app::linked_files::LinkFrom>,
        now: f64,
    ) -> Result<(), String> {
        let block = file.blocks.get(which).ok_or("it has no such block")?;
        let (id, mut set) = match link {
            Some(from) => {
                let link = self.link_from(from, file, which);
                let made = self.drawing.editor.link_file_block(block, link)?;
                self.link_made(made.0, from);
                made
            }
            None => self.drawing.editor.insert_file_block(block)?,
        };
        let b = self.drawing.editor.doc.block(id);
        if let Some(t) = ty.and_then(|t| b.and_then(|b| b.type_named(t))) {
            set = t;
        }
        let name = b.map(|b| b.name.clone()).unwrap_or_default();
        self.start_placing_type(id, set);
        // (A 3D model's size, and the unit it was read in: the file says none.)
        let mut said = if file.notes.is_empty() {
            String::new()
        } else {
            format!(": {}", file.notes.join(", "))
        };
        if file.whole && which == 0 && !file.left_out.is_empty() {
            said += &format!(". Left out of the block: {}", file.left_out.join(", "));
        }
        let follows = match link {
            Some(from) => format!(", which follows {}", drift_platform::file_name(&from.path)),
            None => String::new(),
        };
        self.set_status(
            format!("Click to place \u{201c}{name}\u{201d}{follows}{said}"),
            false,
            now,
        );
        Ok(())
    }

    /// Which block of a file to place: the whole drawing, or one it holds.
    pub(crate) fn insert_block_window(&mut self, ctx: &egui::Context) {
        let Some(insert) = &self.insert_block else {
            return;
        };
        let title = "Insert block";
        let (mut close, mut chosen) = (false, None);
        theme::dialog(ctx, title)
            .id(egui::Id::new("insert_block"))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                let heading = if insert.link.is_some() {
                    format!("Link {}", insert.name)
                } else {
                    format!("Insert from {}", insert.name)
                };
                close = theme::dialog_title(ui, &heading, true);
                let file = &insert.file;
                let tiles: Vec<Tile<'_>> = file
                    .blocks
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        let whole = file.whole && i == 0;
                        Tile {
                            name: if whole {
                                "Whole drawing"
                            } else {
                                &b.block.name
                            },
                            items: b.block.drawn(b.set).0,
                            caption: if whole {
                                "Whole drawing"
                            } else {
                                &b.block.name
                            },
                            outlined: false,
                        }
                    })
                    .collect();
                let room = (ctx.content_rect().height() - 240.0).clamp(120.0, 420.0);
                if let Some(i) = part_tiles(ui, &tiles, room) {
                    chosen = Some(i);
                }
                if file.whole && !file.left_out.is_empty() {
                    ui.add_space(4.0);
                    theme::hint(
                        ui,
                        &format!("The whole drawing leaves out {}.", file.left_out.join(", ")),
                    );
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        if let Some(which) = chosen {
            if let Some(insert) = self.insert_block.take() {
                let now = ctx.input(|i| i.time);
                let link = insert.link.as_ref();
                if let Err(e) = self.insert_from(&insert.file, which, None, link, now) {
                    self.set_status(format!("Could not use {}: {e}", insert.name), true, now);
                }
            }
        } else if close {
            self.insert_block = None;
        }
    }

    /// Write the built-in library's blocks into a folder in `picked`, a file for each. A file
    /// already there that isn't the same is left as it is.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn export_library(&mut self, picked: &std::path::Path, now: f64) {
        // (Picked again: into it, not one more inside.)
        let folder = if picked.file_name().is_some_and(|n| n == LIBRARY_FOLDER) {
            picked.to_owned()
        } else {
            picked.join(LIBRARY_FOLDER)
        };
        let units = self.drawing.editor.doc.units();
        let (mut written, mut kept) = (0, 0);
        for file in block_files::library_files(units) {
            let dir = file.folders.iter().fold(folder.clone(), |d, f| d.join(f));
            let path = dir.join(format!("{}.{}", file.name, drift_io::EXTENSION));
            let text = drift_text(&file.drawing);
            match std::fs::read(&path) {
                Ok(there) if there == text.as_bytes() => {}
                Ok(_) => kept += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let done = std::fs::create_dir_all(&dir).and_then(|()| {
                        drift_platform::write_atomic(
                            &path,
                            text.as_bytes(),
                            drift_platform::Backup::None,
                        )
                    });
                    if let Err(e) = done {
                        let said = format!(
                            "Could not write {} ({e}): {written} blocks were exported",
                            path.display()
                        );
                        self.set_status(said, true, now);
                        return;
                    }
                    written += 1;
                }
                // (Something is there that can't be read: not written over.)
                Err(_) => kept += 1,
            }
        }
        let mut said = format!("Exported {written} blocks to {}", folder.display());
        if kept > 0 {
            said += &format!(". {kept} already there are different and were kept");
        }
        self.set_status(said, false, now);
        self.block_folders.rescan();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_and_symbols_are_said_to_stay() {
        for (copies, symbols, said) in [
            (0, 0, "It has no copies"),
            (1, 0, "Its copy stays where it is"),
            (3, 0, "Its 3 copies stay where they are"),
            (0, 1, "Its symbol on a sheet stays where it is"),
            (0, 2, "Its 2 symbols on sheets stay where they are"),
            (
                1,
                1,
                "Its 1 copy and 1 symbol on a sheet stay where they are",
            ),
            (
                3,
                2,
                "Its 3 copies and 2 symbols on sheets stay where they are",
            ),
        ] {
            assert_eq!(in_place(copies, symbols), said);
        }
        assert_eq!(placed_as_is(1, 0), "its copy follows");
        assert_eq!(placed_as_is(0, 1), "its symbol on a sheet follows");
        assert_eq!(
            placed_as_is(2, 1),
            "its 2 copies and 1 symbol on a sheet follow"
        );
    }
}
