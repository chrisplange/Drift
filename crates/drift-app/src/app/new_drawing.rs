//! What a new drawing starts with on this computer, beyond its rules: its units (Preferences →
//! New drawings use, #495), its title block logo (#429) and the title block template new
//! sheets get (#445). Kept in eframe's storage with the app's other settings.

use std::sync::Arc;

use drift_core::{Document, TitleBlockTemplate, Units};
use drift_io::model::Angle;

/// Which units new drawings start in ("metric" or "imperial").
const KEY_UNITS: &str = "drift.new_units";
/// The title block logo new drawings start with, as SVG text ("" for none).
const KEY_LOGO: &str = "drift.default_logo";
/// The title block template new sheets start with, as a `.drifttb` file ("" for none).
const KEY_TITLE_BLOCK: &str = "drift.default_title_block";
/// How views from a 3D model are laid out ("third" or "first" angle).
const KEY_PROJECTION: &str = "drift.projection";
/// How sections of 3D models hatch their materials: a line each, the pattern and the material.
const KEY_HATCHES: &str = "drift.material_hatches";

/// The units a new drawing starts in: millimetres, or architectural feet and inches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum NewUnits {
    #[default]
    Metric,
    Imperial,
}

impl NewUnits {
    pub(crate) fn units(self) -> Units {
        match self {
            NewUnits::Metric => Units::metric(),
            NewUnits::Imperial => Units::architectural(),
        }
    }

    /// Metric or imperial, as `units` are.
    pub(crate) fn of(units: Units) -> Self {
        if units.length.is_metric() {
            NewUnits::Metric
        } else {
            NewUnits::Imperial
        }
    }

    fn key(self) -> &'static str {
        match self {
            NewUnits::Metric => "metric",
            NewUnits::Imperial => "imperial",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "metric" => Some(NewUnits::Metric),
            "imperial" => Some(NewUnits::Imperial),
            _ => None,
        }
    }

    /// By a locale name (`en_US.UTF-8`, `en-US`): imperial for the United States, metric
    /// otherwise.
    pub(crate) fn from_locale(name: &str) -> Self {
        let name = name.trim().to_ascii_lowercase().replace('-', "_");
        let tag = name.split(['.', '@']).next().unwrap_or_default();
        if tag.split('_').nth(1) == Some("us") {
            NewUnits::Imperial
        } else {
            NewUnits::Metric
        }
    }

    /// The first run's choice (only asked when no choice is kept): by the system's settings.
    /// Windows: the Region setting's measurement system, else its locale; macOS: the
    /// measurement units, else the locale; then the first of `LC_ALL`, `LC_MEASUREMENT`,
    /// `LC_MESSAGES` and `LANG` that is set. Metric when nothing says (and in the browser).
    /// Tests always start metric, whatever machine they run on.
    fn by_locale() -> Self {
        if cfg!(test) {
            return NewUnits::Metric;
        }
        Self::by_system()
            .or_else(Self::by_env)
            .unwrap_or(NewUnits::Metric)
    }

    fn by_env() -> Option<Self> {
        ["LC_ALL", "LC_MEASUREMENT", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.trim().is_empty())
            .map(|v| Self::from_locale(&v))
    }

    /// Windows: the Region setting's `iMeasure` (0 metric, 1 US) or else its `LocaleName`.
    #[cfg(windows)]
    fn by_system() -> Option<Self> {
        system_setting("iMeasure")
            .and_then(|v| from_imeasure(&v))
            .or_else(|| system_setting("LocaleName").map(|v| Self::from_locale(&v)))
    }

    /// macOS: `AppleMeasurementUnits` (Inches or Centimeters), or else `AppleLocale`.
    #[cfg(target_os = "macos")]
    fn by_system() -> Option<Self> {
        system_setting("AppleMeasurementUnits")
            .and_then(|v| from_apple_units(&v))
            .or_else(|| system_setting("AppleLocale").map(|v| Self::from_locale(&v)))
    }

    /// Elsewhere the locale's environment variables say (the browser has none: metric).
    #[cfg(not(any(windows, target_os = "macos")))]
    fn by_system() -> Option<Self> {
        None
    }
}

