//! CAD files Drift can't read: what each is, and what to export from the program it came from
//! instead. Dropped, opened or picked, one gets a message saying so, and changes nothing.

use crate::app::model_ui;
use crate::*;

/// A kind of file Drift can't read.
struct OtherFile {
    extensions: &'static [&'static str],
    /// Whose files, or in what format: "Drift can't read … files".
    what: &'static str,
    /// The program that writes them, if it is one program.
    program: Option<&'static str>,
    /// What to export instead.
    export: &'static str,
}

/// What a 3D model is exported as for Drift to read (`drift_io::model::EXTENSIONS`).
const MESH: &str = "OBJ or STL";

/// A format that many programs write.
const fn format(extensions: &'static [&'static str], what: &'static str) -> OtherFile {
    OtherFile {
        extensions,
        what,
        program: None,
        export: MESH,
    }
}

/// One program's own files.
const fn program(extensions: &'static [&'static str], name: &'static str) -> OtherFile {
    OtherFile {
        extensions,
        what: name,
        program: Some(name),
        export: MESH,
    }
}

/// Every kind of file with a message of its own (extensions in lower case). None is offered
/// in a file picker.
const OTHER_FILES: &[OtherFile] = &[
    format(&["step", "stp", "p21"], "STEP"),
    format(&["stpz"], "compressed STEP"),
    format(&["igs", "iges"], "IGES"),
    format(&["x_t", "x_b"], "Parasolid"),
    format(&["sat", "sab"], "ACIS"),
    format(&["jt"], "JT"),
    format(&["ifc"], "IFC"),
    format(&["glb", "gltf"], "glTF"),
    format(&["3mf"], "3MF"),
    program(&["sldprt", "sldasm"], "SolidWorks"),
    program(&["f3d"], "Autodesk Fusion"),
    program(&["ipt", "iam"], "Autodesk Inventor"),
    program(&["skp"], "SketchUp"),
    program(&["plasticity"], "Plasticity"),
    program(&["3dm"], "Rhino"),
    program(&["fcstd"], "FreeCAD"),
];

/// Pictures of kinds Drift can't place (a PNG or JPEG it can).
const PICTURES: [&str; 8] = ["gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif"];

/// What to say of the file called `name` that couldn't be read as a drawing, if it isn't
/// called one: what Drift does open.
pub(crate) fn unknown(name: &str) -> Option<String> {
    // (A backup of a drawing is one: `Plan.drift.bak`.)
    let ours = name
        .to_ascii_lowercase()
        .contains(&format!(".{}", drift_io::EXTENSION));
    (!ours).then(|| {
        format!(
            "Could not open {name}: Drift opens Drift, DWG, DXF, SVG, PDF and Illustrator files"
        )
    })
}

/// What to say of the file called `name` if it is one Drift can't read but knows; with the
/// preference to tick first unless 3D `models` are on.
pub(crate) fn refusal(name: &str, models: bool) -> Option<String> {
    if crate::app::import_ui::is_one_of(name, &PICTURES) {
        return Some(format!(
            "Could not open {name}: Drift places PNG and JPEG pictures. Save it as one of those"
        ));
    }
    let (_, ext) = name.rsplit_once('.')?;
    let file = OTHER_FILES
        .iter()
        .find(|f| f.extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)))?;
    let mut said = format!(
        "Could not open {name}: Drift can't read {} files. Export it as {} from {}",
        file.what,
        file.export,
        file.program.unwrap_or("a program that opens it"),
    );
    if !models {
        said += &format!(
            ", and tick {} in Preferences → Experimental",
            model_ui::SWITCH
        );
    }
    Some(said)
}

/// Whether Drift reads the file at `path`, going by its name: a sketch, a drawing or 3D model
/// to import, or a font or hatch pattern for the open sketch.
fn is_read(path: &std::path::Path) -> bool {
    let name = drift_platform::file_name(path).to_ascii_lowercase();
    crate::app::document::is_sketch_file(path)
        || crate::app::import_ui::importable(&name)
        || drift_io::picture::is_picture_name(&name)
        || [FONT_FILE, PAT_FILE]
            .iter()
            .flat_map(|t| t.extensions)
            .any(|e| name.ends_with(&format!(".{e}")))
}

impl DriftApp {
    /// Files were dropped on the window, and one is opened: the first Drift reads, going by
    /// their names, or if there is none the first it doesn't know. A CAD file it can't read
    /// and a 3D model while those are off are passed over, and the status bar says so of one
    /// of them: a CAD file if there is one, with what to export instead.
    pub(crate) fn drop_files(&mut self, paths: Vec<FilePath>, now: f64) {
        let several = paths.len() > 1;
        let mut cad = Vec::new();
        let mut off = Vec::new();
        let mut rest = Vec::new();
        for path in paths {
            let name = drift_platform::file_name(&path);
            if let Some(said) = refusal(&name, self.model_views) {
                cad.push(said);
            } else if drift_io::model::is_model(&name) && !self.model_views {
                off.push(if several {
                    format!("{name} wasn't opened: {}", model_ui::OFF)
                } else {
                    model_ui::OFF.to_owned()
                });
            } else {
                rest.push(path);
            }
        }
        // (The CAD file's message says which preference to tick too.)
        let error = !cad.is_empty();
        let mut more = (cad.len() + off.len()).saturating_sub(1);
        if cfg!(target_arch = "wasm32") {
            // The browser gives a dropped file no path to read it by: File → Import and Open
            // take it there. What can't be read either way is still said.
            if !error {
                return;
            }
            more += rest.len();
            rest.clear();
        }
        let open = rest.iter().find(|p| is_read(p)).or(rest.first()).cloned();
        let mut said = Vec::new();
        if let Some(open) = &open
            && rest.len() > 1
        {
            let name = drift_platform::file_name(open);
            said.push(format!("Several files were dropped: only {name} is opened"));
        }
        if let Some(mut first) = cad.into_iter().chain(off).next() {
            match more {
                0 => {}
                1 => first += "; 1 more file wasn't opened either",
                n => first += &format!("; {n} more files weren't opened either"),
            }
            // (Reading the file that is opened may say something in the next frame.)
            self.refused = open.is_some().then(|| (first.clone(), error));
            said.push(first);
        }
        if !said.is_empty() {
            self.set_status(said.join(" · "), error, now);
        }
        if let Some(path) = open {
            self.drop_file(path);
        }
    }

    /// Put `refused`, what was said of files dropped in the last frame and whether it is an
    /// error, after what opening the one beside them has said since, if it has said anything
    /// (`before` is what was said then).
    pub(crate) fn keep_refused(
        &mut self,
        (refused, error): (String, bool),
        before: Option<&str>,
        now: f64,
    ) {
        let Some(said) = self
            .status
            .as_ref()
            .filter(|s| before != Some(s.text.as_str()))
        else {
            return;
        };
        let error = error || said.error;
        let said = format!("{} · {refused}", said.text);
        self.set_status(said, error, now);
    }
}
