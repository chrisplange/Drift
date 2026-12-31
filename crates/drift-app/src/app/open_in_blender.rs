//! File → Export → Open in Blender: starts Blender with the drawing's link file imported, or with
//! the .blend that follows the drawing already.
//!
//! What is started, and with what, is kept narrow. The program is only ever a Blender found where
//! Blender is installed, or the one chosen in Preferences. The code it runs is [`SCRIPT`], the
//! same for every drawing. What it is told is in arguments of their own after `--`, which Blender
//! leaves alone, and there is no shell to read any of it. Nothing from in a drawing is passed.
//!
//! Two things besides the link file are. Drift's own add-on ([`ADDON`], the files Drift was built
//! with) as a .zip in Drift's own folder, which Blender installs only after asking, or over an
//! older one of its own installing. And the .blend that the add-on said follows the drawing, in a
//! file beside the drawing: a whole path to a file that is there and is named `.blend`, given to
//! Blender as the file to open. Opening it is what double-clicking it would be: whether scripts in
//! it run is Blender's own setting, as it is then.
//!
//! No Blender is started on a .blend that one has open. Drift can't see Blender's windows, so the
//! add-on says so: every two seconds it makes a small file of its own new again, among the
//! system's temporary ones, that names the .blend it has open, and the file beside the drawing
//! says where that is. Drift only reads it: one that is new, and names that .blend, is a Blender
//! that is there. One that has crashed, or is busy for longer, stops saying so, and Open in Blender
//! starts another as before.

use crate::app::document::is_sketch_file;
use crate::*;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// What Blender runs. (The add-on's headless test runs this same file.)
const SCRIPT: &str = include_str!("open_in_blender.py");

/// Drift's own add-on for Blender: every file of `integrations/blender/drift_profiles`, by name.
macro_rules! addon {
    ($($name:literal),* $(,)?) => {
        &[$((
            $name,
            include_str!(concat!("../../../../integrations/blender/drift_profiles/", $name)),
        )),*]
    };
}
const ADDON: &[(&str, &str)] = addon![
    "LICENSE",
    "__init__.py",
    "blender_manifest.toml",
    "convert.py",
    "curves.py",
    "fittings.py",
    "frames.py",
    "materials.py",
    "model.py",
    "obj.py",
    "openings.py",
    "plan.py",
    "rooms.py",
    "solids.py",
    "source.py",
    "storeys.py",
    "ui.py",
];

/// What the add-on calls the file beside a drawing that says which .blend follows it
/// (`Plan.drift-blend.json`), and what that file says it is.
const BLEND_END: &str = "-blend.json";
const BLEND_FORMAT: &str = "drift-blend";
/// A Blender that said it had the .blend open less than this long ago still has (seconds): three
/// of the add-on's beats (`source.BEAT`).
const OPEN_S: f64 = 6.0;
/// What says so is no longer than a path: more isn't read (bytes).
const LONGEST_SAID: u64 = 64 * 1024;

/// The oldest Blender the add-on runs in (its manifest's `blender_version_min`).
const OLDEST: u32 = 5;

/// The Blender chosen in Preferences.
const KEY_BLENDER: &str = "drift.blender";

/// Where the program is in one of Blender's folders (in its app, on macOS).
const PROGRAM: &str = if cfg!(windows) {
    "blender.exe"
} else if cfg!(target_os = "macos") {
    "Contents/MacOS/Blender"
} else {
    "blender"
};

/// How long Preferences goes by what it last found (seconds).
const LOOK_S: f64 = 2.0;

/// Which Blender to open drawings in: kept on this computer.
#[derive(Default)]
pub(crate) struct BlenderApp {
    /// Chosen in Preferences, in place of the one found.
    pub(crate) chosen: Option<PathBuf>,
    /// Where to look for one.
    pub(crate) places: Places,
    /// What Preferences last found, and when.
    seen: Option<(f64, Option<PathBuf>)>,
    /// Where Drift keeps its add-on as a file for Blender to install: its own folder.
    pub(crate) addon_dir: Option<PathBuf>,
    /// Tests: what was started, in place of starting it.
    #[cfg(test)]
    pub(crate) started: Vec<(PathBuf, Launch)>,
    /// Tests: the system won't start it.
    #[cfg(test)]
    pub(crate) refused: bool,
}

/// Where Blender is looked for.
#[derive(Default)]
pub(crate) struct Places {
    /// Folders that hold a folder (or, on macOS, an app) for each Blender: the newest is taken.
    pub(crate) installs: Vec<PathBuf>,
    /// Where the program itself may be.
    pub(crate) programs: Vec<PathBuf>,
}

