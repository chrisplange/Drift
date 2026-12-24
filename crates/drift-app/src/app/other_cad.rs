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

/// What to say of the file called `name` if it is one Drift can't read but knows; with the
/// preference to tick first unless 3D `models` are on.
pub(crate) fn refusal(name: &str, models: bool) -> Option<String> {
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

impl DriftApp {
    /// Files were dropped on the window. The first Drift can read is opened, whatever came
    /// before it; the status bar says which one can't be read, and what to export instead.
    pub(crate) fn drop_files(&mut self, paths: Vec<FilePath>, now: f64) {
        let mut refused = Vec::new();
        let mut readable = Vec::new();
        let mut error = false;
        for path in paths {
            let name = drift_platform::file_name(&path);
            if let Some(said) = refusal(&name, self.model_views) {
                error = true;
                refused.push(said);
            } else if drift_io::model::is_model(&name) && !self.model_views {
                refused.push(model_ui::OFF.to_owned());
            } else {
                readable.push(path);
            }
        }
        if cfg!(target_arch = "wasm32") {
            // The browser gives a dropped file no path to read it by: File → Import and Open
            // take it there. What can't be read either way is still said.
            if !error {
                return;
            }
            readable.clear();
        }
        let mut said = Vec::new();
        if readable.len() > 1 {
            let name = drift_platform::file_name(&readable[0]);
            said.push(format!("Several files were dropped: only {name} is opened"));
        }
        let more = refused.len().saturating_sub(1);
        if let Some(mut first) = refused.into_iter().next() {
            match more {
                0 => {}
                1 => first += "; 1 more file wasn't opened either",
                n => first += &format!("; {n} more files weren't opened either"),
            }
            // (Reading the file that is opened may say something in the next frame.)
            self.refused = (!readable.is_empty()).then(|| first.clone());
            said.push(first);
        }
        if !said.is_empty() {
            self.set_status(said.join(" · "), error, now);
        }
        if let Some(path) = readable.into_iter().next() {
            self.drop_file(path);
        }
    }

    /// Put `refused`, what was said of files dropped in the last frame, after what opening the
    /// one beside them has said since, if it has said anything (`before` is what was said then).
    pub(crate) fn keep_refused(&mut self, refused: String, before: Option<&str>, now: f64) {
        let Some(said) = self
            .status
            .as_ref()
            .filter(|s| before != Some(s.text.as_str()))
        else {
            return;
        };
        let said = format!("{} · {refused}", said.text);
        self.set_status(said, true, now);
    }
}
