//! Files: new, open and save drawings; import artwork; export sheets and model space.

use std::path::{Path, PathBuf};

use drift_core::{DVec2, Document, LengthFormat, Units};
use drift_platform::version::{Version, file_time};
use serde_json::{Value, json};

use super::args;
use super::{Res, Session};

/// A path from a tool argument, kept inside the session's root folder when it has one.
fn resolve(s: &Session, raw: &str, must_exist: bool) -> Result<PathBuf, String> {
    let given = Path::new(raw);
    let path = match (&s.root, given.is_absolute()) {
        (Some(root), false) => root.join(given),
        _ => given.to_path_buf(),
    };
    let Some(root) = &s.root else {
        return Ok(path);
    };
    // The file, or for a new one its folder, must be inside the root.
    let real = if must_exist || path.exists() {
        path.canonicalize().map_err(|e| format!("{raw}: {e}"))?
    } else {
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = path
            .file_name()
            .ok_or(format!("{raw} is not a file name"))?;
        dir.canonicalize()
            .map_err(|e| format!("{}: {e}", shown(dir)))?
            .join(name)
    };
    if real.starts_with(root) {
        Ok(real)
    } else {
        Err(format!(
            "{raw} is outside the folder this server may use ({})",
            shown(root)
        ))
    }
}

/// A path as people write it (without the `\\?\` that Windows puts on canonical paths).
pub(super) fn shown(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map_or(s.clone(), str::to_owned)
}

fn extension(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

pub(super) fn new_drawing(s: &mut Session, a: &Value) -> Res {
    let mut doc = Document::new();
    doc.set_rules(s.new_rules);
    if let Some(u) = args::opt_str(a, "units")? {
        let length = match u {
            "mm" => LengthFormat::Millimetre,
            "cm" => LengthFormat::Centimetre,
            "m" => LengthFormat::Metre,
            "in" => LengthFormat::Inch,
            "ft" => LengthFormat::Foot,
            "ft-in" => LengthFormat::Architectural,
            "in-frac" => LengthFormat::FractionalInch,
            other => {
                return Err(format!(
                    "unknown units `{other}` (mm, cm, m, in, ft, ft-in, in-frac)"
                ));
            }
        };
        let base = if length.is_metric() {
            Units::metric()
        } else {
            Units::architectural()
        };
        doc.set_units(Units { length, ..base });
    }
    if let Some(scale) = args::opt_f64(a, "scale")? {
        if scale <= 0.0 {
            return Err("`scale` is the n of 1:n, and must be positive".into());
        }
        let mut style = doc.draft_style();
        style.scale = scale;
        doc.set_draft_style(style);
    }
    s.replace(doc);
    s.path = None;
    s.version = Version::default();
    s.meta = drift_io::Metadata::default();
    Ok(json!({ "created": true, "sketch": s.status() }))
}

pub(super) fn open(s: &mut Session, a: &Value) -> Res {
    let path = resolve(s, args::str_(a, "path")?, true)?;
    let time = file_time(&path);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", shown(&path)))?;
    let (mut doc, meta, mut notes) = drift_io::load_with_notes(&text).map_err(|e| e.to_string())?;
    // A file from before drawings kept their rules gets Drift's, as in the app.
    if meta.older_rules {
        doc.set_rules(s.new_rules);
        notes.push(crate::app::document::OLDER_RULES.into());
    }
    s.replace(doc);
    // What opening it had to change, such as ties between walls and the sketch cut.
    notes.extend(s.editor.out.info.clone());
    s.meta = meta;
    s.path = Some(path.clone());
    s.version = Version::new(time, text.as_bytes());
    let mut v = super::inspect::info(s)?;
    if !notes.is_empty() {
        v["notes"] = json!(notes);
    }
    v["opened"] = json!(shown(&path));
    Ok(v)
}

pub(super) fn save(s: &mut Session, a: &Value) -> Res {
    let path = match args::opt_str(a, "path")? {
        Some(p) => {
            let mut path = resolve(s, p, false)?;
            if extension(&path) != "drift" {
                path.set_extension("drift");
            }
            path
        }
        // Only ever overwrite a drawing file, never the PDF or DXF it was opened from.
        None => s
            .path
            .clone()
            .filter(|p| extension(p) == "drift")
            .ok_or("the drawing has no .drift file yet: give a `path`")?,
    };
    if let Some(id) = s.editor.doc.first_non_finite() {
        return Err(crate::app::document::not_saved_non_finite(id));
    }
    s.meta.generator = Some(format!("Drift {}", drift_platform::VERSION));
    // (Mid block edit, as if it had finished, #322.)
    let saved = drift_io::save_checked(&s.editor.doc_as_saved(), &s.meta);
    // (Another file than the drawing's own is replaced, as asked.)
    let own = s.path.as_deref().is_some_and(|p| {
        let whole = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
        whole(p) == whole(&path)
    });
    let mut why = Vec::new();
    if saved.loses_newer_data {
        why.push(crate::app::document::LOSSY_SAVE);
    }
    if own && s.version.changed(&path) {
        why.push(crate::app::document::CHANGED_SAVE);
    }
    if !why.is_empty() && args::opt_bool(a, "anyway")? != Some(true) {
        return Err(format!(
            "{} Nothing was saved. Save with \"anyway\": true to save all the same, or to a new \
             `path`{} to keep this file as it is.",
            why.join(" "),
            if saved.loses_newer_data {
                " (with \"anyway\": true)"
            } else {
                ""
            }
        ));
    }
    drift_platform::write_atomic(&path, saved.text.as_bytes(), drift_platform::Backup::Keep)
        .map_err(|e| format!("{}: {e}", shown(&path)))?;
    s.meta.carried = saved.carried;
    s.version = Version::new(file_time(&path), saved.text.as_bytes());
    // The files for Blender beside it, as saving in the app writes them.
    let doc = s.editor.doc_as_saved();
    let profiles = match drift_io::profiles::update_beside(&path, doc.blocks()) {
        Ok(drift_io::profiles::Updated::Written(n)) => json!(n),
        Ok(_) => json!(0),
        Err(e) => json!(format!("not written: {e}")),
    };
    let linked = match drift_io::blender_link::update_beside(&path, &doc) {
        Ok(linked) => json!(linked),
        Err(e) => json!(format!("not written: {e}")),
    };
    drop(doc);
    s.path = Some(path.clone());
    let meta = s.meta.clone();
    if let Some(live) = &mut s.live {
        live.saved = Some(super::LiveChange::Saved {
            path: path.clone(),
            version: s.version,
            meta,
            revision: s.editor.doc.revision(),
        });
    }
    Ok(json!({ "saved": shown(&path), "blender_profiles": profiles, "blender_link": linked }))
}

/// A scale argument: a number (model mm per paper mm) or "1:50".
fn scale_arg(a: &Value) -> Result<f64, String> {
    match a.get("scale") {
        None | Some(Value::Null) => Ok(1.0),
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|x| *x > 0.0)
            .ok_or("`scale` must be positive".into()),
        Some(Value::String(t)) => drift_io::vector::written_scale(t)
            .or_else(|| t.trim().parse().ok())
            .filter(|x: &f64| *x > 0.0)
            .ok_or(format!("can't read the scale `{t}` (try \"1:50\")")),
        Some(other) => Err(format!(
            "`scale` must be a number or like \"1:50\", got {other}"
        )),
    }
}