impl Places {
    /// The usual ones on this computer.
    fn here() -> Self {
        let folder = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let mut places = Self::default();
        if cfg!(windows) {
            for root in ["ProgramW6432", "ProgramFiles"]
                .iter()
                .filter_map(|n| folder(n))
            {
                places.installs.push(root.join("Blender Foundation"));
            }
            if let Some(root) = folder("ProgramFiles(x86)") {
                let steam = root.join("Steam").join("steamapps").join("common");
                places.installs.push(steam);
            }
        } else if cfg!(target_os = "macos") {
            places.installs.push("/Applications".into());
            if let Some(home) = std::env::home_dir() {
                places.installs.push(home.join("Applications"));
            }
        } else {
            // (Never the folder Drift was started in, which a relative one would be.)
            let path = std::env::var_os("PATH").unwrap_or_default();
            places.programs = std::env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .chain(["/usr/local/bin", "/usr/bin", "/snap/bin"].map(PathBuf::from))
                .map(|p| p.join(PROGRAM))
                .collect();
            // Flatpak's, which is started by its app's name.
            let flatpak = Path::new("flatpak/exports/bin/org.blender.Blender");
            places.programs.push(Path::new("/var/lib").join(flatpak));
            if let Some(home) = std::env::home_dir() {
                places
                    .programs
                    .push(home.join(".local/share").join(flatpak));
            }
        }
        places
    }

    /// The Blender to use: the newest there is, the first of those as new. One that is too old
    /// isn't taken, and one that doesn't say how new it is only where no other does.
    pub(crate) fn find(&self) -> Option<PathBuf> {
        let installed = (self.installs.iter())
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flat_map(|entries| entries.flatten())
            .filter(|e| starts_blender(&e.file_name()))
            .map(|e| e.path().join(PROGRAM));
        installed
            .chain(self.programs.iter().cloned())
            .filter(|p| can_be_started(p))
            .map(|p| (version(&p), p))
            .filter(|(version, _)| !too_old(*version))
            .reduce(|best, next| if next.0 > best.0 { next } else { best })
            .map(|(_, program)| program)
    }
}

fn starts_blender(name: &OsStr) -> bool {
    name.to_string_lossy().to_lowercase().starts_with("blender")
}

/// Whether `program` is a file the system would run.
fn can_be_started(program: &Path) -> bool {
    std::fs::metadata(program).is_ok_and(|m| {
        #[cfg(unix)]
        let runs = std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0;
        #[cfg(not(unix))]
        let runs = true;
        m.is_file() && runs
    })
}

/// The version a program's files give, without running it: what its app says of itself (macOS),
/// the folder named for its version that every Blender has beside it, what the folders it is in
/// are called, or the folder a Linux package has for it.
fn version(program: &Path) -> Option<(u32, u32)> {
    // (`/usr/bin/blender` may be a link to one in a folder of its own.)
    let program = std::fs::canonicalize(program).unwrap_or_else(|_| program.to_owned());
    // (A snap's is a link to the program that starts any of them.)
    let folder = program
        .parent()
        .filter(|_| program.file_name().is_some_and(starts_blender));
    app_version(&program)
        .or_else(|| version_folder(folder?))
        .or_else(|| named_version(&program))
        .or_else(|| version_folder(&folder?.parent()?.join("share/blender")))
}

/// The version of the macOS app `program` is in, from its `Contents/Info.plist`.
fn app_version(program: &Path) -> Option<(u32, u32)> {
    let info = std::fs::read_to_string(program.parent()?.parent()?.join("Info.plist")).ok()?;
    let (_, after) = info.split_once("<key>CFBundleShortVersionString</key>")?;
    let (said, _) = after.split_once("<string>")?.1.split_once("</string>")?;
    numbers(said.trim())
}

/// The newest version that a folder in `folder` is named: `5.3`.
fn version_folder(folder: &Path) -> Option<(u32, u32)> {
    let named = |e: std::fs::DirEntry| {
        let name = e.file_name();
        let name = name.to_str().filter(|n| n.contains('.'))?;
        let whole = name.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        numbers(name).filter(|_| whole && e.path().is_dir())
    };
    let entries = std::fs::read_dir(folder).ok()?;
    entries.flatten().filter_map(named).max()
}

/// The version a program's folders are named: `…/Blender 5.3/blender.exe`,
/// `/opt/blender-5.0.1-linux-x64`.
fn named_version(program: &Path) -> Option<(u32, u32)> {
    // (An app of macOS's is three folders up. Further off, a name is somebody's own.)
    program.ancestors().take(4).find_map(|p| {
        let name = p.file_name().filter(|n| starts_blender(n))?;
        let name = name.to_string_lossy();
        numbers(name["blender".len()..].trim_start_matches([' ', '-', '_']))
    })
}