/// One of Windows' regional settings: `reg query "HKCU\Control Panel\International"`.
#[cfg(windows)]
fn system_setting(name: &str) -> Option<String> {
    use std::os::windows::process::CommandExt as _;
    // Without a console window flashing up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Windows' own reg.exe, not whichever `reg` comes first on the search path.
    let reg = std::path::PathBuf::from(
        std::env::var_os("SystemRoot")
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| r"C:\Windows".into()),
    )
    .join("System32")
    .join("reg.exe");
    std::process::Command::new(&reg)
        .args(["query", r"HKCU\Control Panel\International", "/v", name])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| reg_value(&String::from_utf8_lossy(&o.stdout), name))
}

/// One of macOS's global settings: `defaults read -g`.
#[cfg(target_os = "macos")]
fn system_setting(name: &str) -> Option<String> {
    std::process::Command::new("defaults")
        .args(["read", "-g", name])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// The system's locale (`en-US`, `de_DE.UTF-8`), if it says.
fn system_locale() -> Option<String> {
    #[cfg(windows)]
    let system = system_setting("LocaleName");
    #[cfg(target_os = "macos")]
    let system = system_setting("AppleLocale");
    #[cfg(not(any(windows, target_os = "macos")))]
    let system: Option<String> = None;
    system.or_else(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.trim().is_empty())
    })
}

/// The projection angle drawings are made in where `locale` is from: third in North America,
/// Japan, Australia and the like, first in the rest of the world, third where it names no place.
fn projection_of(locale: &str) -> Angle {
    let locale = locale.trim().to_ascii_lowercase().replace('-', "_");
    let tag = locale.split(['.', '@']).next().unwrap_or_default();
    // (After the language, and a script if there is one: `zh_hant_tw`.)
    let place = tag.split('_').skip(1).find(|p| p.len() == 2);
    match place {
        None | Some("us" | "ca" | "mx" | "jp" | "kr" | "tw" | "au" | "nz" | "ph") => Angle::Third,
        Some(_) => Angle::First,
    }
}

fn angle_key(angle: Angle) -> &'static str {
    match angle {
        Angle::Third => "third",
        Angle::First => "first",
    }
}

fn parse_angle(text: &str) -> Option<Angle> {
    [Angle::Third, Angle::First]
        .into_iter()
        .find(|a| angle_key(*a) == text)
}

/// The value of `name` in `reg query` output (a line `    name    REG_SZ    value`).
#[cfg(any(windows, test))]
fn reg_value(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        if !words.next()?.eq_ignore_ascii_case(name) || !words.next()?.starts_with("REG_") {
            return None;
        }
        let value = words.collect::<Vec<_>>().join(" ");
        (!value.is_empty()).then_some(value)
    })
}

/// Windows' `iMeasure`: 0 metric, 1 US.
#[cfg(any(windows, test))]
fn from_imeasure(value: &str) -> Option<NewUnits> {
    match value.trim() {
        "0" => Some(NewUnits::Metric),
        "1" => Some(NewUnits::Imperial),
        _ => None,
    }
}

/// macOS's `AppleMeasurementUnits`.
#[cfg(any(target_os = "macos", test))]
fn from_apple_units(value: &str) -> Option<NewUnits> {
    match value.trim() {
        "Inches" => Some(NewUnits::Imperial),
        "Centimeters" => Some(NewUnits::Metric),
        _ => None,
    }
}

/// What new drawings start with (see the module's note).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NewDrawing {
    pub(crate) units: NewUnits,
    /// The title block logo, as SVG text ("" for none): the last one chosen for a drawing.
    /// Removing a drawing's logo leaves it; Preferences clears or replaces it.
    pub(crate) logo: String,
    /// The title block template new sheets start with: the last one loaded into a drawing,
    /// or picked in Preferences. `None`: the built-in modern strip.
    pub(crate) title_block: Option<Arc<TitleBlockTemplate>>,
    /// How views from a 3D model are laid out: as they last were, or as set in Preferences.
    pub(crate) projection: Angle,
    /// How a section of a 3D model hatches what is of each material: as it last did.
    pub(crate) hatches: MaterialHatches,
    /// The logos chosen for drawings, newest last, and those whose choice was undone: undo
    /// and redo of the choice take the default back and forth with it.
    chosen: Vec<LogoChoice>,
    undone: Vec<LogoChoice>,
}

/// The hatch pattern last chosen for each material of a 3D model, by the material's name. The
/// latest are last.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MaterialHatches(Vec<(String, String)>);

impl MaterialHatches {
    /// More than this aren't kept: the oldest go.
    const KEPT: usize = 300;