/// `a.unit`: what one unit of a DWG or DXF file that says no unit is, in millimetres.
pub(super) fn unit_arg(a: &Value) -> Result<Option<f64>, String> {
    Ok(Some(match args::opt_str(a, "unit")? {
        None => return Ok(None),
        Some("mm") => 1.0,
        Some("cm") => 10.0,
        Some("m") => 1000.0,
        Some("in") => 25.4,
        Some("ft") => 304.8,
        Some(other) => return Err(format!("`unit` is mm, cm, m, in or ft, not \"{other}\"")),
    }))
}

/// A DWG or DXF file read, and what to know of the unit it was read in.
///
/// A file that says its unit is read in it. One that doesn't is read in `unit` (mm to one)
/// where that is given; else in inches where the file is set up for imperial drawing and the
/// drawing is metric (it would otherwise come in a 25th of its size); else in the
/// drawing's unit.
pub(super) fn read_cad(
    bytes: &[u8],
    ext: &str,
    doc_units: Units,
    unit: Option<f64>,
    scale: f64,
) -> Result<(drift_io::dxf::DxfImport, Option<String>), String> {
    let read = |mm: f64| match ext {
        "dxf" => drift_io::dxf::read_at(&drift_io::dxf::decode(bytes), mm, scale),
        _ => drift_edit::underlays::read_dwg_at(bytes, mm, scale),
    };
    let own = doc_units.length.mm_per_unit();
    let import = read(unit.unwrap_or(own))?;
    if import.says_unit {
        let note = unit.map(|_| "the file says its own unit: `unit` was not used".to_owned());
        return Ok((import, note));
    }
    if unit.is_some() {
        return Ok((import, None));
    }
    if import.says_imperial && doc_units.length.is_metric() {
        let note = "the file says no unit but is set up for imperial drawing: read in inches \
                    (`unit` says otherwise)";
        return Ok((read(25.4)?, Some(note.into())));
    }
    let note = format!(
        "the file says no unit: read in {} (`unit` says otherwise, e.g. \"in\")",
        doc_units.length.symbol()
    );
    Ok((import, Some(note)))
}

/// A size in words, in the drawing's unit: "667.1 × 691.8 mm".
fn size_text(units: Units, size: DVec2) -> String {
    let (w, h) = (units.format_length(size.x), units.format_length(size.y));
    // (Imperial lengths carry their marks.)
    if units.length.is_metric() {
        format!("{w} × {h} {} (wide × high)", units.length.symbol())
    } else {
        format!("{w} × {h} (wide × high)")
    }
}

/// The most curves an import lists by id.
const MOST_IDS: usize = 2000;

