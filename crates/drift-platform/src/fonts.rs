//! Fonts for sketch text beyond the built-in ones: those that come with Drift, and those
//! installed on the computer. On the desktop the system's fonts are found on first use (a
//! scan of the font folders, kept for the session); in the browser there are none to read,
//! and text keeps to the built-in fonts.
//!
//! The fonts that come with Drift are in `assets/fonts`, each as its makers publish it (no
//! subsetting or renaming: two of them reserve their names for the unmodified fonts), with
//! its licence beside it. All are under the SIL Open Font License 1.1.
//!
//! They are compiled into the desktop app. In the browser they are files beside the app, which
//! keeps the app itself under the size its host takes and lets the page fetch both at once:
//! those the preset styles are set in are fetched before the app starts, the others when a
//! font menu lists them or a drawing names one ([`web`]). A family is only there, to choose
//! or to load, once its files are.

/// A family that comes with Drift: the file of its regular face, and of its bold one if it
/// has one.
struct Bundled {
    family: &'static str,
    regular: &'static str,
    bold: Option<&'static str>,
}

/// The families that come with Drift, by name. Clean sans faces, a monospaced one, and two
/// drawn by hand.
static BUNDLED: [Bundled; 7] = [
    Bundled {
        family: "Architects Daughter",
        regular: "ArchitectsDaughter-Regular.ttf",
        bold: None,
    },
    Bundled {
        family: "Geist",
        regular: "Geist-Regular.ttf",
        bold: Some("Geist-Bold.ttf"),
    },
    Bundled {
        family: "Geist Mono",
        regular: "GeistMono-Regular.ttf",
        bold: Some("GeistMono-Bold.ttf"),
    },
    Bundled {
        family: "Hubot Sans",
        regular: "HubotSans-Regular.ttf",
        bold: Some("HubotSans-Bold.ttf"),
    },
    Bundled {
        family: "Inter",
        regular: "Inter-Regular.ttf",
        bold: Some("Inter-Bold.ttf"),
    },
    Bundled {
        family: "Mona Sans",
        regular: "MonaSans-Regular.ttf",
        bold: Some("MonaSans-Bold.ttf"),
    },
    Bundled {
        family: "Shantell Sans",
        regular: "ShantellSans-Regular.ttf",
        bold: Some("ShantellSans-Bold.ttf"),
    },
];

/// The bytes of a font file that comes with Drift.
#[cfg(not(target_arch = "wasm32"))]
fn file(name: &str) -> Option<Vec<u8>> {
    macro_rules! files {
        ($($file:literal)*) => {
            [$(($file, include_bytes!(concat!("../assets/fonts/", $file)))),*]
        };
    }
    static FILES: [(&str, &[u8]); 13] = files!(
        "ArchitectsDaughter-Regular.ttf"
        "Geist-Regular.ttf"
        "Geist-Bold.ttf"
        "GeistMono-Regular.ttf"
        "GeistMono-Bold.ttf"
        "HubotSans-Regular.ttf"
        "HubotSans-Bold.ttf"
        "Inter-Regular.ttf"
        "Inter-Bold.ttf"
        "MonaSans-Regular.ttf"
        "MonaSans-Bold.ttf"
        "ShantellSans-Regular.ttf"
        "ShantellSans-Bold.ttf"
    );
    FILES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, b)| b.to_vec())
}

#[cfg(target_arch = "wasm32")]
use web::file;

fn bundled(family: &str) -> Option<&'static Bundled> {
    BUNDLED
        .iter()
        .find(|b| b.family.eq_ignore_ascii_case(family.trim()))
}

/// The families that come with Drift, sorted by name: there on every computer. (In the
/// browser, those fetched so far: the first call has the rest fetched.)
pub fn bundled_families() -> Vec<&'static str> {
    let all = BUNDLED.iter();
    #[cfg(target_arch = "wasm32")]
    let all = {
        web::fetch_rest();
        all.filter(|b| web::has(b.regular))
    };
    all.map(|b| b.family).collect()
}

/// Whether a family is one that comes with Drift.
pub fn is_bundled(family: &str) -> bool {
    bundled(family).is_some()
}

/// Counts the times fonts have become available since the start, so what was set in another
/// for want of them can be set again. (Only in the browser; elsewhere all are there from the
/// start.)
pub fn arrivals() -> usize {
    #[cfg(target_arch = "wasm32")]
    return web::arrivals();
    #[cfg(not(target_arch = "wasm32"))]
    0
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
        let regular = file(b.regular);
        #[cfg(target_arch = "wasm32")]
        if regular.is_none() {
            web::fetch_rest();
        }
        return regular.map(|bytes| (bytes, 0));
    }
    imp::load(family)
}