/// The version `text` starts with: `5.3.1-linux-x64`, or `5` alone. (`3D` is none.)
fn numbers(text: &str) -> Option<(u32, u32)> {
    let digits = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    let (major, rest) = text.split_at(digits(text));
    let minor = match rest.strip_prefix('.') {
        Some(rest) => &rest[..digits(rest)],
        None if rest.is_empty() => "0",
        None => return None,
    };
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn too_old(version: Option<(u32, u32)>) -> bool {
    version.is_some_and(|(major, _)| major < OLDEST)
}

/// The Blender that `picked`, chosen in a file picker, stands for: itself, or the program in an
/// app of macOS's. Or why it can't be one.
fn program_in(picked: &Path) -> Result<PathBuf, String> {
    let name = drift_platform::file_name(picked);
    let is_app = picked
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"));
    let program = if is_app {
        picked.join("Contents/MacOS/Blender")
    } else {
        picked.to_owned()
    };
    // (Anything else would only be given arguments it doesn't know.)
    if !name.to_lowercase().contains("blender") || !can_be_started(&program) {
        return Err(format!("{name} isn't Blender: choose the Blender program"));
    }
    if too_old(version(&program)) {
        return Err(format!(
            "That Blender is too old: Drift needs {OLDEST}.0 or later"
        ));
    }
    Ok(program)
}

/// What Blender is started for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Launch {
    /// The drawing's link file, to import or go on following.
    pub(crate) link: PathBuf,
    /// The .blend that follows the drawing, to open first.
    pub(crate) blend: Option<PathBuf>,
    /// Drift's own add-on, as a file to install.
    pub(crate) addon: Option<PathBuf>,
    /// Drift draws views from the model Blender sends back.
    pub(crate) wants_model: bool,
    /// This Drift's own program, for the add-on's Open in Drift to start.
    pub(crate) drift: Option<PathBuf>,
}

/// `key=path` as one argument, the path as it is.
fn keyed(key: &str, path: &Path) -> OsString {
    let mut said = OsString::from(key);
    said.push(path);
    said
}

/// What Blender is started with.
fn arguments(launch: &Launch) -> Vec<OsString> {
    // (A whole path: it can't be read as an option.)
    let mut args: Vec<OsString> = launch.blend.iter().map(Into::into).collect();
    args.extend([
        "--python-expr".into(),
        SCRIPT.into(),
        // Nothing after this is an option to Blender, or a file for it to open.
        "--".into(),
        (&launch.link).into(),
    ]);
    args.extend(launch.addon.as_deref().map(|a| keyed("addon=", a)));
    args.extend(launch.wants_model.then(|| "wants-model".into()));
    args.extend(launch.drift.as_deref().map(|d| keyed("drift=", d)));
    args
}

/// Drift's add-on as a .zip in `dir`, for Blender to install: written when it isn't there as this
/// Drift has it. None where it can't be kept.
fn addon_file(dir: &Path) -> Option<PathBuf> {
    let files: Vec<(String, Vec<u8>)> = ADDON
        .iter()
        .map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec()))
        .collect();
    let zip = drift_io::zip::write(&files)?;
    let path = dir.join("drift_profiles.zip");
    if std::fs::read(&path).is_ok_and(|there| there == zip) {
        return Some(path);
    }
    std::fs::create_dir_all(dir).ok()?;
    std::fs::write(&path, zip).ok()?;
    Some(path)
}

/// The .blend that follows a drawing, and whether a Blender has it open just now.
#[derive(Debug, PartialEq)]
struct Followed {
    blend: PathBuf,
    open: bool,
}

/// The .blend that follows the drawing at `path`, as the add-on said beside it when that was last
/// saved or opened: where it is from the drawing (the two may have been moved together), or else
/// where it was. Only a whole path to a file that is there and is a .blend.
fn blend_beside(path: &Path) -> Option<Followed> {
    let mut said = path.as_os_str().to_owned();
    said.push(BLEND_END);
    let said = std::fs::read_to_string(said).ok()?;
    let said: serde_json::Value = serde_json::from_str(&said).ok()?;
    if said.get("format")?.as_str()? != BLEND_FORMAT {
        return None;
    }
    let folder = std::path::absolute(path).ok()?.parent()?.to_owned();
    let text = |key: &str| said.get(key)?.as_str().filter(|t| !t.is_empty());
    let relative = text("relative").map(|r| folder.join(r));
    let whole = text("blend").map(PathBuf::from);
    let blend = relative.into_iter().chain(whole).find(|blend| {
        let named = blend
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("blend"));
        named && blend.is_absolute() && blend.is_file()
    })?;
    let open = text("open")
        .zip(text("blend"))
        .is_some_and(|(marker, named)| says_open(Path::new(marker), named));
    Some(Followed { blend, open })
}