pub(super) fn import(s: &mut Session, a: &Value, image: &mut Option<Vec<u8>>) -> Res {
    let path = resolve(s, args::str_(a, "path")?, true)?;
    let name = path
        .file_name()
        .map_or("drawing".into(), |n| n.to_string_lossy().into_owned());
    let stem = path
        .file_stem()
        .map_or("drawing".into(), |n| n.to_string_lossy().into_owned());
    let ext = extension(&path);
    let scale = scale_arg(a)?;
    let page = args::opt_f64(a, "page")?.unwrap_or(1.0).max(1.0) as u32;
    let underlay = args::opt_str(a, "as")?.unwrap_or("geometry") == "underlay";
    let offset = args::opt_vec2(a, "offset")?.unwrap_or(DVec2::ZERO);
    let layer = args::opt_layer(&s.editor.doc, a, "layer")?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", shown(&path)))?;
    let text = || String::from_utf8_lossy(&bytes).into_owned();
    let unit = s.editor.doc.units().length.mm_per_unit();
    let doc_units = s.editor.doc.units();
    let file_unit = unit_arg(a)?;
    if file_unit.is_some() && !matches!(ext.as_str(), "dxf" | "dwg") {
        return Err("`unit` is for dwg and dxf files".into());
    }
    let mut unit_note = None;
    if underlay {
        let ed = &mut s.editor;
        let report = match ext.as_str() {
            "svg" => {
                let art = drift_io::svg_import::read(&text(), &stem)?;
                ed.import_svg_underlay(&name, &art, scale)?
            }
            // (An Illustrator file from before it saved PDF, or as other programs write it.)
            "ai" if drift_io::ai::is_postscript(&bytes) => {
                let art = drift_io::ai::read(&bytes, &stem)?;
                ed.import_svg_underlay(&name, &art, scale)?
            }
            "pdf" | "ai" => ed.import_pdf_underlay(&name, &bytes, page, scale, true)?,
            // Read at full size, then drawn at 1 : scale, as the import dialog does it.
            "dxf" => {
                let import = drift_io::dxf::read(&drift_io::dxf::decode(&bytes), unit)?;
                ed.import_cad_underlay(&name, &import, scale)?
            }
            "dwg" => {
                let import = drift_edit::underlays::read_dwg(&bytes, unit)?;
                ed.import_cad_underlay(&name, &import, scale)?
            }
            other => {
                return Err(format!(
                    "can't import .{other} files (svg, pdf, ai, dxf or dwg)"
                ));
            }
        };
        if offset != DVec2::ZERO {
            ed.update_underlay(report.id, "Move underlay", |u| u.at += offset);
        }
        return Ok(json!({
            "underlay": report.id.to_string(), "curves": report.curves,
            "skipped": report.skipped,
        }));
    }
    let mut pictures = None;
    let import = match ext.as_str() {
        "svg" | "pdf" | "ai" => {
            let art = if ext == "svg" {
                drift_io::svg_import::read(&text(), &stem)?
            } else if ext == "ai" && drift_io::ai::is_postscript(&bytes) {
                drift_io::ai::read(&bytes, &stem)?
            } else {
                drift_io::pdf_import::read_artwork(&bytes, page, &stem)?
            };
            let options = drift_io::vector::ImportOptions {
                scale,
                construction_edges: true,
            };
            pictures = drift_edit::underlays::picture_underlay(&name, &art.images, scale, offset);
            drift_io::vector::to_import(&art, &options)
        }
        // A DXF says its units (bare ones are read in the drawing's); `scale` multiplies.
        // Decoded as the app's import does it (a byte order mark, Windows Latin, #599).
        "dxf" | "dwg" => {
            let (import, note) = read_cad(&bytes, &ext, doc_units, file_unit, scale)?;
            unit_note = note;
            import
        }
        other => {
            return Err(format!(
                "can't import .{other} files (svg, pdf, ai, dxf or dwg)"
            ));
        }
    };
    let ed = &mut s.editor;
    let before: std::collections::BTreeSet<_> = ed.doc.iter().map(|(id, _)| id).collect();
    let fills_before: std::collections::BTreeSet<_> = ed.doc.fills().map(|(id, _)| id).collect();
    ed.doc.begin();
    let report = drift_io::dxf::add_to_document(&mut ed.doc, &import);
    let pictures = pictures.map(|u| ed.doc.add_underlay(u));
    if let Some(id) = pictures {
        drift_edit::underlays::place_pictures(&mut ed.doc, id, &fills_before);
    }
    let made: Vec<_> = ed
        .doc
        .iter()
        .map(|(id, _)| id)
        .filter(|id| !before.contains(id))
        .collect();
    let points: Vec<_> = made
        .iter()
        .copied()
        .filter(|id| ed.doc.get(*id).is_some_and(|e| e.kind.is_point()))
        .collect();
    if offset != DVec2::ZERO {
        ed.doc.translate(points.iter().copied(), offset);
    }
    if let Some(l) = layer {
        for id in &made {
            ed.doc.set_entity_layer(*id, l).map_err(|e| e.to_string())?;
        }
    }
    if !ed.commit_import("Import") {
        return Err(ed.out.notice.take().unwrap_or("the import failed".into()));
    }
    // Mended as it comes in, if asked: what the file brought, among itself alone.
    let mut ghost = None;
    let simplified = match a.get("simplify") {
        None | Some(Value::Null | Value::Bool(false)) => None,
        Some(Value::Bool(true)) => {
            let brought: std::collections::BTreeSet<_> = made.iter().copied().collect();
            let (curves, _) = ed.simplify_curves(Some(&brought));
            let tolerance = match super::simplify::tolerance_arg(a)? {
                Some(t) => t,
                None => drift_edit::editor::Editor::repair_tolerance(&curves),
            };
            let done = ed.simplify_alone(&brought, &super::simplify::options(tolerance))?;
            ghost = Some(done.before.clone());
            Some(super::simplify::report(ed, &done, tolerance))
        }
        Some(_) => return Err("`simplify` must be true or false".into()),
    };
    let made: Vec<_> = made.into_iter().filter(|id| ed.doc.contains(*id)).collect();
    let ed = &mut s.editor;
    let curves = made
        .iter()
        .filter(|id| ed.doc.get(**id).is_some_and(|e| !e.kind.is_point()))
        .count();
    let b = ed.bounds_of(&made);
    let far = std::mem::take(&mut ed.out.far_off);
    let mut notes = report.notes.clone();
    notes.extend(unit_note);
    if !far.is_empty() {
        notes.push(format!(
            "more than 100,000 km from the origin (likely stray objects): {}",
            drift_edit::checker::far_off_count(&ed.doc, &far)
        ));
    }
    let size = b.map(|b| size_text(ed.doc.units(), b.max - b.min));
    let made_ids: Vec<Value> = made
        .iter()
        .filter(|id| ed.doc.get(**id).is_some_and(|e| !e.kind.is_point()))
        .map(|id| args::id(*id))
        .collect();
    // A picture of what was mended, the curves that changed as they were under it, and
    // its closed areas numbered.
    let mut numbered = None;
    if let Some(before) = ghost {
        let areas = super::regions::numbered(&super::simplify::outlines(&s.editor));
        let most = &areas[..areas.len().min(super::simplify::MOST_AREAS)];
        let units = s.editor.doc.units();
        numbered = Some(super::regions::listing(most, units, |_| None));
        if args::opt_bool(a, "picture")?.unwrap_or(true) {
            let region = b.map(|b| {
                let pad = (b.max - b.min).max_element() * 0.06;
                [b.min.x - pad, b.min.y - pad, b.max.x + pad, b.max.y + pad]
            });
            let marks = super::regions::marks(most);
            super::simplify::picture_with(s, before, marks, region, image);
        }
    }
    Ok(json!({
        "curves": curves,
        "size": size,
        "bounds": b.map(|b| json!([args::num(b.min.x), args::num(b.min.y), args::num(b.max.x), args::num(b.max.y)])),
        "skipped": report.skipped.iter().map(|(what, n)| format!("{n} {what}")).collect::<Vec<_>>(),
        "notes": notes,
        "pictures": pictures.map(|id| id.to_string()),
        "simplified": simplified,
        "regions": numbered,
        "ids": (curves <= MOST_IDS).then_some(made_ids),
    }))
}