    /// The pattern last chosen for `material`.
    pub(crate) fn of(&self, material: &str) -> Option<&str> {
        let kept = self.0.iter().find(|(name, _)| name == material);
        kept.map(|(_, pattern)| pattern.as_str())
    }

    /// Keep the pattern chosen for `material`, or none for the usual one.
    pub(crate) fn keep(&mut self, material: &str, pattern: Option<&str>) {
        self.0.retain(|(name, _)| name != material);
        // (A line each: a name that would break it isn't kept.)
        let plain = |text: &str| !text.is_empty() && !text.contains(char::is_control);
        if let Some(pattern) = pattern.filter(|p| plain(p) && plain(material)) {
            self.0.push((material.to_owned(), pattern.to_owned()));
        }
        let over = self.0.len().saturating_sub(Self::KEPT);
        self.0.drain(..over);
    }

    fn load(text: &str) -> Self {
        let mut kept = Self::default();
        for (pattern, material) in text.lines().filter_map(|line| line.split_once('\t')) {
            kept.keep(material, Some(pattern));
        }
        kept
    }

    fn save(&self) -> String {
        let line = |(material, pattern): &(String, String)| format!("{pattern}\t{material}\n");
        self.0.iter().map(line).collect()
    }
}

/// A logo chosen for a drawing, and the default it replaced.
#[derive(Clone, Debug, PartialEq)]
struct LogoChoice {
    before: String,
    chosen: String,
}

impl NewDrawing {
    /// As saved; a first run's units follow the system's locale.
    pub(crate) fn load(storage: &dyn eframe::Storage) -> Self {
        let units = storage
            .get_string(KEY_UNITS)
            .and_then(|v| NewUnits::parse(&v))
            .unwrap_or_else(NewUnits::by_locale);
        // (One this Drift can't read is dropped rather than given to every new drawing.)
        let logo = storage
            .get_string(KEY_LOGO)
            .filter(|svg| !svg.is_empty() && drift_draft::logo::parse(svg).is_ok())
            .unwrap_or_default();
        let title_block = storage
            .get_string(KEY_TITLE_BLOCK)
            .and_then(|text| drift_io::title_blocks::load_title_block(&text).ok())
            .map(|(t, _)| Arc::new(t));
        // (Tests start in third angle, whatever machine they run on.)
        let projection = storage
            .get_string(KEY_PROJECTION)
            .and_then(|v| parse_angle(&v))
            .or_else(|| {
                (!cfg!(test))
                    .then(system_locale)
                    .flatten()
                    .map(|l| projection_of(&l))
            })
            .unwrap_or_default();
        let hatches = storage.get_string(KEY_HATCHES).unwrap_or_default();
        Self {
            units,
            logo,
            title_block,
            projection,
            hatches: MaterialHatches::load(&hatches),
            ..Self::default()
        }
    }

    /// A logo chosen for a drawing: new drawings start with it too. One the drawing `had`
    /// already makes no undo step, so there is no choice to undo either.
    pub(crate) fn choose_logo(&mut self, svg: &str, had: bool) {
        let before = std::mem::replace(&mut self.logo, svg.to_owned());
        if had {
            return;
        }
        self.chosen.push(LogoChoice {
            before,
            chosen: svg.to_owned(),
        });
        self.undone.clear();
    }

    /// The default set in Preferences (cleared, or the open drawing's).
    pub(crate) fn set_logo(&mut self, svg: String) {
        self.logo = svg;
        self.chosen.clear();
        self.undone.clear();
    }

    /// An undo (or redo) changed the drawing's logo `from` one `to` another. Undoing a
    /// choice puts back the default it replaced, if the default is still the logo undone;
    /// redoing it makes it the default again, if that is still the one it replaced.
    fn logo_stepped(&mut self, from: &str, to: &str, undo: bool) {
        if undo {
            if let Some(c) = self.chosen.pop_if(|c| c.chosen == from) {
                if self.logo == c.chosen {
                    self.logo = c.before.clone();
                }
                self.undone.push(c);
            }
        } else if let Some(c) = self.undone.pop_if(|c| c.chosen == to) {
            if self.logo == c.before {
                self.logo = c.chosen.clone();
            }
            self.chosen.push(c);
        }
    }

