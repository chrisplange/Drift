//! Fonts for sketch text beyond the built-in ones: those that come with Drift, and those
//! installed on the computer. On the desktop the system's fonts are found on first use (a
//! scan of the font folders, kept for the session); in the browser there are none to read,
//! and text keeps to the built-in fonts.
//!
//! The fonts that come with Drift are in `assets/fonts`, each as its makers publish it (no
//! subsetting or renaming: two of them reserve their names for the unmodified fonts), with
//! its licence beside it. All are under the SIL Open Font License 1.1.
//!
//! All seven come with the desktop app. The browser build is held under a size its host
//! takes (see the Web build job's limits), and 2.3 MB of fonts would put it over, so it has
//! three of them (0.6 MB): Geist, Geist Mono and Architects Daughter, which the preset
//! styles are set in. A text in one of the others shows there in the built-in sans and
//! keeps the font's name, as any font the computer hasn't does.

/// A family that comes with Drift: its regular face, and its bold one if it has one.
struct Bundled {
    family: &'static str,
    regular: &'static [u8],
    bold: Option<&'static [u8]>,
}

macro_rules! font {
    ($file:literal) => {
        include_bytes!(concat!("../assets/fonts/", $file))
    };
}

/// The browser build's: three of them (see the top of this file).
#[cfg(target_arch = "wasm32")]
static BUNDLED: [Bundled; 3] = [
    Bundled {
        family: "Architects Daughter",
        regular: font!("ArchitectsDaughter-Regular.ttf"),
        bold: None,
    },
    Bundled {
        family: "Geist",
        regular: font!("Geist-Regular.ttf"),
        bold: Some(font!("Geist-Bold.ttf")),
    },
    Bundled {
        family: "Geist Mono",
        regular: font!("GeistMono-Regular.ttf"),
        bold: Some(font!("GeistMono-Bold.ttf")),
    },
];

/// The families that come with Drift, by name. Clean sans faces, a monospaced one, and two
/// drawn by hand.
#[cfg(not(target_arch = "wasm32"))]
static BUNDLED: [Bundled; 7] = [
    Bundled {
        family: "Architects Daughter",
        regular: font!("ArchitectsDaughter-Regular.ttf"),
        bold: None,
    },
    Bundled {
        family: "Geist",
        regular: font!("Geist-Regular.ttf"),
        bold: Some(font!("Geist-Bold.ttf")),
    },
    Bundled {
        family: "Geist Mono",
        regular: font!("GeistMono-Regular.ttf"),
        bold: Some(font!("GeistMono-Bold.ttf")),
    },
    Bundled {
        family: "Hubot Sans",
        regular: font!("HubotSans-Regular.ttf"),
        bold: Some(font!("HubotSans-Bold.ttf")),
    },
    Bundled {
        family: "Inter",
        regular: font!("Inter-Regular.ttf"),
        bold: Some(font!("Inter-Bold.ttf")),
    },
    Bundled {
        family: "Mona Sans",
        regular: font!("MonaSans-Regular.ttf"),
        bold: Some(font!("MonaSans-Bold.ttf")),
    },
    Bundled {
        family: "Shantell Sans",
        regular: font!("ShantellSans-Regular.ttf"),
        bold: Some(font!("ShantellSans-Bold.ttf")),
    },
];

fn bundled(family: &str) -> Option<&'static Bundled> {
    BUNDLED
        .iter()
        .find(|b| b.family.eq_ignore_ascii_case(family.trim()))
}

/// The families that come with Drift, sorted by name: there on every computer (three of
/// them in the browser build).
pub fn bundled_families() -> Vec<&'static str> {
    BUNDLED.iter().map(|b| b.family).collect()
}

/// Whether a family is one that comes with Drift.
pub fn is_bundled(family: &str) -> bool {
    bundled(family).is_some()
}

/// The families installed, sorted by name. Empty in the browser.
pub fn families() -> Vec<String> {
    imp::families()
}

/// The regular face of a family: the font file's bytes and the face's index in it (font
/// collections hold several). `None` if the family isn't installed.
pub fn load(family: &str) -> Option<(Vec<u8>, u32)> {
    // (One that comes with Drift is the same everywhere, whatever is installed by its name.)
    if let Some(b) = bundled(family) {
        return Some((b.regular.to_vec(), 0));
    }
    imp::load(family)
}

/// The bold face of a family, if it has one of its own.
pub fn load_bold(family: &str) -> Option<(Vec<u8>, u32)> {
    if let Some(b) = bundled(family) {
        return b.bold.map(|bytes| (bytes.to_vec(), 0));
    }
    imp::load_bold(family)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_that_come_with_drift_load_by_name_with_their_bold() {
        let names = bundled_families();
        assert_eq!(names.len(), 7);
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted, "listed by name");
        for family in names {
            let (regular, index) = load(family).expect(family);
            // A TrueType font: its first four bytes say so.
            assert_eq!(&regular[..4], &[0, 1, 0, 0], "{family}");
            assert_eq!(index, 0);
            if let Some((bold, _)) = load_bold(family) {
                assert_ne!(bold, regular, "{family}'s bold is a face of its own");
            }
        }
        // By name, whatever the case; one drawn by hand has no bold of its own.
        assert!(is_bundled("geist mono") && !is_bundled("Geist Serif"));
        assert!(load_bold("Architects Daughter").is_none());
        assert!(load_bold("Inter").is_some());
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::sync::OnceLock;

    use fontdb::{Database, Family, Query, Stretch, Style, Weight};

    fn database() -> &'static Database {
        static DB: OnceLock<Database> = OnceLock::new();
        DB.get_or_init(|| {
            let mut db = Database::new();
            db.load_system_fonts();
            db
        })
    }

    pub fn families() -> Vec<String> {
        let mut names: Vec<String> = database()
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            // Hidden system fonts (macOS names them with a leading dot).
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names
    }

    pub fn load(family: &str) -> Option<(Vec<u8>, u32)> {
        let db = database();
        let id = db.query(&Query {
            families: &[Family::Name(family)],
            weight: Weight::NORMAL,
            stretch: Stretch::Normal,
            style: Style::Normal,
        })?;
        db.with_face_data(id, |data, index| (data.to_vec(), index))
    }

    pub fn load_bold(family: &str) -> Option<(Vec<u8>, u32)> {
        let db = database();
        let id = db.query(&Query {
            families: &[Family::Name(family)],
            weight: Weight::BOLD,
            stretch: Stretch::Normal,
            style: Style::Normal,
        })?;
        // The nearest match may be the regular face again.
        if db.face(id)?.weight.0 < 600 {
            return None;
        }
        db.with_face_data(id, |data, index| (data.to_vec(), index))
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    pub fn families() -> Vec<String> {
        Vec::new()
    }

    pub fn load(_family: &str) -> Option<(Vec<u8>, u32)> {
        None
    }

    pub fn load_bold(_family: &str) -> Option<(Vec<u8>, u32)> {
        None
    }
}