/// A PDF's `placement` with no sheets (#245): `fit` (the default) or `true-scale`.
fn placement(a: &Value) -> Result<crate::output::PdfPlacement, String> {
    use crate::output::PdfPlacement;
    match args::opt_str(a, "placement")? {
        None | Some("fit") => Ok(PdfPlacement::Fit),
        Some("true-scale") => Ok(PdfPlacement::TrueScale),
        Some(other) => Err(format!("placement is fit or true-scale, not \"{other}\"")),
    }
}

/// The files this process has exported, which it may write over again without a backup
/// (#595). Kept for the process rather than in [`Session`], as the live link makes a new
/// session for each call.
static EXPORTED: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// The extension a file of `format` has.
fn extension_of(format: &str) -> &str {
    if format == "dxf-r12" { "dxf" } else { format }
}

pub(super) fn export(s: &mut Session, a: &Value) -> Res {
    let mut path = resolve(s, args::str_(a, "path")?, false)?;
    let format = match args::opt_str(a, "format")? {
        Some(f) => f.to_ascii_lowercase(),
        None => extension(&path),
    };
    // An export never lands on a drawing, nor in a file its name says is something else
    // (#595). A name with no extension gets the format's.
    let ext = extension(&path);
    if ext == "drift" {
        return Err(format!(
            "{} is a drawing: export to a .{} file instead (save_drawing writes drawings)",
            shown(&path),
            extension_of(&format)
        ));
    }
    const FORMATS: [&str; 7] = ["pdf", "svg", "ai", "dwg", "dxf", "dxf-r12", "png"];
    if !FORMATS.contains(&format.as_str()) {
        return Err(format!("can't export .{format} ({})", FORMATS.join(", ")));
    }
    if ext.is_empty() {
        path.set_extension(extension_of(&format));
    } else if ext != extension_of(&format) {
        return Err(format!(
            "{} is a .{ext} file, not {format}: name it .{} or give the format that goes with \
             .{ext}",
            shown(&path),
            extension_of(&format)
        ));
    }
    if format != "pdf" && a.get("placement").is_some_and(|v| !v.is_null()) {
        return Err(format!(
            "placement is for a PDF with no sheets, not .{format}"
        ));
    }
    let swatches = match args::opt_str(a, "hatches")? {
        Some(_) if format != "ai" => {
            return Err(format!("hatches is for an Illustrator file, not .{format}"));
        }
        None | Some("patterns") => true,
        Some("lines") => false,
        Some(other) => return Err(format!("hatches is patterns or lines, not {other}")),
    };
    // The sheets a DWG or DXF has as layouts.
    let mut layouts = Vec::new();
    if args::opt_bool(a, "sheets")? == Some(true) {
        if !(cfg!(feature = "dwg") && matches!(format.as_str(), "dwg" | "dxf")) {
            return Err(format!("sheets is for dwg and dxf, not {format}"));
        }
        let sheets = s.editor.doc.sheets().filter(|(_, s)| s.exported);
        layouts.extend(sheets.map(|(id, _)| id));
        if layouts.is_empty() {
            return Err("there are no sheets with In exports on".into());
        }
    }
    let title = s.title();
    let painter = s.painter();
    let mut note = None;
    let bytes = match format.as_str() {
        "pdf" => {
            let placement = placement(a)?;
            let pages = crate::output::as_finished(&mut s.editor, |ed| {
                crate::output::sheet_pages(ed, &mut s.patterns, &painter, &title, placement)
            });
            drift_io::pdf::write(&pages, &title)
        }
        "svg" | "ai" => {
            let pages = crate::output::as_finished(&mut s.editor, |ed| {
                // An Illustrator file of a drawing with no sheets is at true size.
                let placement = if format == "ai" {
                    crate::output::PdfPlacement::TrueScale
                } else {
                    crate::output::PdfPlacement::Fit
                };
                // (Kept whole, they are for this one file.)
                s.patterns.update(ed.doc.custom_patterns());
                let mut whole = (format == "ai" && swatches).then(|| s.patterns.kept_whole());
                let patterns = whole.as_mut().unwrap_or(&mut s.patterns);
                crate::output::sheet_pages(ed, patterns, &painter, &title, placement)
            });
            let index = args::opt_f64(a, "sheet")?.unwrap_or(1.0).max(1.0) as usize - 1;
            let page = pages
                .get(index)
                .ok_or(format!("there are {} sheet(s)", pages.len()))?;
            if format == "ai" {
                let (bytes, said) = drift_io::ai::write(page)?;
                note = said;
                bytes
            } else {
                drift_io::svg::write(page).into_bytes()
            }
        }
        "dwg" | "dxf" | "dxf-r12" => {
            use crate::output::CadFormat;
            let cad = match format.as_str() {
                "dwg" => CadFormat::Dwg,
                "dxf" => CadFormat::Dxf,
                _ => CadFormat::DxfR12,
            };
            s.patterns.update(s.editor.doc.custom_patterns());
            let (bytes, said) = crate::output::as_finished(&mut s.editor, |ed| {
                #[cfg(feature = "dwg")]
                if !layouts.is_empty() {
                    let patterns = &s.patterns;
                    return crate::output::cad_sheets_noting(ed, patterns, &painter, cad, &layouts);
                }
                crate::output::cad_file_noting(ed, &s.patterns, &painter, cad)
            })?;
            note = said;
            bytes
        }
        "png" => {
            let mut image = None;
            super::render::render(s, a, &mut image)?;
            image.ok_or("nothing to draw")?
        }
        other => {
            return Err(format!(
                "can't export .{other} (pdf, svg, ai, dwg, dxf, dxf-r12 or png)"
            ));
        }
    };
    let file = ToWrite {
        overwrite: args::opt_bool(a, "overwrite")? == Some(true),
        path,
        bytes,
    };
    let mut v = json!({ "exported": shown(&file.path), "bytes": file.bytes.len() });
    if let Some(note) = note {
        v["note"] = json!(note);
    }
    if let Some(bak) = file.write()? {
        v["backup"] = json!(bak);
    }
    Ok(v)
}