    pub(crate) fn save(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string(KEY_UNITS, self.units.key().into());
        storage.set_string(KEY_LOGO, self.logo.clone());
        storage.set_string(KEY_PROJECTION, angle_key(self.projection).into());
        storage.set_string(KEY_HATCHES, self.hatches.save());
        let title_block = self
            .title_block
            .as_deref()
            .map(|t| drift_io::title_blocks::save_title_block(t, None))
            .unwrap_or_default();
        storage.set_string(KEY_TITLE_BLOCK, title_block);
    }

    /// Give `doc`, a new drawing, what new drawings start with.
    pub(crate) fn apply(&self, doc: &mut Document) {
        doc.set_units(self.units.units());
        // A drawing in feet and inches is dimensioned as architects do (ticks, 3/32" text);
        // one in millimetres by ISO 129, as it may as well be a part as a plan.
        let was = doc.draft_style();
        let style = match self.units {
            NewUnits::Imperial => drift_core::DraftStyle::architectural(true),
            NewUnits::Metric => drift_core::DraftStyle::iso(),
        };
        doc.set_draft_style(drift_core::DraftStyle {
            scale: was.scale,
            ..style
        });
        // And its title blocks have the fields of the same trade.
        let mut project = doc.project().clone();
        project.fields = match self.units {
            NewUnits::Imperial => drift_core::FieldSet::Architectural,
            NewUnits::Metric => drift_core::FieldSet::Mechanical,
        };
        doc.set_project(project);
        doc.set_logo(self.logo.clone());
    }
}

impl crate::DriftApp {
    /// Undo (or redo) a step; one that changed the logo chosen for the drawing takes the
    /// default with it (see [`NewDrawing::logo_stepped`]).
    pub(crate) fn step_history(&mut self, undo: bool) {
        let before = self.drawing.editor.doc.logo().to_owned();
        let was = self.drawing.editor.doc.clone();
        let views = self.views_followed();
        let names = self.drawing.editor.doc.project().file_names.clone();
        if undo {
            self.drawing.editor.undo();
        } else {
            self.drawing.editor.redo();
        }
        self.follow_stepped_sheets(&was);
        // (Its ticks are by the sheets' ids, which a step may have moved them between.)
        if self.drawing.output_dialog.is_some() || self.cad_dialog {
            self.refill_output_dialog();
            self.follow_file_names(&names);
        }
        self.follow_stepped_views(views);
        let after = self.drawing.editor.doc.logo();
        if after != before {
            let after = after.to_owned();
            self.new_drawing.logo_stepped(&before, &after, undo);
        }
    }

    /// Whether the drawing open now is a new one nothing has been done to: started as new
    /// (not opened or restored), no file, nothing to save, nothing in it.
    pub(crate) fn untouched_new_drawing(&self) -> bool {
        let doc = &self.drawing.editor.doc;
        self.drawing.from_new
            && self.drawing.file.path.is_none()
            && !self.is_dirty()
            && doc.is_empty()
            && doc.texts().next().is_none()
            && doc.underlays().next().is_none()
    }

    /// A drawing kept from last time was just restored. The session doesn't say whether it was
    /// started as a new one: one still named Untitled, with no file, nothing to save and
    /// nothing in it, was (an opened file keeps its own name, also in the browser, where it
    /// has no path). That one starts as new drawings do now.
    pub(crate) fn kept_blank_restored(&mut self) {
        self.drawing.from_new = self.drawing.file.name == crate::UNTITLED;
        self.refresh_untouched_drawing();
    }