/// The bold face of a family, if it has one of its own.
pub fn load_bold(family: &str) -> Option<(Vec<u8>, u32)> {
    if let Some(b) = bundled(family) {
        return b.bold.and_then(file).map(|bytes| (bytes, 0));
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
        // Every face the list names has its file.
        for b in &BUNDLED {
            assert!(file(b.regular).is_some() && b.bold.is_none_or(|f| file(f).is_some()));
        }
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

/// Font files in the browser: fetched from beside the app, where the page's build puts them
/// (`apps/web/index.html`).
#[cfg(target_arch = "wasm32")]
pub mod web {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use wasm_bindgen::JsCast as _;
    use wasm_bindgen_futures::JsFuture;

    use super::{BUNDLED, Bundled};

    /// The families wanted from the start, which the preset styles are set in. (The page asks
    /// for their files while the app itself is on its way: keep `index.html` in step.)
    const FIRST: [&str; 3] = ["Architects Daughter", "Geist", "Geist Mono"];

    /// How often the other families are asked for in all, where they don't come.
    const TRIES: u8 = 3;

    thread_local! {
        static FILES: RefCell<HashMap<&'static str, Vec<u8>>> = RefCell::default();
        static ARRIVALS: Cell<usize> = const { Cell::new(0) };
        static FETCHING: Cell<bool> = const { Cell::new(false) };
        static TRIED: Cell<u8> = const { Cell::new(0) };
        static WAKE: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    }

    pub(super) fn file(name: &str) -> Option<Vec<u8>> {
        FILES.with_borrow(|f| f.get(name).cloned())
    }

    pub(super) fn has(name: &str) -> bool {
        FILES.with_borrow(|f| f.contains_key(name))
    }

    pub(super) fn arrivals() -> usize {
        ARRIVALS.get()
    }

    /// Have `wake` called when fonts arrive, so the app draws a frame.
    pub fn on_arrival(wake: impl Fn() + 'static) {
        WAKE.set(Some(Box::new(wake)));
    }

    /// A request on its way. It is sent when this is made, not when it is waited for, so
    /// several made one after the other are fetched at once.
    struct Request {
        url: String,
        answer: Result<js_sys::Promise, String>,
    }

    fn said(e: &wasm_bindgen::JsValue) -> String {
        e.dyn_ref::<js_sys::Error>()
            .map_or_else(|| format!("{e:?}"), |e| String::from(e.message()))
    }

    impl Request {
        fn new(url: String) -> Self {
            let answer = web_sys::window()
                .map(|w| w.fetch_with_str(&url))
                .ok_or_else(|| "there is no window".to_owned());
            Self { url, answer }
        }

        async fn bytes(self) -> Result<Vec<u8>, String> {
            let url = self.url;
            let answer = JsFuture::from(self.answer?)
                .await
                .map_err(|e| format!("{url}: {}", said(&e)))?;
            let answer: web_sys::Response = answer
                .dyn_into()
                .map_err(|_| format!("{url}: not a response"))?;
            if !answer.ok() {
                return Err(format!("{url}: {}", answer.status()));
            }
            let body = answer
                .array_buffer()
                .map_err(|e| format!("{url}: {}", said(&e)))?;
            let body = JsFuture::from(body)
                .await
                .map_err(|e| format!("{url}: {}", said(&e)))?;
            Ok(js_sys::Uint8Array::new(&body).to_vec())
        }
    }

    /// The two files at `urls`, each asked for a second time if it doesn't come. (Sent for at
    /// once, before this is waited for.)
    pub fn fetch(urls: [&'static str; 2]) -> impl Future<Output = Result<[Vec<u8>; 2], String>> {
        async fn insist(url: &str, request: Request) -> Result<Vec<u8>, String> {
            match request.bytes().await {
                Ok(bytes) => Ok(bytes),
                Err(_) => Request::new(url.to_owned()).bytes().await,
            }
        }
        let sent = urls.map(|url| Request::new(url.to_owned()));
        async move {
            let ([a, b], [first, second]) = (urls, sent);
            Ok([insist(a, first).await?, insist(b, second).await?])
        }
    }

    /// Fetch the files of `families` that aren't here. Whether all are now. (Sent for at once,
    /// before this is waited for.)
    fn fetch_families(
        families: impl Iterator<Item = &'static Bundled>,
    ) -> impl Future<Output = bool> {
        let wanted: Vec<_> = families
            .flat_map(|b| [Some(b.regular), b.bold])
            .flatten()
            .filter(|name| !has(name))
            .map(|name| (name, Request::new(format!("fonts/{name}"))))
            .collect();
        take(wanted)
    }

    /// Wait for the files asked for and keep those that come. Whether all did.
    async fn take(wanted: Vec<(&'static str, Request)>) -> bool {
        let mut came = Vec::new();
        let mut all = true;
        for (name, request) in wanted {
            match request.bytes().await {
                // (A TrueType font says so in its first bytes; a page saying that there is no
                // such file doesn't.)
                Ok(bytes) if bytes.starts_with(&[0, 1, 0, 0]) => came.push((name, bytes)),
                Ok(_) => {
                    log::warn!("fonts/{name} isn't a font");
                    all = false;
                }
                Err(e) => {
                    log::warn!("a font couldn't be fetched: {e}");
                    all = false;
                }
            }
        }
        if !came.is_empty() {
            FILES.with_borrow_mut(|f| f.extend(came));
            ARRIVALS.set(ARRIVALS.get() + 1);
            WAKE.with_borrow(|wake| {
                if let Some(wake) = wake {
                    wake();
                }
            });
        }
        all
    }

    /// Fetch the families wanted from the start. One that doesn't come is asked for again with
    /// the others. (Sent for at once, before this is waited for.)
    pub fn fetch_first() -> impl Future<Output = bool> {
        fetch_families(BUNDLED.iter().filter(|b| FIRST.contains(&b.family)))
    }

    /// Have the families that aren't here fetched, unless they are on their way.
    pub(super) fn fetch_rest() {
        if FETCHING.get() || TRIED.get() >= TRIES {
            return;
        }
        FETCHING.set(true);
        TRIED.set(TRIED.get() + 1);
        wasm_bindgen_futures::spawn_local(async {
            if fetch_families(BUNDLED.iter()).await {
                TRIED.set(TRIES);
            }
            FETCHING.set(false);
        });
    }
}