/// A file to write.
pub(crate) struct ToWrite {
    path: PathBuf,
    bytes: Vec<u8>,
    /// Replace a file that is there without keeping it.
    overwrite: bool,
}

impl ToWrite {
    /// What writing it does, for the user to agree to: the file, its folder, and whether there
    /// is one there that it replaces.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn said(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        let name = name.to_string_lossy();
        let folder = self.path.parent().filter(|f| !f.as_os_str().is_empty());
        let folder = folder.map_or(String::new(), |f| format!(" in {}", shown(f)));
        let over = match self.path.exists() {
            true => ", in place of the file there",
            false => "",
        };
        format!("Writes {name}{folder}{over}")
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether writing it keeps the file it replaces: one that is there and wasn't exported
    /// here (a client's plan.dxf, say) keeps its last version as .bak, unless `overwrite`
    /// says to replace it outright. A drawing's always does.
    fn keeps(&self, exported: &std::collections::BTreeSet<PathBuf>) -> bool {
        self.path.exists()
            && (extension(&self.path) == drift_io::EXTENSION
                || (!exported.contains(&self.path) && !self.overwrite))
    }

    /// Write it; where the file it replaced was kept.
    pub(crate) fn write(&self) -> Result<Option<String>, String> {
        let mut exported = EXPORTED.lock().unwrap_or_else(|e| e.into_inner());
        let backup = self.keeps(&exported);
        let keep = if backup {
            drift_platform::Backup::Keep
        } else {
            drift_platform::Backup::None
        };
        drift_platform::write_atomic(&self.path, &self.bytes, keep)
            .map_err(|e| format!("{}: {e}", shown(&self.path)))?;
        exported.insert(self.path.clone());
        Ok(backup.then(|| {
            let mut bak = self.path.clone().into_os_string();
            bak.push(".bak");
            shown(Path::new(&bak))
        }))
    }
}