/// Whether the file at `marker` is a Blender's word that it has the .blend it calls `named` open:
/// said within [`OPEN_S`], and of that .blend (it may have opened another since).
fn says_open(marker: &Path, named: &str) -> bool {
    use std::io::Read as _;
    let Ok(file) = std::fs::File::open(marker) else {
        return false;
    };
    let said_at = file.metadata().and_then(|m| m.modified()).ok();
    // (One from a time to come is a clock that was set back: not to be believed for ever.)
    let new = said_at
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|ago| ago.as_secs_f64() < OPEN_S);
    let mut said = String::new();
    new && file.take(LONGEST_SAID).read_to_string(&mut said).is_ok() && said.trim() == named
}

/// The command that starts `program` for `launch`.
fn command(program: &Path, launch: &Launch) -> std::process::Command {
    use std::process::Stdio;
    let mut command = std::process::Command::new(program);
    command
        .args(arguments(launch))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // In its own folder, not Drift's, which may be the drawing's: nothing there is Blender's.
    if let Some(folder) = program.parent().filter(|p| p.is_dir()) {
        command.current_dir(folder);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Without a console window beside Blender's.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Start `program` for `launch`, and leave it be.
#[cfg_attr(test, allow(dead_code))]
fn start(program: &Path, launch: &Launch) -> std::io::Result<()> {
    let mut child = command(program, launch).spawn()?;
    // (Waited for on the side: a program that has ended lingers until it is.)
    let _ = std::thread::Builder::new()
        .name("blender".into())
        .spawn(move || child.wait());
    Ok(())
}

impl BlenderApp {
    /// (Tests look nowhere until they say where: this computer's Blender isn't theirs.)
    pub(crate) fn new() -> Self {
        Self {
            places: if cfg!(test) {
                Places::default()
            } else {
                Places::here()
            },
            // (Nor is Drift's own folder a test's to write in.)
            addon_dir: drift_platform::crash::data_dir()
                .filter(|_| !cfg!(test))
                .map(|d| d.join("blender")),
            ..Self::default()
        }
    }

    pub(crate) fn load(&mut self, storage: &dyn eframe::Storage) {
        self.chosen = storage
            .get_string(KEY_BLENDER)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
    }

    pub(crate) fn save(&self, storage: &mut dyn eframe::Storage) {
        let chosen = self.chosen.as_deref().map(Path::to_string_lossy);
        storage.set_string(KEY_BLENDER, chosen.unwrap_or_default().into_owned());
    }

    /// The Blender to start, or what to say. One chosen that has gone isn't swapped for another.
    fn program(&self) -> Result<PathBuf, String> {
        const WHERE: &str = "Edit → Preferences → General → Blender";
        match &self.chosen {
            Some(chosen) if chosen.is_file() => Ok(chosen.clone()),
            Some(chosen) => Err(format!(
                "Blender isn't at {} any more: choose it again in {WHERE}",
                chosen.display()
            )),
            None => self.places.find().ok_or_else(|| {
                format!("Blender {OLDEST}.0 or later was not found: choose it in {WHERE}")
            }),
        }
    }

    fn start(&mut self, program: &Path, launch: &Launch) -> std::io::Result<()> {
        #[cfg(test)]
        {
            if self.refused {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            self.started.push((program.to_owned(), launch.clone()));
            Ok(())
        }
        #[cfg(not(test))]
        start(program, launch)
    }
}

impl DriftApp {
    /// File → Export → Open in Blender: link the drawing if it isn't, and start Blender with it.
    pub(crate) fn open_in_blender(&mut self) {
        if let Err(said) = self.try_open_in_blender() {
            self.status_error_next = Some(said);
        }
    }

    fn try_open_in_blender(&mut self) -> Result<(), String> {
        let Some(path) = self.drawing.file.path.clone().filter(|p| is_sketch_file(p)) else {
            return Err("Save the drawing first: Blender opens a file beside it".into());
        };
        // (Before the drawing is linked: with no Blender, nothing is done.)
        let program = self.blender_app.program()?;
        // Whole, so that it can't be read as an option, or from another folder.
        let link = drift_io::blender_link::path_beside(&path);
        let link = std::path::absolute(&link).unwrap_or(link);
        let name = drift_platform::file_name(&link);
        let linked_now = self
            .link_to_blender(&path)
            .map_err(|e| format!("Could not write {name}: {e}"))?;
        let followed = blend_beside(&path);
        let drawing = drift_platform::file_name(&path);
        if let Some(open) = followed.as_ref().filter(|f| f.open) {
            // A Blender has it open: it follows the drawing there, and another one on the same
            // .blend would only be in its way.
            self.status_next = Some(format!(
                "{} is open in Blender already, and follows {drawing} as you work",
                drift_platform::file_name(&open.blend)
            ));
            return Ok(());
        }
        let launch = Launch {
            link,
            blend: followed.map(|f| f.blend),
            addon: (self.blender_app.addon_dir.as_deref()).and_then(addon_file),
            wants_model: self.model_views,
            // (A test is no Drift to start.)
            drift: std::env::current_exe().ok().filter(|_| !cfg!(test)),
        };
        if let Err(e) = self.blender_app.start(&program, &launch) {
            // (Linked only for that, it isn't left so.)
            if linked_now && let Err(e) = self.unlink_from_blender(&path) {
                log::warn!("{name} could not be deleted again: {e}");
            }
            return Err(format!("Could not start {}: {e}", program.display()));
        }
        self.status_next = Some(match &launch.blend {
            Some(blend) => format!(
                "Opening {} in Blender, where {drawing} was left. It follows the drawing as you \
                 work",
                drift_platform::file_name(blend)
            ),
            None => format!("Opening {drawing} in Blender. It follows the drawing as you work"),
        });
        Ok(())
    }

    /// The Blender picked in Preferences → General.
    pub(crate) fn choose_blender(&mut self, picked: &Path) {
        match program_in(picked) {
            Ok(program) => self.blender_app.chosen = Some(program),
            Err(said) => self.status_error_next = Some(said),
        }
    }

    /// Preferences → General → Blender: which one Open in Blender starts.
    pub(crate) fn blender_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Blender");
        let now = app::blender_link::clock();
        let app = &mut self.blender_app;
        let shown = match (&app.chosen, &app.seen) {
            (Some(chosen), _) => Some(chosen.clone()),
            (None, Some((at, found))) if now - at < LOOK_S => found.clone(),
            (None, _) => {
                let found = app.places.find();
                app.seen = Some((now, found.clone()));
                found
            }
        };
        let chosen = app.chosen.is_some();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if chosen
                    && ui
                        .button("Clear")
                        .on_hover_text("Go back to the Blender Drift finds by itself")
                        .clicked()
                {
                    self.blender_app.chosen = None;
                }
                if ui
                    .button("Browse…")
                    .on_hover_text("Choose the Blender program")
                    .clicked()
                {
                    // (Tests hand over the one they choose themselves: no system dialog.)
                    #[cfg(not(test))]
                    self.files.pick_program();
                }
                ui.with_layout(
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| match &shown {
                        Some(program) => {
                            let path = program.to_string_lossy();
                            ui.add(egui::Label::new(path.as_ref()).truncate())
                                .on_hover_text(path.as_ref());
                            if chosen && !program.is_file() {
                                theme::hint(ui, "Not found");
                            }
                        }
                        None => {
                            theme::hint(ui, "Not found: browse to Blender 5.0 or later.");
                        }
                    },
                );
            });
        });
        theme::hint(
            ui,
            if chosen {
                "File → Export → Open in Blender starts this one."
            } else {
                "File → Export → Open in Blender starts the newest one found."
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, gone when it is dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("drift-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            // (macOS's temporary folder is a link to another.)
            Self(if cfg!(unix) {
                std::fs::canonicalize(dir).unwrap()
            } else {
                dir
            })
        }

        fn file(&self, path: &str) -> PathBuf {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        }

        /// A file that can be run, as a program can.
        fn program(&self, path: &str) -> PathBuf {
            let path = self.file(path);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_link_file_is_an_argument_and_never_code() {
        for name in [
            "Plan.drift-link.json",
            "My plan, 2nd floor.drift-link.json",
            "it's \"quoted\" `$(touch x)` %PATH% & more;.drift-link.json",
            "-expr.drift-link.json",
            "--python-exit-code.drift-link.json",
            "'''+__import__('os').system('x')+'''.drift-link.json",
            "Büro 平面図 🏠\nline two.drift-link.json",
        ] {
            let link = Path::new("/home/an architect/plans").join(name);
            let mut launch = Launch {
                link: link.clone(),
                ..Launch::default()
            };
            let command = command(Path::new("/opt/blender-5.3/blender"), &launch);
            assert_eq!(command.get_program(), "/opt/blender-5.3/blender");
            let args: Vec<_> = command.get_args().collect();
            // The code is the same whatever the drawing is called.
            assert_eq!(args[..3], ["--python-expr", SCRIPT, "--"]);
            assert_eq!(args[3..], [link.as_os_str()]);
            // Nor is what else Drift says: the .blend goes before, as the file to open, and the
            // rest after the link file, each an argument of its own.
            let blend = Path::new("/home/an architect/plans").join(name.replace(".json", ".blend"));
            let addon = Path::new("/home/an architect/.drift/blender/drift_profiles.zip");
            launch.blend = Some(blend.clone());
            launch.addon = Some(addon.to_owned());
            launch.wants_model = true;
            let args = arguments(&launch);
            assert_eq!(args[0], blend.as_os_str());
            assert_eq!(args[1..4], ["--python-expr", SCRIPT, "--"]);
            assert_eq!(args[4], link.as_os_str());
            assert_eq!(args[5], keyed("addon=", addon));
            assert_eq!(args[6..], ["wants-model"]);
            let drift = Path::new("/opt/Drift/drift");
            launch.drift = Some(drift.to_owned());
            assert_eq!(arguments(&launch)[7..], [keyed("drift=", drift)]);
        }
    }

    /// The add-on Drift installs is all of the one it was built beside, as a .zip Blender reads.
    #[test]
    fn drifts_own_add_on_is_whole_and_kept_as_a_file() {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../integrations/blender/drift_profiles");
        let mut there: Vec<String> = std::fs::read_dir(&source)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        there.sort();
        let ours: Vec<&str> = ADDON.iter().map(|(name, _)| *name).collect();
        assert_eq!(ours, there, "a file of the add-on isn't in ADDON");
        let dir = Folder::new("blender-addon");
        let kept = dir.0.join("blender");
        let file = addon_file(&kept).unwrap();
        assert_eq!(file, kept.join("drift_profiles.zip"));
        let zip = std::fs::read(&file).unwrap();
        assert!(zip.starts_with(b"PK") && zip.len() > 100_000);
        // Written once: the same Drift leaves it alone, and one it isn't as is put right.
        let written = std::fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(addon_file(&kept), Some(file.clone()));
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            written
        );
        std::fs::write(&file, "an older one").unwrap();
        assert_eq!(addon_file(&kept), Some(file.clone()));
        assert_eq!(std::fs::read(&file).unwrap(), zip);
    }

    #[test]
    fn the_blend_that_follows_a_drawing_is_found_beside_it() {
        let dir = Folder::new("blender-blend");
        let drawing = dir.file("plans/Plan.drift");
        let says = |text: &str| std::fs::write(dir.0.join("plans/Plan.drift-blend.json"), text);
        assert_eq!(blend_beside(&drawing), None);
        let blend = dir.file("plans/models/House.blend");
        let whole = serde_json::json!({
            "format": "drift-blend", "version": 1, "blend": blend, "relative": "",
        });
        says(&whole.to_string()).unwrap();
        let closed = Some(Followed {
            blend: blend.clone(),
            open: false,
        });
        assert_eq!(blend_beside(&drawing), closed);
        // Moved with the drawing, it is the one that is where it was from there.
        let was = serde_json::json!({
            "format": "drift-blend", "version": 1,
            "blend": dir.0.join("elsewhere/House.blend"), "relative": "models/House.blend",
        });
        says(&was.to_string()).unwrap();
        assert_eq!(blend_beside(&drawing), closed);
        // Gone, not a .blend, not that kind of file, or not a file that can be read: none.
        let other = dir.file("plans/models/run.py");
        for said in [
            serde_json::json!({"format": "drift-blend", "blend": dir.0.join("gone.blend")}),
            serde_json::json!({"format": "drift-blend", "blend": other}),
            serde_json::json!({"format": "drift-blend", "relative": "models/run.py"}),
            serde_json::json!({"format": "drift-blend", "blend": "House.blend"}),
            serde_json::json!({"format": "other", "blend": blend}),
            serde_json::json!({"format": "drift-blend", "blend": 7}),
            serde_json::json!([]),
        ] {
            says(&said.to_string()).unwrap();
            assert_eq!(blend_beside(&drawing), None, "{said}");
        }
        says("not json").unwrap();
        assert_eq!(blend_beside(&drawing), None);
    }

    #[test]
    fn a_blend_that_blender_has_open_is_known_by_its_word() {
        let dir = Folder::new("blender-open");
        let drawing = dir.file("Plan.drift");
        let blend = dir.file("House.blend");
        let marker = dir.0.join("drift-blender-1234.open");
        let named = blend.to_string_lossy().into_owned();
        let said = serde_json::json!({
            "format": "drift-blend", "blend": named, "relative": "House.blend", "open": marker,
        });
        std::fs::write(dir.0.join("Plan.drift-blend.json"), said.to_string()).unwrap();
        let open = || blend_beside(&drawing).unwrap().open;
        // Nothing says so: Blender has quit, which takes its word away.
        assert!(!open());
        // Said just now, of this .blend.
        std::fs::write(&marker, &named).unwrap();
        assert!(open());
        // Of another one, which that Blender has opened since.
        std::fs::write(
            &marker,
            dir.0.join("Other.blend").to_string_lossy().as_ref(),
        )
        .unwrap();
        assert!(!open());
        // Long ago: it crashed, or is too busy to say. And never from a time to come.
        std::fs::write(&marker, &named).unwrap();
        let file = std::fs::File::options().write(true).open(&marker).unwrap();
        let now = std::time::SystemTime::now();
        let s = std::time::Duration::from_secs;
        file.set_modified(now - s(60)).unwrap();
        assert!(!open());
        file.set_modified(now + s(3600)).unwrap();
        assert!(!open());
        file.set_modified(now - s(3)).unwrap();
        assert!(open());
        // A folder there is nobody's word.
        drop(file);
        std::fs::remove_file(&marker).unwrap();
        std::fs::create_dir(&marker).unwrap();
        assert!(!open());
    }

    /// The arguments as a program gets them, by way of the system.
    #[cfg(unix)]
    #[test]
    fn a_program_gets_the_path_as_it_is() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = Folder::new("blender args");
        let program = dir.file("Blender 5.3/blender");
        let got = dir.0.join("got");
        std::fs::write(
            &program,
            "#!/bin/sh\npwd > got\nfor a in \"$@\"; do printf '%s\\0' \"$a\" >> got; done\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let link = dir.0.join("-it's \"my\" $(plan)\n; & 図.drift-link.json");
        let launch = Launch {
            link: link.clone(),
            ..Launch::default()
        };
        // (Another test starting a program just then can hold the script open for a moment.)
        let status = loop {
            match command(&program, &launch).status() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::yield_now();
                }
                done => break done.unwrap(),
            }
        };
        assert!(status.success());
        // It runs in its own folder.
        assert!(!got.exists());
        let got = std::fs::read_to_string(dir.0.join("Blender 5.3/got")).unwrap();
        let (folder, args) = got.split_once('\n').unwrap();
        assert_eq!(Path::new(folder), dir.0.join("Blender 5.3"));
        let args: Vec<&str> = args.split_terminator('\0').collect();
        assert_eq!(
            args,
            ["--python-expr", SCRIPT, "--", link.to_str().unwrap()]
        );
    }

    #[test]
    fn the_newest_blender_installed_is_found_and_old_ones_are_not() {
        let dir = Folder::new("blender-installs");
        let places = Places {
            installs: vec![dir.0.join("nowhere"), dir.0.join("Blender Foundation")],
            programs: vec![],
        };
        assert_eq!(places.find(), None);
        // Too old, not Blender, and a folder left behind without its program.
        dir.program(&format!("Blender Foundation/Blender 4.5/{PROGRAM}"));
        dir.program(&format!("Blender Foundation/Other 9.0/{PROGRAM}"));
        dir.file("Blender Foundation/Blender 6.0/readme.txt");
        assert_eq!(places.find(), None);
        let first = dir.program(&format!("Blender Foundation/Blender 5.3/{PROGRAM}"));
        assert_eq!(places.find(), Some(first));
        let newer = dir.program(&format!("Blender Foundation/Blender 5.10/{PROGRAM}"));
        dir.program(&format!("Blender Foundation/Blender 5.4/{PROGRAM}"));
        assert_eq!(places.find(), Some(newer.clone()));
        // One that doesn't say how new it is goes last, and one that does (Steam's, by the folder
        // beside its program) by that.
        let plain = dir.program(&format!("Blender Foundation/Blender/{PROGRAM}"));
        assert_eq!(places.find(), Some(newer.clone()));
        let beside = |version: &str| plain.with_file_name(version).join("scripts");
        std::fs::create_dir_all(beside("4.5")).unwrap();
        assert_eq!(places.find(), Some(newer));
        std::fs::create_dir_all(beside("5.11")).unwrap();
        assert_eq!(places.find(), Some(plain));
    }

    #[test]
    fn a_program_on_the_path_is_found_in_order() {
        let dir = Folder::new("blender-path");
        let places = Places {
            installs: vec![],
            programs: ["a", "blender-4.2.0-linux-x64", "b", "c"]
                .map(|p| dir.0.join(p).join("blender"))
                .to_vec(),
        };
        dir.program("blender-4.2.0-linux-x64/blender");
        assert_eq!(places.find(), None);
        dir.program("c/blender");
        let b = dir.program("b/blender");
        assert_eq!(places.find(), Some(b));
        // A link to an old one is that one.
        #[cfg(unix)]
        {
            let link = dir.0.join("a/blender");
            std::fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(dir.0.join("blender-4.2.0-linux-x64/blender"), &link)
                .unwrap();
            assert!(too_old(version(&link)));
            assert_eq!(places.find(), Some(dir.0.join("b/blender")));
        }
    }

    /// A Linux package's program says nothing itself: its files are in a folder of its version.
    #[cfg(unix)]
    #[test]
    fn a_new_blender_goes_before_an_old_or_unknown_one_earlier_on_the_path() {
        let dir = Folder::new("blender-newest");
        let at = |p: &str| dir.0.join(p).join("blender");
        let places = Places {
            installs: vec![],
            programs: vec![
                at("usr/bin"),
                at("snap/bin"),
                at("opt/blender-5.3.1-linux-x64"),
            ],
        };
        let packaged = dir.program("usr/bin/blender");
        assert_eq!(places.find(), Some(packaged.clone()));
        let newest = dir.program("opt/blender-5.3.1-linux-x64/blender");
        assert_eq!(places.find(), Some(newest.clone()));
        std::fs::create_dir_all(dir.0.join("usr/share/blender/5.4")).unwrap();
        assert_eq!(places.find(), Some(packaged.clone()));
        // One too old isn't taken even for want of another; a snap, which is started by a program
        // that is no Blender, isn't mistaken for it.
        std::fs::rename(
            dir.0.join("usr/share/blender/5.4"),
            dir.0.join("usr/share/blender/4.0"),
        )
        .unwrap();
        assert_eq!(places.find(), Some(newest.clone()));
        std::fs::remove_file(newest).unwrap();
        assert_eq!(places.find(), None);
        assert!(program_in(&packaged).unwrap_err().contains("too old"));
        dir.program("usr/bin/snap");
        std::fs::create_dir_all(dir.0.join("snap/bin")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("usr/bin/snap"), at("snap/bin")).unwrap();
        assert_eq!(places.find(), Some(at("snap/bin")));
        // Nor is a file that can't be run a program.
        std::fs::remove_file(at("snap/bin")).unwrap();
        dir.file("snap/bin/blender");
        assert_eq!(places.find(), None);
        assert!(program_in(&at("snap/bin")).is_err());
    }

    #[test]
    fn a_mac_app_goes_by_the_version_it_says() {
        let dir = Folder::new("blender-plist");
        let program = dir.program("Blender.app/Contents/MacOS/Blender");
        let says = |v: &str| {
            let info = format!(
                "<plist><dict>\n<key>CFBundleShortVersionString</key>\n<string>{v}</string>\n\
                 <key>CFBundleVersion</key><string>9.9</string></dict></plist>"
            );
            std::fs::write(dir.0.join("Blender.app/Contents/Info.plist"), info).unwrap();
            version(&program)
        };
        assert_eq!(version(&program), None);
        assert_eq!(says("5.3.1"), Some((5, 3)));
        assert_eq!(says("4.5.0"), Some((4, 5)));
        assert!(program_in(&dir.0.join("Blender.app")).is_err());
    }

    #[test]
    fn a_number_that_is_no_version_makes_no_blender_too_old() {
        let dir = Folder::new("blender-names");
        for path in [
            "Blender 3D/blender",
            "blender-3d-tools/bin/blender",
            "Blender 2nd/blender",
        ] {
            let program = dir.program(path);
            assert_eq!(program_in(&program), Ok(program.clone()), "{path}");
        }
        for (name, is) in [
            ("5", (5, 0)),
            ("5.10", (5, 10)),
            ("4.5.2-linux-x64", (4, 5)),
        ] {
            assert_eq!(numbers(name), Some(is), "{name}");
        }
        // The version beside the program goes before what somebody called its folder.
        let program = dir.program("Blender 4.5/blender");
        assert!(program_in(&program).is_err());
        std::fs::create_dir_all(program.with_file_name("5.3")).unwrap();
        assert_eq!(program_in(&program), Ok(program.clone()));
    }

    #[test]
    fn the_usual_places_are_whole_paths() {
        let places = Places::here();
        let mut all = places.installs.iter().chain(&places.programs).peekable();
        assert!(all.peek().is_some());
        assert!(all.all(|p| p.is_absolute()));
    }

    #[test]
    fn a_mac_app_stands_for_the_program_in_it() {
        let dir = Folder::new("blender-app");
        let program = dir.program("Blender.app/Contents/MacOS/Blender");
        assert_eq!(program_in(&dir.0.join("Blender.app")), Ok(program));
        let plain = dir.program("blender-5.0.1-linux-x64/blender");
        assert_eq!(program_in(&plain), Ok(plain.clone()));
        let old = dir.program("blender-4.5.0-linux-x64/blender");
        assert!(program_in(&old).unwrap_err().contains("too old"));
        let other = dir.program("notes.app/Contents/MacOS/notes");
        assert!(program_in(&other).unwrap_err().contains("isn't Blender"));
        assert!(program_in(&dir.0.join("Blender Gone.app")).is_err());
    }

    /// The versions here and in the script are the add-on's own.
    #[test]
    fn the_oldest_blender_is_the_add_ons() {
        let manifest =
            include_str!("../../../../integrations/blender/drift_profiles/blender_manifest.toml");
        assert!(manifest.contains(&format!("blender_version_min = \"{OLDEST}.0.0\"")));
        assert!(SCRIPT.contains(&format!("OLDEST = ({OLDEST}, 0, 0)")));
    }
}
