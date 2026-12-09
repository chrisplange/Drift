//! Drift's addresses on the web: the website (with the user guide), the source repository, and
//! the public repository for releases and issue reports.

/// An address on Drift's website. Keep the host in step with the `SITE_URL` repository variable.
macro_rules! site {
    ($path:literal) => {
        concat!("https://drift-website-c9y.pages.dev", $path)
    };
}

/// The website's front page.
pub(crate) const WEBSITE: &str = site!("/");
/// The user guide.
pub(crate) const GUIDE: &str = site!("/guide/");
/// Where to download Drift by hand (the updater links it; the web build has no updater).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const DOWNLOAD: &str = site!("/download/");
/// Drift's licence, in plain words.
pub(crate) const LICENCE: &str = site!("/licence/");
/// Drift's source code (GPL-3.0-or-later).
pub(crate) const SOURCE: &str = "https://github.com/chrisplange/Drift";
/// Who a problem report's email goes to. Empty: the tester fills it in (whoever gave them
/// Drift).
pub(crate) const REPORT_EMAIL: &str = "";

/// Where to report a problem or ask for a feature.
pub(crate) const REPORT: &str = "https://github.com/chrisplange/drift-releases/issues/new/choose";