/// `blocks` save_file: a block as a file of its own, as Save block as… writes it. In a batch
/// or a script the file is written once all of it has succeeded.
pub(super) fn save_block(s: &mut Session, a: &Value) -> Res {
    use crate::app::block_files_ui::{BlockFormat, block_bytes};
    use crate::output::CadFormat;
    let doc = &s.editor.doc;
    let id = args::block(doc, a.get("block").ok_or("`block` is required")?)?;
    let block = doc.block(id).ok_or("the drawing has no such block")?;
    let name = block.name.clone();
    let parametric = block.is_parametric();
    let set = match args::opt_str(a, "type")? {
        Some(t) => block
            .type_named(t)
            .ok_or_else(|| format!("{name} has no type `{t}`"))?,
        None => drift_core::blocks::AS_DRAWN,
    };
    let mut path = resolve(s, args::str_(a, "path")?, false)?;
    let ext = extension(&path);
    let format = match ext.as_str() {
        "" | drift_io::EXTENSION => BlockFormat::Drift,
        "dwg" => BlockFormat::Cad(CadFormat::Dwg),
        "dxf" => BlockFormat::Cad(CadFormat::Dxf),
        other => {
            return Err(format!(
                "a block is saved as .drift, .dwg or .dxf, not .{other}"
            ));
        }
    };
    if ext.is_empty() {
        path.set_extension(drift_io::EXTENSION);
    }
    if s.path.as_ref().is_some_and(|open| same_file(open, &path)) {
        return Err(format!(
            "{} is the drawing that is open: save the block to a file of its own",
            shown(&path)
        ));
    }
    let painter = s.painter();
    let bytes = block_bytes(&s.editor.doc, id, set, format, &painter)?;
    let file = ToWrite {
        path,
        bytes,
        overwrite: args::opt_bool(a, "overwrite")? == Some(true),
    };
    let mut v = json!({
        "block": id.to_string(), "name": name, "saved": shown(&file.path),
        "bytes": file.bytes.len(),
    });
    if parametric && format != BlockFormat::Drift {
        v["note"] = json!(
            "DWG and DXF keep only the block's shape: save a .drift file to keep its \
             relations, dimensions, variables and types"
        );
    }
    match &mut s.to_write {
        Some(held) => {
            v["written"] = json!("once every call here has succeeded");
            held.push(file);
        }
        None => {
            if let Some(bak) = file.write()? {
                v["backup"] = json!(bak);
            }
        }
    }
    Ok(v)
}

/// Whether two paths lead to one file.
fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
    real(a) == real(b)
}

/// The file at `raw` (inside the session's folder), a sum of what it holds, and its blocks,
/// as Insert block from file… reads them.
pub(super) fn read_blocks_at(
    s: &Session,
    raw: &str,
) -> Result<(PathBuf, u64, drift_edit::block_files::BlockFile), String> {
    let path = resolve(s, raw, true)?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", shown(&path)))?;
    let name = drift_platform::file_name(&path);
    let units = s.editor.doc.units();
    let sum = drift_core::BlockLink::sum_of(&bytes);
    crate::app::block_files_ui::read_blocks(&name, &bytes, units)
        .map(|file| (path.clone(), sum, file))
        .map_err(|e| format!("{}: {e}", shown(&path)))
}

/// Put everything a file's drawing shows on one layer with that layer's look, in the order
/// it was drawn, and take its text away: its outlines alone, as a block to place wants
/// them. Says how many layers and looks there were and how many texts went. (Line kinds
/// stay: a construction line is still one.)
fn flatten(ed: &mut drift_edit::editor::Editor) -> Value {
    let doc = &mut ed.doc;
    let to = doc.current_layer();
    let curves: Vec<(drift_core::EntityId, drift_core::LayerId, bool)> = doc
        .iter()
        .map(|(id, e)| (id, e.layer, e.appearance.is_by_layer() && e.order.is_none()))
        .collect();
    let layers: std::collections::BTreeSet<_> = curves.iter().map(|c| c.1).collect();
    let looks = curves.iter().filter(|c| !c.2).count();
    let texts: Vec<_> = doc.texts().map(|(id, _)| id).collect();
    doc.begin();
    for (id, layer, plain) in &curves {
        if *layer != to {
            let _ = doc.set_entity_layer(*id, to);
        }
        if !plain {
            let _ = doc.set_appearance(*id, drift_core::Appearance::default());
            let _ = doc.set_order(*id, None);
        }
    }
    for id in &texts {
        doc.remove_text(*id);
    }
    ed.commit_import("Flatten");
    json!({ "layers": layers.len(), "own_looks": looks, "texts_removed": texts.len() })
}