    /// Give the drawing open now what new drawings start with, if it is an untouched new one
    /// (it stays clean): after the choice changes, and for a blank drawing restored at start.
    pub(crate) fn refresh_untouched_drawing(&mut self) {
        if !self.untouched_new_drawing() {
            return;
        }
        self.new_drawing.apply(&mut self.drawing.editor.doc);
        self.drawing.file.clean_revision = Some(self.drawing.editor.doc.revision());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_materials_hatch_is_kept_by_its_name() {
        let mut kept = MaterialHatches::default();
        kept.keep("Brick, red #2", Some("BRICK"));
        kept.keep("Steel", Some("ANSI32"));
        kept.keep("Brick, red #2", Some("CMU-RUNNING"));
        // (Nothing that would break its line.)
        kept.keep("two\nlines", Some("SAND"));
        kept.keep("Sand", Some(""));
        let again = MaterialHatches::load(&kept.save());
        assert_eq!(again, kept);
        assert_eq!(again.of("Brick, red #2"), Some("CMU-RUNNING"));
        assert_eq!((again.of("steel"), again.of("Sand")), (None, None));
        kept.keep("Steel", None);
        assert_eq!(kept.of("Steel"), None);
        // The oldest go when there are very many.
        for i in 0..1000 {
            kept.keep(&format!("m{i}"), Some("SAND"));
        }
        assert_eq!(kept.0.len(), MaterialHatches::KEPT);
        assert_eq!((kept.of("m0"), kept.of("m999")), (None, Some("SAND")));
        assert_eq!(MaterialHatches::load("no tab\n\t\n"), Default::default());
    }

    #[test]
    fn the_projection_angle_follows_the_region() {
        for name in [
            "en_US.UTF-8",
            "en-CA",
            "ja_JP",
            "zh-Hant-TW",
            "C",
            "POSIX",
            "en",
            "",
        ] {
            assert_eq!(projection_of(name), Angle::Third, "{name}");
        }
        for name in ["en-GB", "de_DE.UTF-8", "zh-Hans-CN", "fr_FR@euro"] {
            assert_eq!(projection_of(name), Angle::First, "{name}");
        }
        for angle in [Angle::Third, Angle::First] {
            assert_eq!(parse_angle(angle_key(angle)), Some(angle));
        }
    }

    #[test]
    fn us_locales_are_imperial() {
        for name in [
            "en_US.UTF-8",
            "en_US",
            "en-US",
            "EN_us.utf8",
            "en_US@euro",
            "es_US",
        ] {
            assert_eq!(NewUnits::from_locale(name), NewUnits::Imperial, "{name}");
        }
        for name in [
            "en_GB.UTF-8",
            "de_DE",
            "C",
            "POSIX",
            "",
            "en",
            "en_USA",
            "us",
        ] {
            assert_eq!(NewUnits::from_locale(name), NewUnits::Metric, "{name}");
        }
    }

    /// Windows' `reg query` output, as it prints it.
    #[test]
    fn windows_region_settings_are_read() {
        let out = |name: &str, kind: &str, value: &str| {
            format!(
                "\r\nHKEY_CURRENT_USER\\Control Panel\\International\r\n    {name}    {kind}    \
                 {value}\r\n\r\n"
            )
        };
        let us = out("iMeasure", "REG_SZ", "1");
        assert_eq!(reg_value(&us, "iMeasure").as_deref(), Some("1"));
        assert_eq!(
            reg_value(&us, "iMeasure").and_then(|v| from_imeasure(&v)),
            Some(NewUnits::Imperial)
        );
        let metric = out("iMeasure", "REG_SZ", "0");
        assert_eq!(
            reg_value(&metric, "iMeasure").and_then(|v| from_imeasure(&v)),
            Some(NewUnits::Metric)
        );
        assert_eq!(from_imeasure("2"), None);
        let locale = out("LocaleName", "REG_SZ", "en-US");
        assert_eq!(
            reg_value(&locale, "LocaleName").map(|v| NewUnits::from_locale(&v)),
            Some(NewUnits::Imperial)
        );
        let locale = out("LocaleName", "REG_SZ", "en-GB");
        assert_eq!(
            reg_value(&locale, "LocaleName").map(|v| NewUnits::from_locale(&v)),
            Some(NewUnits::Metric)
        );
        // Another value, an empty one, or an error message: nothing read.
        assert_eq!(reg_value(&locale, "iMeasure"), None);
        assert_eq!(reg_value(&out("iMeasure", "REG_SZ", ""), "iMeasure"), None);
        assert_eq!(
            reg_value(
                "ERROR: The system was unable to find the specified registry key or value.",
                "iMeasure"
            ),
            None
        );
    }

    /// macOS's `defaults read -g` output.
    #[test]
    fn macos_measurement_units_are_read() {
        assert_eq!(from_apple_units("Inches\n"), Some(NewUnits::Imperial));
        assert_eq!(from_apple_units("Centimeters\n"), Some(NewUnits::Metric));
        assert_eq!(from_apple_units(""), None);
        assert_eq!(NewUnits::from_locale("en_US\n"), NewUnits::Imperial);
        assert_eq!(NewUnits::from_locale("fr_FR"), NewUnits::Metric);
    }

    #[test]
    fn units_keys_round_trip() {
        for u in [NewUnits::Metric, NewUnits::Imperial] {
            assert_eq!(NewUnits::parse(u.key()), Some(u));
            assert_eq!(NewUnits::of(u.units()), u);
        }
        assert_eq!(NewUnits::parse("furlongs"), None);
    }
}