/// The blocks of the DWG or DXF file `raw` names, read in `unit` where the file says none,
/// and with `simplify` mended first: everything the file shows as plain curves (the copies
/// of its blocks exploded), simplified as the `simplify` tool does it, which is then the
/// file's first block, the whole drawing. With them, what the mending did, and a picture.
pub(super) fn read_blocks_mended(s: &mut Session, raw: &str, a: &Value) -> Result<Mended, String> {
    use drift_edit::block_files::BlockFile;
    let path = resolve(s, raw, true)?;
    let ext = extension(&path);
    if !matches!(ext.as_str(), "dxf" | "dwg") {
        return Err("`simplify` and `unit` are for .dwg and .dxf files".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", shown(&path)))?;
    let stem = path
        .file_stem()
        .map_or("Block".into(), |n| n.to_string_lossy().into_owned());
    let units = s.editor.doc.units();
    let sum = drift_core::BlockLink::sum_of(&bytes);
    let failed = |e: String| format!("{}: {e}", shown(&path));
    let (import, note) = read_cad(&bytes, &ext, units, unit_arg(a)?, 1.0).map_err(failed)?;
    let (mut ed, skipped) = BlockFile::cad_drawing(&import, units).map_err(failed)?;
    let (mut mended, mut changed) = (None, Vec::new());
    let (mut views, mut view) = (None, None);
    let mut recentred = false;
    if !args::opt_bool(a, "simplify")?.unwrap_or(false)
        && a.get("view").is_some_and(|v| !v.is_null())
    {
        return Err("`view` goes with `simplify`".into());
    }
    if args::opt_bool(a, "simplify")?.unwrap_or(false) {
        // (Copies of copies: until none is left.)
        for _ in 0..8 {
            let copies: std::collections::BTreeSet<_> =
                ed.doc.instances().map(|(id, _)| id).collect();
            if copies.is_empty() {
                break;
            }
            ed.selection.clear();
            ed.selected_instances = copies;
            ed.explode_selected();
        }
        // A sheet of several views (a front, a side, a plan): one of them, if asked for,
        // about its own middle; and all of them listed, to choose from.
        let found = views_of(&ed);
        if found.len() > 1 {
            views = Some(list_views(&found, units));
        }
        match args::opt_f64(a, "view")? {
            // (One view, drawn far from the origin: a block is placed by its own middle,
            // not by a point a sheet's width away.)
            None => {
                if let [only] = &found[..] {
                    let b = only.bounds;
                    let size = (b.max - b.min).max_element();
                    let far =
                        b.min.x > size || b.max.x < -size || b.min.y > size || b.max.y < -size;
                    if far {
                        keep_view(&mut ed, &found, 0);
                        recentred = true;
                    }
                }
            }
            Some(n) => {
                let k = (n >= 1.0 && n.fract() == 0.0)
                    .then_some(n as usize)
                    .filter(|k| *k <= found.len())
                    .ok_or_else(|| {
                        format!(
                            "`view`: {} has {} view(s), numbered from 1",
                            shown(&path),
                            found.len()
                        )
                    })?;
                keep_view(&mut ed, &found, k - 1);
                view = Some(k);
            }
        }
        // Flattened first, if asked: curves on different layers or with different looks
        // never become one, and a block for placing wants neither.
        let flattened = match args::opt_bool(a, "flatten")?.unwrap_or(false) {
            true => Some(flatten(&mut ed)),
            false => None,
        };
        let (curves, _) = ed.simplify_curves(None);
        let tolerance = match super::simplify::tolerance_arg(a)? {
            Some(t) => t,
            None => drift_edit::editor::Editor::repair_tolerance(&curves),
        };
        let before = super::simplify::counts(&mut ed);
        let mirror = super::simplify::near_mirror(&ed, None, a, true)?;
        let done = ed.simplify(None, &super::simplify::options(tolerance))?;
        let mut v = super::simplify::report(&mut ed, &done, tolerance);
        v["before"] = before;
        // Nearly the same on both sides of a line: made exactly so, unless told not to.
        if let Some(made) = super::simplify::symmetric(&mut ed, None, a, mirror, tolerance)? {
            v["made_symmetric"] = made;
        }
        // Reduced to its outline, if asked: after the mending, which is what makes the
        // closed areas it goes by.
        if args::opt_bool(a, "outline")?.unwrap_or(false) {
            let detail = match args::opt_f64(a, "detail")? {
                None => drift_edit::outline::DETAIL,
                Some(d) if d > 0.0 && d <= 0.5 => d,
                Some(_) => {
                    return Err("`detail` is a part of the whole area: above 0, 0.5 at most".into());
                }
            };
            let done = ed.reduce_to_outline(None, detail).map_err(failed)?;
            v["outlined"] = json!({
                "areas": done.areas,
                "areas_kept": done.kept_areas,
                "curves_removed": done.removed,
                "of_them_bounding_nothing": done.open_removed,
                "gaps_closed": done.closed,
                "curves_cut": done.cut,
                "detail": args::num(detail),
            });
        }
        v["after"] = super::simplify::state(&mut ed);
        if let Some(flattened) = flattened {
            v["flattened"] = flattened;
        }
        changed = done.before;
        mended = Some(v);
    }
    let stem = match view {
        Some(k) => format!("{stem} (view {k})"),
        None => stem,
    };
    let mut file = BlockFile::of_cad_drawing(&ed.doc, &skipped, &stem).map_err(failed)?;
    file.notes.extend(note);
    if recentred {
        file.notes
            .push("it was drawn far from the origin: the block's base point is its middle".into());
    }
    let b = ed.bounds();
    if !b.is_empty() {
        let d = b.max - b.min;
        file.notes.push(format!("it is {}", size_text(units, d)));
    }
    Ok(Mended {
        path,
        sum,
        file,
        report: mended,
        changed,
        views,
    })
}

/// A view of a sheet: curves that are together, apart from the rest.
struct View {
    curves: Vec<drift_core::EntityId>,
    bounds: drift_core::Bounds,
}

/// Curves are of one view where their boxes are within this part of the sheet's size of
/// each other; and a view smaller than this part of the largest one is a stray mark, no
/// view.
const VIEW_GAP: f64 = 0.02;
const VIEW_LEAST: f64 = 0.05;

/// The views a drawing holds, in reading order (rows from the top, each from the left).
fn views_of(ed: &drift_edit::editor::Editor) -> Vec<View> {
    let doc = &ed.doc;
    let curves: Vec<(drift_core::EntityId, drift_core::Bounds)> = doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .filter_map(|(id, _)| Some((id, doc.shape(id)?.bounds())))
        .filter(|(_, b)| b.min.is_finite() && b.max.is_finite())
        .collect();
    let mut all = drift_core::Bounds::EMPTY;
    for (_, b) in &curves {
        all.include(b.min);
        all.include(b.max);
    }
    if curves.is_empty() {
        return Vec::new();
    }
    let size = (all.max - all.min).max_element();
    let gap = DVec2::splat(size * VIEW_GAP);
    let index = drift_geom::BoxIndex::new(curves.iter().map(|c| c.1));
    // (Each curve's group is the one its group's first curve is in.)
    let mut of: Vec<usize> = (0..curves.len()).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    for (i, (_, b)) in curves.iter().enumerate() {
        let reach = drift_core::Bounds {
            min: b.min - gap,
            max: b.max + gap,
        };
        for j in index.near(&reach) {
            let (x, y) = (root(&mut of, i), root(&mut of, j));
            if x != y {
                of[x.max(y)] = x.min(y);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, View> = Default::default();
    for (i, (id, b)) in curves.iter().enumerate() {
        let view = groups.entry(root(&mut of, i)).or_insert(View {
            curves: Vec::new(),
            bounds: drift_core::Bounds::EMPTY,
        });
        view.curves.push(*id);
        view.bounds.include(b.min);
        view.bounds.include(b.max);
    }
    let extent = |v: &View| (v.bounds.max - v.bounds.min).max_element();
    let mut views: Vec<View> = groups.into_values().collect();
    let largest = views.iter().map(extent).fold(0.0, f64::max);
    views.retain(|v| extent(v) >= largest * VIEW_LEAST);
    // Rows: a view is in the row of the highest view left that it is beside.
    views.sort_by(|a, b| b.bounds.max.y.total_cmp(&a.bounds.max.y));
    let mut rows: Vec<Vec<View>> = Vec::new();
    for view in views {
        let middle = view.bounds.center().y;
        match rows.last_mut() {
            Some(row) if row.iter().any(|v| middle >= v.bounds.min.y) => row.push(view),
            _ => rows.push(vec![view]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.bounds.min.x.total_cmp(&b.bounds.min.x));
    }
    rows.into_iter().flatten().collect()
}

/// The views as a tool lists them.
fn list_views(views: &[View], units: Units) -> Value {
    let list: Vec<Value> = views
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let b = v.bounds;
            json!({
                "view": k + 1,
                "curves": v.curves.len(),
                "size": size_text(units, b.max - b.min),
                "bounds": [args::num(b.min.x), args::num(b.min.y), args::num(b.max.x), args::num(b.max.y)],
            })
        })
        .collect();
    json!(list)
}

/// Leave the drawing with view `keep` of `views` alone, its middle at the origin.
fn keep_view(ed: &mut drift_edit::editor::Editor, views: &[View], keep: usize) {
    let kept: std::collections::HashSet<_> = views[keep].curves.iter().copied().collect();
    let doc = &mut ed.doc;
    let others: Vec<_> = doc
        .iter()
        .filter(|(id, e)| !e.kind.is_point() && !kept.contains(id))
        .map(|(id, _)| id)
        .collect();
    doc.begin();
    doc.delete(others);
    let unused: Vec<_> = doc
        .iter()
        .filter(|(id, e)| e.kind.is_point() && doc.users_of(*id).next().is_none())
        .map(|(id, _)| id)
        .collect();
    doc.delete(unused);
    let points: Vec<_> = doc
        .iter()
        .filter(|(_, e)| e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    doc.translate(points, -views[keep].bounds.center());
    ed.commit_import("View");
}

/// A file's blocks as [`read_blocks_mended`] read them.
pub(super) struct Mended {
    pub path: PathBuf,
    pub sum: u64,
    pub file: drift_edit::block_files::BlockFile,
    /// What mending did, where it was asked for.
    pub report: Option<Value>,
    /// The curves it changed, as they were: to show under the block.
    pub changed: Vec<drift_core::Shape>,
    /// The views the file holds, where it holds several.
    pub views: Option<Value>,
}

/// The link of a block read from the file at `path` (which holds `sum`): the file in full,
/// and from the drawing's folder once the drawing has one.
pub(super) fn link_to(s: &Session, path: &Path, block: String, sum: u64) -> drift_core::BlockLink {
    let relative = s
        .path
        .as_deref()
        .and_then(Path::parent)
        .and_then(|dir| drift_platform::relative::relative_to(path, dir))
        .unwrap_or_default();
    drift_core::BlockLink {
        path: shown(path),
        relative,
        block,
        sum: Some(sum),
    }
}

/// Where the file `link` names is: from the drawing's folder first, then by its full path
/// (each inside the session's folder).
pub(super) fn linked_path(s: &Session, link: &drift_core::BlockLink) -> Result<String, String> {
    let from_drawing = s
        .path
        .as_deref()
        .and_then(Path::parent)
        .and_then(|dir| drift_platform::relative::from_folder(dir, &link.relative))
        .filter(|p| p.exists());
    match from_drawing {
        Some(p) => Ok(p.to_string_lossy().into_owned()),
        None if !link.path.is_empty() => Ok(link.path.clone()),
        None => Err("the block's link names no file".into()),
    }
}

/// Whether the file at `raw` is the session's own drawing.
pub(super) fn is_own_file(s: &Session, raw: &str) -> bool {
    let Ok(path) = resolve(s, raw, true) else {
        return false;
    };
    s.path.as_deref().is_some_and(|own| same_file(own, &path))
}
